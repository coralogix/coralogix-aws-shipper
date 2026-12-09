use crate::logs::config::Config;
use crate::logs::exporter::DynLogExporter;
use crate::logs::model::{LogSeverity, ProcessedLog};
use crate::logs::transform;
use crate::logs::*;
use fancy_regex::Regex;
use futures::stream::{StreamExt, TryStreamExt};
use itertools::Itertools;
use once_cell::sync::Lazy;
use process;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::iter::IntoIterator;
use std::time::Instant;
use std::vec::Vec;
use time::OffsetDateTime;
use tracing::{debug, error, info};

// Add these static regex patterns at the top of the file with the other statics
static JSON_EVALUATION_REGEX: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"\{\{\s*\$\.([a-zA-Z0-9._]+)\s*\}\}"#)
        .expect("Failed to create JSON evaluation regex")
});

/// A log string paired with an isolated per-record metadata context snapshot.
/// Used by Kinesis and SQS text batching so that each log carries the metadata
/// of the specific record that produced it (e.g. `kinesis.event.source_arn`,
/// `sqs.event.id`), enabling correct resolution of dynamic `APP_NAME`/`SUB_NAME`
/// templates and `add_metadata` enrichment even when records are batched together.
pub struct LogWithMeta {
    pub log: String,
    pub mctx: process::MetadataContext,
}

/// Like `process_batches` but each log entry carries its own per-record metadata
/// context snapshot. In the default mode, transform has already been applied
/// per-record before reaching this function. In post-metadata mode, raw logs
/// reach this function and are transformed after conversion.
pub async fn process_batches_with_meta(
    logs_with_meta: Vec<LogWithMeta>,
    configured_app_name: &str,
    configured_sub_name: &str,
    config: &Config,
    exporter: DynLogExporter,
    aws_config: &aws_config::SdkConfig,
) -> Result<(), Error> {
    let logs_with_meta: Vec<LogWithMeta> = logs_with_meta
        .into_iter()
        .filter(|lm| !lm.log.trim().is_empty())
        .collect();

    if logs_with_meta.is_empty() {
        info!("No logs to send");
        return Ok(());
    }

    let number_of_logs = logs_with_meta.len();
    let batches = per_record_batches(logs_with_meta, config);

    info!(
        "Will send {} logs in {} batches with per-record metadata. (On average {} logs per batch)",
        number_of_logs,
        batches.len(),
        number_of_logs / batches.len()
    );

    // Extract the owned values the stream futures need (no reference captures —
    // see the Send note in `process_batches`).
    let config = std::sync::Arc::new(config.clone());
    let aws_config = aws_config.clone();
    let configured_app_name = configured_app_name.to_string();
    let configured_sub_name = configured_sub_name.to_string();
    let post_metadata_rebatch_for_rest = config.post_metadata_rebatch_for_rest();
    let batches_max_size = config.batches_max_size;
    let batches_max_concurrency = config.batches_max_concurrency.max(1);

    // One global send-budget shared by every export call in this pipeline:
    // the outer stream and the REST-rebatch sub-batch sends would otherwise
    // multiply to batches_max_concurrency^2 simultaneous exporter calls.
    // (See the identical note in `process_batches` for the full rationale.)
    let send_permits = std::sync::Arc::new(tokio::sync::Semaphore::new(batches_max_concurrency));

    // Stream lazily per batch (convert + transform + send as each item is
    // polled) so memory stays bounded to the in-flight batches.
    let results = futures::stream::iter(batches)
        .map(move |(is_rds, batch)| {
            let config = std::sync::Arc::clone(&config);
            let aws_config = aws_config.clone();
            let configured_app_name = configured_app_name.clone();
            let configured_sub_name = configured_sub_name.clone();
            let exporter = exporter.clone();
            let send_permits = std::sync::Arc::clone(&send_permits);
            async move {
                let processed: Vec<ProcessedLog> = batch
                    .into_iter()
                    .map(|lm| {
                        convert_to_processed_log(
                            lm.log,
                            &configured_app_name,
                            &configured_sub_name,
                            &lm.mctx,
                            &config,
                        )
                    })
                    .collect_vec();

                let transformed = transform_processed_logs_after_metadata(
                    processed,
                    &configured_app_name,
                    &configured_sub_name,
                    &config,
                    &aws_config,
                )
                .await
                .map_err(|error| {
                    error!("Post-metadata log transformation failed: {}", error);
                    Error::from(error.to_string())
                })?;

                send_transformed_batch(
                    exporter,
                    transformed,
                    is_rds,
                    post_metadata_rebatch_for_rest,
                    batches_max_size,
                    send_permits,
                )
                .await
            }
        })
        .buffer_unordered(batches_max_concurrency)
        .inspect_err(|error| error!(?error, "Failed to send logs"))
        .collect::<Vec<_>>()
        .await;

    results.into_iter().collect::<Result<Vec<()>, Error>>()?;
    Ok(())
}

const OVERHEAD_PER_LOG_ESTIMATION: usize = 200;

fn into_batches_by_estimated_size<T>(
    items: Vec<T>,
    config: &Config,
    estimate_size: impl Fn(&T) -> usize,
) -> Vec<Vec<T>> {
    into_batches_by_estimated_size_limit(
        items,
        config.batches_max_size * 1024 * 1024,
        estimate_size,
    )
}

fn into_batches_by_estimated_size_limit<T>(
    items: Vec<T>,
    target_batch_size: usize,
    estimate_size: impl Fn(&T) -> usize,
) -> Vec<Vec<T>> {
    let mut batches = Vec::new();
    let mut batch = Vec::new();
    let mut batch_size = 0;

    for item in items {
        let item_size = estimate_size(&item) + OVERHEAD_PER_LOG_ESTIMATION;
        if !batch.is_empty() && batch_size + item_size > target_batch_size {
            batches.push(std::mem::take(&mut batch));
            batch_size = 0;
        }
        batch.push(item);
        batch_size += item_size;
    }

    if !batch.is_empty() {
        batches.push(batch);
    }
    batches
}

/// `cw.log.group` is written by `process_cloudwatch_logs` for the record being
/// processed, so it identifies the source log group of the logs batched with it.
fn is_rds_log_group(mctx: &process::MetadataContext) -> bool {
    mctx.get("cw.log.group")
        .is_some_and(|group| group.starts_with("/aws/rds/"))
}

fn per_record_batches(logs: Vec<LogWithMeta>, config: &Config) -> Vec<(bool, Vec<LogWithMeta>)> {
    let size_batches =
        |logs| into_batches_by_estimated_size(logs, config, |log: &LogWithMeta| log.log.len());
    if !matches!(
        config.export,
        crate::logs::config::LogExportConfig::CoralogixRest { .. }
    ) {
        // OTLP only needs to know whether to warn about RDS routing.
        return size_batches(logs)
            .into_iter()
            .map(|batch| {
                let has_rds = batch.iter().any(|log| is_rds_log_group(&log.mctx));
                (has_rds, batch)
            })
            .collect();
    }

    // REST routing headers apply to the entire request.
    let (rds, other) = logs
        .into_iter()
        .partition(|log| is_rds_log_group(&log.mctx));
    [(true, rds), (false, other)]
        .into_iter()
        .flat_map(|(is_rds, logs)| {
            size_batches(logs)
                .into_iter()
                .map(move |batch| (is_rds, batch))
        })
        .collect()
}

pub async fn process_batches(
    logs: Vec<String>,
    configured_app_name: &str,
    configured_sub_name: &str,
    config: &Config,
    mctx: &process::MetadataContext,
    exporter: DynLogExporter,
    aws_config: &aws_config::SdkConfig,
) -> Result<(), Error> {
    let logs: Vec<String> = logs
        .into_iter()
        .filter(|log| !log.trim().is_empty())
        .collect();

    if logs.is_empty() {
        info!("No logs to send");
        return Ok(());
    }

    // Apply the existing pre-metadata transformation unless the script is
    // explicitly configured to run after conversion.
    let logs = if config.starlark_transform_after_metadata {
        logs
    } else {
        transform::transform_logs(logs, config, aws_config)
            .await
            .map_err(|e| {
                error!("Log transformation failed: {}", e);
                Error::from(e.to_string())
            })?
    };

    let logs: Vec<String> = logs
        .into_iter()
        .filter(|log| !log.trim().is_empty())
        .collect();

    let number_of_logs = logs.len();
    if number_of_logs == 0 {
        info!("No logs to send");
        return Ok(());
    }

    let batches = into_batches_of_estimated_size(logs, config);
    let is_rds = config.integration_type == IntegrationType::CloudWatch && is_rds_log_group(mctx);

    info!(
        "Will send {} logs in {} batches. (On average {} logs per batch)",
        number_of_logs,
        batches.len(),
        number_of_logs / batches.len()
    );

    // Extract the owned values the stream futures need. The futures must capture
    // no references: the #[async_recursion] handler requires every awaited
    // future to be Send for ALL lifetimes, and borrow-capturing futures fail
    // that check ("implementation of `Send` is not general enough").
    let config = std::sync::Arc::new(config.clone());
    let aws_config = aws_config.clone();
    let mctx = mctx.clone();
    let configured_app_name = configured_app_name.to_string();
    let configured_sub_name = configured_sub_name.to_string();
    let post_metadata_rebatch_for_rest = config.post_metadata_rebatch_for_rest();
    let batches_max_size = config.batches_max_size;
    let batches_max_concurrency = config.batches_max_concurrency.max(1);

    // One global send-budget shared by every export call in this pipeline:
    // the outer stream and the REST-rebatch sub-batch sends would otherwise
    // multiply to batches_max_concurrency^2 simultaneous exporter calls.
    let send_permits = std::sync::Arc::new(tokio::sync::Semaphore::new(batches_max_concurrency));

    // Stream lazily per batch: convert + transform + send happen as the stream
    // item is polled, so memory stays bounded to the in-flight batches instead
    // of the whole transformed invocation. All captures are owned (Arc clones),
    // keeping the combinator futures reference-free for the handler's Send bound.
    let results = futures::stream::iter(batches)
        .map(move |batch| {
            let config = std::sync::Arc::clone(&config);
            let aws_config = aws_config.clone();
            let mctx = mctx.clone();
            let configured_app_name = configured_app_name.clone();
            let configured_sub_name = configured_sub_name.clone();
            let exporter = exporter.clone();
            let send_permits = std::sync::Arc::clone(&send_permits);
            async move {
                let processed: Vec<ProcessedLog> = batch
                    .into_iter()
                    .map(|log| {
                        convert_to_processed_log(
                            log,
                            &configured_app_name,
                            &configured_sub_name,
                            &mctx,
                            &config,
                        )
                    })
                    .collect_vec();

                let transformed = transform_processed_logs_after_metadata(
                    processed,
                    &configured_app_name,
                    &configured_sub_name,
                    &config,
                    &aws_config,
                )
                .await
                .map_err(|error| {
                    error!("Post-metadata log transformation failed: {}", error);
                    Error::from(error.to_string())
                })?;

                send_transformed_batch(
                    exporter,
                    transformed,
                    is_rds,
                    post_metadata_rebatch_for_rest,
                    batches_max_size,
                    send_permits,
                )
                .await
            }
        })
        .buffer_unordered(batches_max_concurrency)
        .inspect_err(|error| error!(?error, "Failed to send logs"))
        .collect::<Vec<_>>()
        .await;

    // Fail if at least one operation failed
    results.into_iter().collect::<Result<Vec<()>, Error>>()?;

    Ok(())
}

fn into_batches_of_estimated_size(logs: Vec<String>, config: &Config) -> Vec<Vec<String>> {
    into_batches_by_estimated_size(logs, config, String::len)
}

async fn transform_processed_logs_after_metadata(
    processed_logs: Vec<ProcessedLog>,
    configured_app_name: &str,
    configured_sub_name: &str,
    config: &Config,
    aws_config: &aws_config::SdkConfig,
) -> Result<Vec<ProcessedLog>, Error> {
    if !config.starlark_transform_after_metadata || config.starlark_script.is_none() {
        return Ok(processed_logs);
    }

    // Serialize every body uniformly (including string bodies): the script must
    // see the same JSON type the body would be exported with. Reading a string
    // body's raw text instead would present a log whose content happens to be
    // valid JSON (e.g. `"123"`) to the script as a number/dict and change the
    // exported type after even an identity transform.
    let inputs: Vec<String> = processed_logs
        .iter()
        .map(|source_log| {
            serde_json::to_string(&source_log.body).map_err(|error| Error::from(error.to_string()))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    // One cache-resolution + lock cycle for the whole batch; per-input fan-out
    // attribution is preserved by the grouped API.
    let grouped = transform::transform_logs_grouped(&inputs, config, aws_config)
        .await
        .map_err(|error| {
            error!("Post-metadata log transformation failed: {}", error);
            Error::from(error.to_string())
        })?;

    // Names were resolved from the raw log before the script ran. A name that reads a
    // body field -- a `{{ $.path }}` template, or a plain path such as `app`, the same
    // rule `extract_json_value` applies -- is replaced only where the field's value
    // changed: the scalar at that path
    // in a transformed record differs from the same path in the enriched body the
    // script received. Comparing against the enriched body rather than the raw log
    // matters because metadata wraps the log under `message`, so an unchanged path
    // can resolve to a different field there. Missing, null, object or array values,
    // and unchanged ones, keep the earlier name, so a literal name stays as it is.
    let app_path = body_template_path(configured_app_name).unwrap_or(configured_app_name);
    let sub_path = body_template_path(configured_sub_name).unwrap_or(configured_sub_name);

    let mut transformed_logs = Vec::with_capacity(processed_logs.len());
    for (source_log, transformed_bodies) in processed_logs.into_iter().zip(grouped) {
        for outcome in transformed_bodies {
            let transformed_value = match outcome {
                // Explicit passthrough marker: the script failed (or the
                // transformer was unavailable), so restore the original body
                // with its exact prior type — no value-equality inference.
                transform::TransformOutcome::PassThrough => {
                    transformed_logs.push(source_log.clone());
                    continue;
                }
                transform::TransformOutcome::Transformed(value) => value,
            };

            // Empty string results are dropped (the script filtered the log out).
            if matches!(&transformed_value, Value::String(s) if s.trim().is_empty()) {
                continue;
            }

            // Typed results need no reparse: Starlark strings stay strings and
            // structured values stay structured — the exported type is exactly
            // what the script produced (including deliberate `to_json`
            // stringification).
            let mut transformed_log = source_log.clone();
            if let Some(name) = changed_value(&source_log.body, &transformed_value, app_path) {
                transformed_log.application_name = name;
            }
            if let Some(name) = changed_value(&source_log.body, &transformed_value, sub_path) {
                transformed_log.subsystem_name = name;
            }
            transformed_log.body = transformed_value;
            transformed_logs.push(transformed_log);
        }
    }

    Ok(transformed_logs)
}

#[cfg(test)]
async fn send_transformed_logs(
    exporter: DynLogExporter,
    logs: Vec<ProcessedLog>,
    config: &Config,
) -> Result<(), Error> {
    let send_permits = std::sync::Arc::new(tokio::sync::Semaphore::new(
        config.batches_max_concurrency.max(1),
    ));
    send_transformed_batch(
        exporter,
        logs,
        false,
        config.post_metadata_rebatch_for_rest(),
        config.batches_max_size,
        send_permits,
    )
    .await
}

/// Owned-data core of the send path so stream-combinator futures stay
/// reference-free (see the pipeline comments in `process_batches`).
async fn send_transformed_batch(
    exporter: DynLogExporter,
    logs: Vec<ProcessedLog>,
    is_rds: bool,
    rebatch_for_rest: bool,
    batches_max_size: usize,
    send_permits: std::sync::Arc<tokio::sync::Semaphore>,
) -> Result<(), Error> {
    if logs.is_empty() {
        return Ok(());
    }

    // Every export call draws from the pipeline-wide permit budget, capping
    // total in-flight exports at BATCHES_MAX_CONCURRENCY regardless of how
    // the batches and their REST-rebatch sub-batches nest.
    let send = |exporter: DynLogExporter, batch: Vec<ProcessedLog>| {
        let send_permits = std::sync::Arc::clone(&send_permits);
        async move {
            let _permit = send_permits
                .acquire_owned()
                .await
                .map_err(|_| Error::from("send permit semaphore closed".to_string()))?;
            send_logs(exporter, batch, is_rds).await
        }
    };

    if !rebatch_for_rest {
        return send(exporter, logs).await;
    }

    // Send the size-limited sub-batches concurrently (bounded by the shared
    // permit budget) instead of strictly sequentially, matching the pre-PR
    // pipeline's throughput when a single source batch fans out.
    let results = futures::stream::iter(into_processed_log_batches_of_estimated_size_limit(
        logs,
        batches_max_size,
    ))
    .map(move |batch| {
        let exporter = exporter.clone();
        async move { send(exporter, batch).await }
    })
    .buffer_unordered(usize::MAX)
    .inspect_err(|error| error!(?error, "Failed to send logs"))
    .collect::<Vec<_>>()
    .await;

    results.into_iter().collect::<Result<Vec<()>, Error>>()?;
    Ok(())
}

/// Like `into_batches_by_estimated_size` but taking the byte limit directly,
/// so the send path needs no `&Config` (keeps stream futures reference-free;
/// see the pipeline comments in `process_batches`).
fn into_processed_log_batches_of_estimated_size_limit(
    logs: Vec<ProcessedLog>,
    batches_max_size: usize,
) -> Vec<Vec<ProcessedLog>> {
    into_batches_by_estimated_size_limit(logs, batches_max_size * 1024 * 1024, |log| {
        estimated_json_size(&log.body)
    })
}

/// Cheap size estimate for a JSON body without serializing it: strings report
/// their length plus quotes, scalars a small constant, containers the sum of
/// their parts. Exactness is not required — this only drives batch splitting,
/// and the exporter re-serializes the body anyway.
fn estimated_json_size(value: &Value) -> usize {
    match value {
        Value::String(s) => 2 + escaped_json_len(s),
        Value::Null => 4,
        Value::Bool(_) => 5,
        Value::Number(n) => n.to_string().len(),
        Value::Array(items) => {
            2 + items.iter().map(estimated_json_size).sum::<usize>() + items.len().saturating_sub(1)
        }
        Value::Object(map) => {
            2 + items_size(map.len())
                + map
                    .iter()
                    .map(|(key, value)| 2 + escaped_json_len(key) + 2 + estimated_json_size(value))
                    .sum::<usize>()
        }
    }
}

/// Serialized length of a JSON string's *contents* (without the surrounding
/// quotes), accounting for escaping: serde_json expands `"` and `\` to 2
/// bytes and control characters to up to 6 bytes, so raw `s.len()`
/// underestimates escape-dense bodies.
fn escaped_json_len(s: &str) -> usize {
    s.len()
        + s.bytes()
            .map(|b| match b {
                b'"' | b'\\' | b'\n' | b'\r' | b'\t' | 0x08 | 0x0C => 1,
                0x00..=0x1F => 5,
                _ => 0,
            })
            .sum::<usize>()
}

/// Comma separator budget: n items contribute n-1 commas; clamp at zero.
fn items_size(count: usize) -> usize {
    count.saturating_sub(1)
}

#[derive(Serialize, Deserialize, Default)]
struct JsonMessage {
    message: Value,
    #[serde(skip_serializing_if = "Option::is_none", rename = "s3.object.key")]
    s3_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "s3.bucket")]
    s3_bucket: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "cw.log.group")]
    cw_log_group: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "cw.log.stream")]
    cw_log_stream: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "cw.owner")]
    cw_owner: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "kinesis.event.id")]
    kinesis_event_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "kinesis.event.name")]
    kinesis_event_name: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        rename = "kinesis.event.source"
    )]
    kinesis_event_source: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        rename = "kinesis.event.source_arn"
    )]
    kinesis_event_source_arn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "kafka.topic")]
    kafka_topic: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "ecr.scan.id")]
    ecr_scan_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "ecr.scan.source")]
    ecr_scan_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "sqs.event.source")]
    sqs_event_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "sqs.event.id")]
    sqs_event_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "cw.tags")]
    cw_tags: Option<Value>,

    // to be deprecated
    #[serde(skip_serializing_if = "Option::is_none")]
    stream_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    loggroup_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bucket_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    key_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    topic_name: Option<String>,
    #[serde(flatten)]
    custom_metadata: HashMap<String, String>,
}

impl From<&process::MetadataContext> for JsonMessage {
    fn from(mctx: &process::MetadataContext) -> Self {
        Self {
            message: Value::Null,
            s3_key: mctx.get("s3.object.key"),
            s3_bucket: mctx.get("s3.bucket"),
            cw_log_group: mctx.get("cw.log.group"),
            cw_log_stream: mctx.get("cw.log.stream"),
            cw_owner: mctx.get("cw.owner"),
            kinesis_event_id: mctx.get("kinesis.event.id"),
            kinesis_event_name: mctx.get("kinesis.event.name"),
            kinesis_event_source: mctx.get("kinesis.event.source"),
            kinesis_event_source_arn: mctx.get("kinesis.event.source_arn"),
            kafka_topic: mctx.get("kafka.topic"),
            ecr_scan_id: mctx.get("ecr.scan.id"),
            ecr_scan_source: mctx.get("ecr.scan.source"),
            sqs_event_source: mctx.get("sqs.event.source"),
            sqs_event_id: mctx.get("sqs.event.id"),
            cw_tags: mctx
                .get("cw.tags")
                .and_then(|tags_json| serde_json::from_str::<Value>(&tags_json).ok()),

            // to be deprecated
            stream_name: mctx.get("cw.log.stream"),
            loggroup_name: mctx.get("cw.log.group"),
            bucket_name: mctx.get("s3.bucket"),
            key_name: mctx.get("s3.object.key"),
            topic_name: mctx.get("kafka.topic"),
            custom_metadata: HashMap::new(),
        }
    }
}

impl JsonMessage {
    fn new(message: Value) -> Self {
        Self {
            message,
            s3_key: None,
            s3_bucket: None,
            cw_log_group: None,
            cw_log_stream: None,
            cw_owner: None,
            kinesis_event_id: None,
            kinesis_event_name: None,
            kinesis_event_source: None,
            kinesis_event_source_arn: None,
            kafka_topic: None,
            ecr_scan_id: None,
            ecr_scan_source: None,
            sqs_event_source: None,
            sqs_event_id: None,
            cw_tags: None,
            stream_name: None,
            loggroup_name: None,
            bucket_name: None,
            key_name: None,
            topic_name: None,
            custom_metadata: HashMap::new(),
        }
    }

    fn with_selected_metadata(
        mut self,
        mctx: &process::MetadataContext,
        selected_metadata_keys: Vec<&str>,
    ) -> Self {
        for key in selected_metadata_keys {
            match key {
                "s3.object.key" => self.s3_key = mctx.get("s3.object.key"),
                "s3.bucket" => self.s3_bucket = mctx.get("s3.bucket"),
                "cw.log.group" => self.cw_log_group = mctx.get("cw.log.group"),
                "cw.log.stream" => self.cw_log_stream = mctx.get("cw.log.stream"),
                "cw.owner" => self.cw_owner = mctx.get("cw.owner"),
                "kinesis.event.id" => self.kinesis_event_id = mctx.get("kinesis.event.id"),
                "kinesis.event.name" => self.kinesis_event_name = mctx.get("kinesis.event.name"),
                "kinesis.event.source" => {
                    self.kinesis_event_source = mctx.get("kinesis.event.source")
                }
                "kinesis.event.source_arn" => {
                    self.kinesis_event_source_arn = mctx.get("kinesis.event.source_arn")
                }
                "kafka.topic" => self.kafka_topic = mctx.get("kafka.topic"),
                "ecr.scan.id" => self.ecr_scan_id = mctx.get("ecr.scan.id"),
                "ecr.scan.source" => self.ecr_scan_source = mctx.get("ecr.scan.source"),
                "sqs.event.source" => self.sqs_event_source = mctx.get("sqs.event.source"),
                "sqs.event.id" => self.sqs_event_id = mctx.get("sqs.event.id"),
                "stream_name" => self.stream_name = mctx.get("cw.log.stream"),
                "loggroup_name" => self.loggroup_name = mctx.get("cw.log.group"),
                "bucket_name" => self.bucket_name = mctx.get("s3.bucket"),
                "key_name" => self.key_name = mctx.get("s3.object.key"),
                "topic_name" => self.topic_name = mctx.get("kafka.topic"),
                _ => {}
            }
        }
        self
    }

    fn has_metadata(&self) -> bool {
        self.s3_key.is_some()
            || self.s3_bucket.is_some()
            || self.cw_log_group.is_some()
            || self.cw_log_stream.is_some()
            || self.cw_owner.is_some()
            || self.kinesis_event_id.is_some()
            || self.kinesis_event_name.is_some()
            || self.kinesis_event_source.is_some()
            || self.kinesis_event_source_arn.is_some()
            || self.kafka_topic.is_some()
            || self.ecr_scan_id.is_some()
            || self.ecr_scan_source.is_some()
            || self.sqs_event_source.is_some()
            || self.sqs_event_id.is_some()
            || self.cw_tags.is_some()
            // to be deprecated
            || self.stream_name.is_some()
            || self.loggroup_name.is_some()
            || self.bucket_name.is_some()
            || self.key_name.is_some()
            || self.topic_name.is_some()
            || !self.custom_metadata.is_empty()
    }
}

fn extract_json_value(log: &str, template: &str) -> Option<String> {
    // First check if this is a template pattern
    if let Ok(Some(captures)) = JSON_EVALUATION_REGEX.captures(template) {
        if let Some(key_match) = captures.get(1) {
            let key_path = key_match.as_str();
            return extract_json_path_value(log, key_path);
        }
    }

    // If not a template, treat as direct path
    extract_json_path_value(log, template)
}

fn extract_json_path_value(log: &str, key_path: &str) -> Option<String> {
    let json_value = serde_json::from_str::<Value>(log).ok()?;
    value_at_path(&json_value, key_path)
}

/// The scalar at a dotted path, as a string. Objects, arrays and nulls yield None.
fn value_at_path(json_value: &Value, key_path: &str) -> Option<String> {
    let mut current = json_value;
    for key in key_path.split('.') {
        current = current.get(key)?;
    }
    match current {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// The scalar at `key_path` in `after`, when it differs from the same path in `before`.
fn changed_value(before: &Value, after: &Value, key_path: &str) -> Option<String> {
    let value = value_at_path(after, key_path)?;
    (value_at_path(before, key_path).as_deref() != Some(value.as_str())).then_some(value)
}

/// The body path of a `{{ $.path }}` name template, or None for any other name.
fn body_template_path(template: &str) -> Option<&str> {
    JSON_EVALUATION_REGEX
        .captures(template)
        .ok()
        .flatten()
        .and_then(|captures| captures.get(1))
        .map(|path| path.as_str())
}

fn convert_to_processed_log(
    log: String,
    configured_app_name: &str,
    configured_sub_name: &str,
    mctx: &process::MetadataContext,
    config: &Config,
) -> ProcessedLog {
    let now = OffsetDateTime::now_utc();

    let application_name = extract_json_value(&log, configured_app_name).unwrap_or_else(|| {
        mctx.evaluate(configured_app_name.to_string())
            .unwrap_or_else(|e| {
                tracing::warn!("application name dynamic parsing failed: {}", e);
                // If it's a template that references a specific metadata key, use defaults
                // Only use fallback hierarchy for non-template values
                if configured_app_name.starts_with("{{") && configured_app_name.ends_with("}}") {
                    "unknown-application".to_string()
                } else {
                    // For non-template values, return the original input string
                    configured_app_name.to_string()
                }
            })
    });

    let subsystem_name = extract_json_value(&log, configured_sub_name).unwrap_or_else(|| {
        mctx.evaluate(configured_sub_name.to_string())
            .unwrap_or_else(|e| {
                tracing::warn!("subsystem name dynamic parsing failed: {}", e);
                // If it's a template that references a specific metadata key, use defaults
                // Only use fallback hierarchy for non-template values
                if configured_sub_name.starts_with("{{") && configured_sub_name.ends_with("}}") {
                    "unknown-subsystem".to_string()
                } else {
                    // For non-template values, return the original input string
                    configured_sub_name.to_string()
                }
            })
    });

    tracing::debug!("App Name: {}", &application_name);
    tracing::debug!("Sub Name: {}", &subsystem_name);
    let severity = if config.disable_log_severity_detection {
        LogSeverity::Info
    } else {
        get_severity_level(&log)
    };
    // let stream_name = metadata_instance.stream_name.clone();
    // let topic_name = metadata_instance.topic_name.clone();
    // let loggroup_name = metadata_instance.log_group.clone();
    tracing::debug!("Severity: {:?}", severity);

    let msg = match serde_json::from_str(&log) {
        Ok(value) => value,
        Err(_) => Value::String(log),
    };

    let add_metadata: Vec<&str> = config.add_metadata.split(',').map(|s| s.trim()).collect();
    tracing::debug!("add_metadata: {:?}", add_metadata);
    let mut message = JsonMessage::new(msg).with_selected_metadata(mctx, add_metadata);

    let metadata = crate::custom_metadata::custom_metadata_from_env();
    if !metadata.is_empty() {
        debug!("Custom metadata: {:?}", metadata);
        message.custom_metadata = metadata;
    }
    debug!("Message metadata: {:?}", message.custom_metadata);

    // Get tags if they exist
    let tags_value = mctx
        .get("cw.tags")
        .and_then(|tags_json| serde_json::from_str::<Value>(&tags_json).ok());

    // Build the body with tags at root level
    let body = if message.has_metadata() {
        // If there's metadata, use the JsonMessage structure
        let mut body_value = serde_json::to_value(&message).unwrap_or(message.message);

        // If tags exist, merge them at root level
        if let Some(tags) = tags_value {
            if let Value::Object(ref mut body_map) = body_value {
                body_map.insert("cw.tags".to_string(), tags);
            }
        }
        body_value
    } else {
        // No metadata - check if we need to wrap message or add tags
        // Strings are wrapped with "text" key, non-object JSON values (arrays/numbers/bools/null) are wrapped with "message" key
        match (message.message, tags_value) {
            (Value::String(text), Some(tags)) => {
                // String message with tags - wrap in object with "text" key and add tags at root
                let mut obj = serde_json::Map::new();
                obj.insert("text".to_string(), Value::String(text));
                obj.insert("cw.tags".to_string(), tags);
                Value::Object(obj)
            }
            (msg, Some(tags)) => {
                // JSON message with tags - merge tags into the object at root level
                if let Value::Object(mut obj) = msg {
                    // Message is already an object - merge tags directly
                    obj.insert("cw.tags".to_string(), tags);
                    Value::Object(obj)
                } else {
                    // Message is array/number/bool/null - wrap in object with "message" key
                    let mut obj = serde_json::Map::new();
                    obj.insert("message".to_string(), msg);
                    obj.insert("cw.tags".to_string(), tags);
                    Value::Object(obj)
                }
            }
            (msg, None) => {
                // No tags - return message as-is (backward compatibility)
                msg
            }
        }
    };

    ProcessedLog {
        application_name,
        subsystem_name,
        severity,
        body,
        timestamp: now,
    }
}

async fn send_logs(
    exporter: DynLogExporter,
    logs: Vec<ProcessedLog>,
    is_rds: bool,
) -> Result<(), Error> {
    let number_of_logs = logs.len();
    let start_time = Instant::now();
    if is_rds {
        exporter.export_rds(logs).await?;
    } else {
        exporter.export(logs).await?;
    }
    tracing::info!(
        "Delivered {} log records in {}ms.",
        number_of_logs,
        start_time.elapsed().as_millis()
    );
    Ok(())
}

// fn dynamic_metadata_value(mctx: process::MetadataContext, value: String) -> String {}

fn get_severity_level(message: &str) -> LogSeverity {
    let mut severity: LogSeverity = LogSeverity::Info;

    if message.to_lowercase().contains("debug") {
        severity = LogSeverity::Debug;
    }
    if message.to_lowercase().contains("verbose") || message.to_lowercase().contains("trace") {
        severity = LogSeverity::Verbose;
    }
    if message.to_lowercase().contains("info") {
        severity = LogSeverity::Info;
    }
    if message.to_lowercase().contains("warn") || message.to_lowercase().contains("warning") {
        severity = LogSeverity::Warn;
    }
    if message.to_lowercase().contains("error") {
        severity = LogSeverity::Error;
    }
    if message.to_lowercase().contains("fatal")
        || message.to_lowercase().contains("panic")
        || message.to_lowercase().contains("critical")
    {
        severity = LogSeverity::Critical;
    }

    severity
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logs::config::LogExportConfig;
    use serial_test::serial;
    use std::sync::{Arc, Mutex};

    const KINESIS_SOURCE_ARN_KEY: &str = "kinesis.event.source_arn";
    const KINESIS_SOURCE_ARN: &str = "arn:aws:kinesis:region:account:stream/source";

    struct AlwaysFailingExporter;

    #[async_trait::async_trait]
    impl crate::logs::exporter::LogExporter for AlwaysFailingExporter {
        async fn export(
            &self,
            _logs: Vec<ProcessedLog>,
        ) -> Result<(), crate::logs::exporter::LogExportError> {
            Err(crate::logs::exporter::LogExportError::OversizedRecord)
        }
    }

    #[derive(Default)]
    struct RecordingExporter {
        logs: Mutex<Vec<ProcessedLog>>,
        batch_sizes: Mutex<Vec<usize>>,
    }

    impl RecordingExporter {
        fn take_logs(&self) -> Vec<ProcessedLog> {
            std::mem::take(&mut self.logs.lock().unwrap())
        }

        fn batch_sizes(&self) -> Vec<usize> {
            self.batch_sizes.lock().unwrap().clone()
        }
    }

    #[async_trait::async_trait]
    impl crate::logs::exporter::LogExporter for RecordingExporter {
        async fn export(
            &self,
            logs: Vec<ProcessedLog>,
        ) -> Result<(), crate::logs::exporter::LogExportError> {
            self.batch_sizes.lock().unwrap().push(logs.len());
            self.logs.lock().unwrap().extend(logs);
            Ok(())
        }
    }

    fn test_config() -> Config {
        Config {
            newline_pattern: String::new(),
            blocking_pattern: String::new(),
            log_stream_filter: None,
            sampling: 1,
            logs_per_batch: 500,
            integration_type: IntegrationType::S3,
            app_name: None,
            sub_name: None,
            export: LogExportConfig::CoralogixRest {
                endpoint: "test".to_string(),
                api_key: "test".to_string().into(),
            },
            max_elapsed_time: 250,
            csv_delimiter: ",".to_string(),
            batches_max_size: 4,
            batches_max_concurrency: 10,
            add_metadata: String::new(),
            dlq_arn: None,
            dlq_url: None,
            dlq_retry_limit: None,
            dlq_s3_bucket: None,
            lambda_assume_role: None,
            starlark_script: None,
            starlark_transform_after_metadata: false,
            enable_log_group_tags: false,
            log_group_tags_cache_ttl_seconds: 300,
            disable_log_severity_detection: false,
        }
    }

    #[tokio::test]
    async fn cloudwatch_rest_export_adds_rds_headers_only_for_rds_log_groups() {
        use aws_lambda_events::cloudwatch_logs::LogEntry;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/logs/v1/singles"))
            .respond_with(ResponseTemplate::new(200))
            .expect(4)
            .mount(&server)
            .await;
        let mut config = test_config();
        config.integration_type = IntegrationType::CloudWatch;
        config.export = LogExportConfig::CoralogixRest {
            endpoint: server.uri(),
            api_key: "test".into(),
        };
        let exporter = crate::logs::exporter::build_exporter(&config).unwrap();
        let aws_config = aws_config::SdkConfig::builder().build();
        let logs_client = aws_sdk_cloudwatchlogs::Client::from_conf(
            aws_sdk_cloudwatchlogs::Config::builder()
                .behavior_version(aws_config::BehaviorVersion::latest())
                .http_client(aws_smithy_http_client::test_util::StaticReplayClient::new(
                    vec![],
                ))
                .build(),
        );

        for log_group in [
            "/aws/rds/instance/example/postgresql",
            "/aws/lambda/example",
            "/aws/rds/cluster/example/postgresql",
            "/aws/rds-like/example",
        ] {
            let mut entry = LogEntry::default();
            entry.message = "example log".to_string();
            let mut event = AwsLogs::default();
            event.data.log_group = log_group.to_string();
            event.data.message_type = "DATA_MESSAGE".to_string();
            event.data.log_events.push(entry);
            process::cloudwatch_logs(
                &process::MetadataContext::new(),
                event,
                exporter.clone(),
                &config,
                &logs_client,
                &aws_config,
            )
            .await
            .unwrap();
        }

        let requests = server.received_requests().await.unwrap();
        for (request, is_rds) in requests.iter().zip([true, false, true, false]) {
            assert_eq!(
                request.headers.get("cx-source-integration-type"),
                is_rds.then_some(&http::HeaderValue::from_static("infra-monitoring-db")),
            );
            assert_eq!(
                request.headers.get("cx-entity-type"),
                is_rds.then_some(&http::HeaderValue::from_static("logs")),
            );
        }
    }

    #[tokio::test]
    async fn mixed_kinesis_records_stay_in_one_otlp_batch() {
        let mut config = test_config();
        config.integration_type = IntegrationType::Kinesis;
        config.export = LogExportConfig::CollectorOtlpGrpc {
            endpoint: "http://collector:4317".into(),
            headers: Default::default(),
        };
        let logs = [
            "/aws/lambda/example",
            "/aws/rds/instance/example/postgresql",
        ]
        .map(|group| LogWithMeta {
            log: group.to_string(),
            mctx: metadata_context([("cw.log.group", group)]),
        })
        .into();
        let exporter = Arc::new(RecordingExporter::default());
        process_batches_with_meta(
            logs,
            "app",
            "sub",
            &config,
            exporter.clone(),
            &aws_config::SdkConfig::builder().build(),
        )
        .await
        .unwrap();
        assert_eq!(exporter.batch_sizes(), [2]);
        assert_eq!(exporter.take_logs()[0].body, "/aws/lambda/example");
    }

    #[tokio::test]
    async fn kinesis_rest_export_tags_only_rds_log_group_batches() {
        use aws_lambda_events::kinesis::KinesisEventRecord;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/logs/v1/singles"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        let mut config = test_config();
        config.integration_type = IntegrationType::Kinesis;
        config.export = LogExportConfig::CoralogixRest {
            endpoint: server.uri(),
            api_key: "test".into(),
        };
        let exporter = crate::logs::exporter::build_exporter(&config).unwrap();

        let kinesis_record = |data: Vec<u8>| {
            let mut record = KinesisEventRecord::default();
            record.kinesis.data.0 = data;
            record
        };
        let cloudwatch_record = |log_group: &str, message: &str| {
            kinesis_record(
                serde_json::to_vec(&serde_json::json!({
                    "owner": "123456789012",
                    "logGroup": log_group,
                    "logStream": "stream",
                    "subscriptionFilters": [],
                    "messageType": "DATA_MESSAGE",
                    "logEvents": [{"id": "1", "timestamp": 0, "message": message}]
                }))
                .unwrap(),
            )
        };
        let records = vec![
            cloudwatch_record("/aws/rds/instance/example/postgresql", "rds log"),
            kinesis_record(b"raw kinesis log".to_vec()),
            cloudwatch_record("/aws/lambda/example", "lambda log"),
        ];

        process::kinesis_logs(
            &process::MetadataContext::new(),
            records,
            exporter,
            &config,
            &aws_config::SdkConfig::builder().build(),
        )
        .await
        .unwrap();

        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 2);
        let (tagged, untagged): (Vec<_>, Vec<_>) = requests.iter().partition(|request| {
            let source = request.headers.get("cx-source-integration-type");
            let entity = request.headers.get("cx-entity-type");
            assert!(
                (source.is_none() && entity.is_none())
                    || (source == Some(&http::HeaderValue::from_static("infra-monitoring-db"))
                        && entity == Some(&http::HeaderValue::from_static("logs")))
            );
            source.is_some()
        });
        assert_eq!(tagged.len(), 1);
        let body = |request: &&wiremock::Request| {
            let mut body = String::new();
            std::io::Read::read_to_string(
                &mut flate2::read::GzDecoder::new(request.body.as_slice()),
                &mut body,
            )
            .unwrap();
            body
        };
        let tagged: String = tagged.iter().map(body).collect();
        let untagged: String = untagged.iter().map(body).collect();
        assert!(tagged.contains("rds log"));
        assert!(!tagged.contains("lambda log"));
        assert!(!tagged.contains("raw kinesis log"));
        assert!(untagged.contains("lambda log"));
        assert!(untagged.contains("raw kinesis log"));
        assert!(!untagged.contains("rds log"));
    }

    fn starlark_config(add_metadata: &str, after_metadata: bool, script: &str) -> Config {
        let mut config = test_config();
        config.add_metadata = add_metadata.to_string();
        config.starlark_script = Some(script.to_string());
        config.starlark_transform_after_metadata = after_metadata;
        config
    }

    fn metadata_context<const N: usize>(entries: [(&str, &str); N]) -> process::MetadataContext {
        let metadata = process::MetadataContext::default();
        for (key, value) in entries {
            metadata.insert(key.to_string(), Some(value.to_string()));
        }
        metadata
    }

    async fn capture_logs(
        config: &Config,
        metadata: &process::MetadataContext,
        logs: &[&str],
        app: &str,
        subsystem: &str,
    ) -> Vec<ProcessedLog> {
        crate::logs::transform::reset_cache().await;
        let exporter = Arc::new(RecordingExporter::default());
        let sdk_config = aws_config::SdkConfig::builder().build();
        process_batches(
            logs.iter().map(|log| (*log).to_string()).collect(),
            app,
            subsystem,
            config,
            metadata,
            exporter.clone(),
            &sdk_config,
        )
        .await
        .unwrap();
        exporter.take_logs()
    }

    async fn capture_logs_with_metadata(
        config: &Config,
        logs: Vec<LogWithMeta>,
        app: &str,
        subsystem: &str,
    ) -> Vec<ProcessedLog> {
        crate::logs::transform::reset_cache().await;
        let exporter = Arc::new(RecordingExporter::default());
        let sdk_config = aws_config::SdkConfig::builder().build();
        process_batches_with_meta(logs, app, subsystem, config, exporter.clone(), &sdk_config)
            .await
            .unwrap();
        exporter.take_logs()
    }

    #[tokio::test]
    async fn process_batches_propagates_export_failure() {
        let config = test_config();
        let metadata = process::MetadataContext::default();
        let sdk_config = aws_config::SdkConfig::builder().build();

        let error = process_batches(
            vec!["one log".to_string()],
            "app",
            "sub",
            &config,
            &metadata,
            std::sync::Arc::new(AlwaysFailingExporter),
            &sdk_config,
        )
        .await
        .unwrap_err();

        assert_eq!(
            error.to_string(),
            "one encoded OTLP log record exceeds the configured request limit"
        );
    }

    #[tokio::test]
    #[serial]
    async fn default_starlark_transform_still_runs_before_metadata() {
        let config = starlark_config(
            KINESIS_SOURCE_ARN_KEY,
            false,
            r#"
def transform(event):
    event["saw_metadata"] = "kinesis.event.source_arn" in event
    return [event]
"#,
        );
        let metadata = metadata_context([(KINESIS_SOURCE_ARN_KEY, KINESIS_SOURCE_ARN)]);
        let logs = capture_logs(
            &config,
            &metadata,
            &[r#"{"message":"critical failure"}"#],
            "app",
            "sub",
        )
        .await;

        assert_eq!(logs.len(), 1);
        assert_eq!(
            logs[0].body,
            serde_json::json!({
                "message": {"message": "critical failure", "saw_metadata": false},
                "kinesis.event.source_arn": KINESIS_SOURCE_ARN,
            })
        );
    }

    // CDS-3217: names must come from fields the post-metadata script writes. The
    // script copies OTel resource attributes to root fields the name templates
    // read, and falls back to fixed names for logs without them.
    #[tokio::test]
    #[serial]
    async fn post_metadata_names_come_from_fields_the_script_writes() {
        let config = starlark_config(
            KINESIS_SOURCE_ARN_KEY,
            true,
            r#"
def transform(event):
    log = event.get("message", {})
    attrs = log.get("resource", {}).get("attributes", {}) if type(log) == "dict" else {}
    event["cx_application_name"] = attrs.get("cx.application.name", "kinesis")
    event["cx_subsystem_name"] = attrs.get("cx.subsystem.name", "kinesis-logs")
    return [event]
"#,
        );
        let metadata = || metadata_context([(KINESIS_SOURCE_ARN_KEY, KINESIS_SOURCE_ARN)]);
        let logs = capture_logs_with_metadata(
            &config,
            vec![
                LogWithMeta {
                    log: r#"{"msg":"legacy format"}"#.to_string(),
                    mctx: metadata(),
                },
                LogWithMeta {
                    log: r#"{"body":"otel","resource":{"attributes":{"cx.application.name":"payments","cx.subsystem.name":"api"}}}"#.to_string(),
                    mctx: metadata(),
                },
            ],
            "{{ $.cx_application_name }}",
            "{{ $.cx_subsystem_name }}",
        )
        .await;

        let names = logs
            .iter()
            .map(|log| (log.application_name.as_str(), log.subsystem_name.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            vec![("kinesis", "kinesis-logs"), ("payments", "api")]
        );
    }

    // An unchanged path must keep the name resolved from the raw log, even though the
    // metadata envelope makes `message.app` resolve to the raw log's top-level `app`.
    #[tokio::test]
    #[serial]
    async fn post_metadata_identity_script_keeps_names_resolved_from_the_raw_log() {
        let config = starlark_config(
            KINESIS_SOURCE_ARN_KEY,
            true,
            r#"
def transform(event):
    return [event]
"#,
        );
        let logs = capture_logs_with_metadata(
            &config,
            vec![LogWithMeta {
                log: r#"{"app":"outer","sub":"outer-sub","message":{"app":"inner","sub":"inner-sub"}}"#
                    .to_string(),
                mctx: metadata_context([(KINESIS_SOURCE_ARN_KEY, KINESIS_SOURCE_ARN)]),
            }],
            "{{ $.message.app }}",
            "{{ $.message.sub }}",
        )
        .await;

        assert_eq!(logs.len(), 1);
        assert_eq!(
            (
                logs[0].application_name.as_str(),
                logs[0].subsystem_name.as_str()
            ),
            ("inner", "inner-sub")
        );
    }

    // Changing the value at the same path is an intentional update and is used; the
    // subsystem path is untouched and keeps its earlier name.
    #[tokio::test]
    #[serial]
    async fn post_metadata_changed_value_at_same_path_updates_only_that_name() {
        let config = starlark_config(
            KINESIS_SOURCE_ARN_KEY,
            true,
            r#"
def transform(event):
    event["message"]["app"] = "changed"
    return [event]
"#,
        );
        let logs = capture_logs_with_metadata(
            &config,
            vec![LogWithMeta {
                log: r#"{"app":"outer","sub":"outer-sub","message":{"app":"inner","sub":"inner-sub"}}"#
                    .to_string(),
                mctx: metadata_context([(KINESIS_SOURCE_ARN_KEY, KINESIS_SOURCE_ARN)]),
            }],
            "{{ $.message.app }}",
            "{{ $.message.sub }}",
        )
        .await;

        assert_eq!(logs.len(), 1);
        assert_eq!(
            (
                logs[0].application_name.as_str(),
                logs[0].subsystem_name.as_str()
            ),
            ("changed", "inner-sub")
        );
    }

    // Plain field paths are names too (`extract_json_value` reads them as direct
    // paths), so they follow the same rule as `{{ $.path }}` templates.
    #[tokio::test]
    #[serial]
    async fn post_metadata_plain_path_names_follow_changed_fields() {
        let config = starlark_config(
            KINESIS_SOURCE_ARN_KEY,
            true,
            r#"
def transform(event):
    return [{"app": "new-app", "sub": "new-sub", "metadata": {"app": {"name": "new-dotted"}}}]
"#,
        );
        let input = || LogWithMeta {
            log: r#"{"app":"old-app","sub":"old-sub","metadata":{"app":{"name":"old-dotted"}}}"#
                .to_string(),
            mctx: metadata_context([(KINESIS_SOURCE_ARN_KEY, KINESIS_SOURCE_ARN)]),
        };

        let plain = capture_logs_with_metadata(&config, vec![input()], "app", "sub").await;
        assert_eq!(
            (
                plain[0].application_name.as_str(),
                plain[0].subsystem_name.as_str()
            ),
            ("new-app", "new-sub")
        );

        let dotted =
            capture_logs_with_metadata(&config, vec![input()], "metadata.app.name", "sub").await;
        assert_eq!(dotted[0].application_name, "new-dotted");
    }

    // A literal name matches no field the script writes, so it is never replaced.
    #[tokio::test]
    #[serial]
    async fn post_metadata_literal_names_stay_unchanged() {
        let config = starlark_config(
            KINESIS_SOURCE_ARN_KEY,
            true,
            r#"
def transform(event):
    return [{"app": "new-app", "sub": "new-sub"}]
"#,
        );
        let logs = capture_logs_with_metadata(
            &config,
            vec![LogWithMeta {
                log: r#"{"app":"old-app"}"#.to_string(),
                mctx: metadata_context([(KINESIS_SOURCE_ARN_KEY, KINESIS_SOURCE_ARN)]),
            }],
            "payments",
            "payments-api",
        )
        .await;
        assert_eq!(
            (
                logs[0].application_name.as_str(),
                logs[0].subsystem_name.as_str()
            ),
            ("payments", "payments-api")
        );
    }

    #[tokio::test]
    #[serial]
    async fn post_metadata_fan_out_names_each_record_from_its_own_body() {
        let config = starlark_config(
            KINESIS_SOURCE_ARN_KEY,
            true,
            r#"
def transform(event):
    return [{"app": "primary"}, {"app": "secondary"}, {"no_app": True}]
"#,
        );
        let logs = capture_logs_with_metadata(
            &config,
            vec![LogWithMeta {
                log: r#"{"app":"original"}"#.to_string(),
                mctx: metadata_context([(KINESIS_SOURCE_ARN_KEY, "stream-A")]),
            }],
            "{{ $.app }}",
            "sub",
        )
        .await;

        // The third record has no `app`, so it keeps the pre-transform name.
        let names = logs
            .iter()
            .map(|log| log.application_name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["primary", "secondary", "original"]);
    }

    #[tokio::test]
    #[serial]
    async fn post_metadata_starlark_preserves_record_context_during_fan_out() {
        let config = starlark_config(
            KINESIS_SOURCE_ARN_KEY,
            true,
            r#"
def transform(event):
    source = event.pop("kinesis.event.source_arn")
    event["observed_metadata"] = source
    event["message"]["route"] = "after"
    if source == "stream-A":
        return [event, {"copy_of_source": source}]
    return [event]
"#,
        );
        let logs = capture_logs_with_metadata(
            &config,
            vec![
                LogWithMeta {
                    log: r#"{"route":"before-a","level":"critical"}"#.to_string(),
                    mctx: metadata_context([(KINESIS_SOURCE_ARN_KEY, "stream-A")]),
                },
                LogWithMeta {
                    log: r#"{"route":"before-b","level":"info"}"#.to_string(),
                    mctx: metadata_context([(KINESIS_SOURCE_ARN_KEY, "stream-B")]),
                },
            ],
            "{{ $.route }}",
            "sub",
        )
        .await;

        let routing = logs
            .iter()
            .map(|log| {
                (
                    log.application_name.as_str(),
                    log.subsystem_name.as_str(),
                    log.severity,
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(
            routing,
            vec![
                ("before-a", "sub", LogSeverity::Critical),
                ("before-a", "sub", LogSeverity::Critical),
                ("before-b", "sub", LogSeverity::Info),
            ]
        );
        assert_eq!(logs[0].timestamp, logs[1].timestamp);
        assert_eq!(
            logs.iter().map(|log| log.body.clone()).collect::<Vec<_>>(),
            vec![
                serde_json::json!({
                    "message": {"route": "after", "level": "critical"},
                    "observed_metadata": "stream-A",
                }),
                serde_json::json!({"copy_of_source": "stream-A"}),
                serde_json::json!({
                    "message": {"route": "after", "level": "info"},
                    "observed_metadata": "stream-B",
                }),
            ]
        );
    }

    #[tokio::test]
    #[serial]
    async fn post_metadata_starlark_failure_passes_through_enriched_body() {
        let config = starlark_config(
            "cw.log.group",
            true,
            r#"
def transform(event):
    return [event["missing"]]
"#,
        );
        let metadata = metadata_context([("cw.log.group", "/aws/lambda/source")]);
        let logs = capture_logs(&config, &metadata, &["plain text"], "app", "sub").await;
        assert_eq!(logs.len(), 1);
        assert_eq!(
            logs[0].body,
            serde_json::json!({
                "message": "plain text",
                "cw.log.group": "/aws/lambda/source",
            })
        );
    }

    #[tokio::test]
    async fn final_transformed_bodies_are_rebatched_only_for_rest() {
        let mut config = test_config();
        config.batches_max_size = 1;
        config.starlark_transform_after_metadata = true;
        let body = "x".repeat(600 * 1024);
        let log = |body| ProcessedLog {
            application_name: "app".to_string(),
            subsystem_name: "sub".to_string(),
            body: Value::String(body),
            severity: LogSeverity::Info,
            timestamp: OffsetDateTime::UNIX_EPOCH,
        };
        let logs = || vec![log(body.clone()), log(body.clone())];

        let rest_exporter = Arc::new(RecordingExporter::default());
        send_transformed_logs(rest_exporter.clone(), logs(), &config)
            .await
            .unwrap();
        assert_eq!(rest_exporter.batch_sizes(), [1, 1]);

        config.export = LogExportConfig::CollectorOtlpGrpc {
            endpoint: "http://collector:4317".to_string(),
            headers: Default::default(),
        };
        let otlp_exporter = Arc::new(RecordingExporter::default());
        send_transformed_logs(otlp_exporter.clone(), logs(), &config)
            .await
            .unwrap();
        assert_eq!(otlp_exporter.batch_sizes(), [2]);
    }

    #[test]
    fn severity_detection_can_be_disabled_without_changing_the_log_body() {
        let log = r#"{"message":"critical failure","severity":"ERROR"}"#;
        let mctx = process::MetadataContext::default();

        let enabled =
            convert_to_processed_log(log.to_string(), "app", "sub", &mctx, &test_config());
        assert_eq!(enabled.severity, LogSeverity::Critical);

        let mut disabled_config = test_config();
        disabled_config.disable_log_severity_detection = true;
        let disabled =
            convert_to_processed_log(log.to_string(), "app", "sub", &mctx, &disabled_config);

        assert_eq!(disabled.severity, LogSeverity::Info);
        assert_eq!(
            disabled.body,
            serde_json::json!({"message":"critical failure","severity":"ERROR"})
        );
    }

    #[test]
    fn enabled_severity_detection_preserves_existing_keyword_mapping() {
        for (message, expected) in [
            ("debug", LogSeverity::Debug),
            ("trace", LogSeverity::Verbose),
            ("info", LogSeverity::Info),
            ("warning", LogSeverity::Warn),
            ("error", LogSeverity::Error),
            ("panic", LogSeverity::Critical),
        ] {
            assert_eq!(get_severity_level(message), expected);
        }
    }

    #[test]
    fn test_extract_json_value_simple() {
        let log = r#"{"eventSource": "aws:s3", "message": "test"}"#;
        let result = extract_json_value(log, "eventSource");
        assert_eq!(result, Some("aws:s3".to_string()));
    }

    #[test]
    fn test_extract_json_value_nested() {
        let log = r#"{"metadata": {"app": {"name": "test-app"}}}"#;
        let result = extract_json_value(log, "metadata.app.name");
        assert_eq!(result, Some("test-app".to_string()));
    }

    #[test]
    fn test_extract_json_value_non_string() {
        let log = r#"{"count": 42, "active": true}"#;
        assert_eq!(extract_json_value(log, "count"), Some("42".to_string()));
        assert_eq!(extract_json_value(log, "active"), Some("true".to_string()));
    }

    #[test]
    fn test_extract_json_value_missing() {
        let log = r#"{"eventSource": "aws:s3"}"#;
        let result = extract_json_value(log, "nonexistent");
        assert_eq!(result, None);
    }

    #[test]
    fn test_extract_json_value_invalid_json() {
        let log = "not a json";
        let result = extract_json_value(log, "any.path");
        assert_eq!(result, None);
    }

    #[test]
    fn test_extract_json_value_template_syntax() {
        let log = r#"{"metadata": {"app": {"name": "test-app"}}}"#;

        // Test different spacing in template
        assert_eq!(
            extract_json_value(log, "{{$.metadata.app.name}}"),
            Some("test-app".to_string())
        );
        assert_eq!(
            extract_json_value(log, "{{ $.metadata.app.name }}"),
            Some("test-app".to_string())
        );
        assert_eq!(
            extract_json_value(log, "{{    $.metadata.app.name    }}"),
            Some("test-app".to_string())
        );

        // Test direct path still works
        assert_eq!(
            extract_json_value(log, "metadata.app.name"),
            Some("test-app".to_string())
        );
    }

    #[test]
    fn test_convert_to_processed_log_with_json_extraction() {
        let log = r#"{"app": "json-app", "subsystem": "json-subsystem"}"#;
        let app_name = "{{ $.app }}";
        let sub_name = "{{ $.subsystem }}";
        let mctx = process::MetadataContext::default();
        let config = test_config();

        let entry = convert_to_processed_log(log.to_string(), app_name, sub_name, &mctx, &config);

        assert_eq!(entry.application_name, "json-app");
        assert_eq!(entry.subsystem_name, "json-subsystem");
    }

    #[test]
    fn test_convert_to_processed_log_json_fallback() {
        let log = r#"{"different_key": "value"}"#;
        let app_name = "{{ $.nonexistent }}";
        let sub_name = "{{ $.missing }}";
        let mctx = process::MetadataContext::default();
        let config = test_config();

        let entry = convert_to_processed_log(log.to_string(), app_name, sub_name, &mctx, &config);

        // With improved fallback, when JSON extraction fails and no metadata exists,
        // it should fall back to sensible defaults instead of returning template strings
        assert_eq!(entry.application_name, "unknown-application");
        assert_eq!(entry.subsystem_name, "unknown-subsystem");
    }

    #[test]
    fn test_convert_to_processed_log_nested_json() {
        let log = r#"{
            "metadata": {
                "application": {
                    "name": "nested-app",
                    "environment": "production"
                },
                "service": {
                    "type": "web",
                    "instance": "worker-1"
                }
            }
        }"#;

        let app_name = "{{ $.metadata.application.name }}";
        let sub_name = "{{ $.metadata.service.type }}";
        let mctx = process::MetadataContext::default();
        let config = test_config();

        let entry = convert_to_processed_log(log.to_string(), app_name, sub_name, &mctx, &config);

        assert_eq!(entry.application_name, "nested-app");
        assert_eq!(entry.subsystem_name, "web");
    }

    #[test]
    fn test_json_path_spacing_variations() {
        let log = r#"{
            "key": "value1",
            "nested": {
                "key": "value2"
            }
        }"#;

        // Test different spacing variations
        let variations = [
            "{{$.key}}",
            "{{ $.key }}",
            "{{$.key  }}",
            "{{  $.key}}",
            "{{    $.key    }}",
            "{{$.nested.key}}",
            "{{ $.nested.key }}",
            "{{    $.nested.key    }}",
        ];

        for template in variations {
            let entry = convert_to_processed_log(
                log.to_string(),
                template,
                "default-sub",
                &process::MetadataContext::default(),
                &test_config(),
            );

            let expected = if template.contains("nested") {
                "value2"
            } else {
                "value1"
            };

            assert_eq!(
                entry.application_name, expected,
                "Failed for template: {}",
                template
            );
        }
    }

    #[test]
    fn test_convert_to_processed_log_regex_fallback() {
        let log = r#"{"message": "test log"}"#;
        let mctx = process::MetadataContext::default();

        // Set up CloudWatch metadata
        mctx.insert(
            "cw.log.group".to_string(),
            Some("/ecs/my-service-prod_logs_abc123".to_string()),
        );
        mctx.insert("cw.log.stream".to_string(), Some("my-stream".to_string()));

        let config = test_config();

        // Test case 1: Customer's regex that should extract "my-service"
        let customer_regex =
            r#"{{ cw.log.group | r'^/ecs/([a-z0-9-]+?)(?:-[a-z]+)?_logs_[a-z0-9]+$|^(.*)$' }}"#;
        let entry = convert_to_processed_log(
            log.to_string(),
            customer_regex,
            "{{ cw.log.stream }}",
            &mctx,
            &config,
        );

        assert_eq!(entry.application_name, "my-service");
        assert_eq!(entry.subsystem_name, "my-stream");

        // Test case 2: Regex that doesn't match - should fall back to raw log group value
        let non_matching_regex = r#"{{ cw.log.group | r'^/this/will/never/match/([a-z]+)$' }}"#;
        let entry = convert_to_processed_log(
            log.to_string(),
            non_matching_regex,
            "{{ cw.log.stream }}",
            &mctx,
            &config,
        );

        assert_eq!(entry.application_name, "/ecs/my-service-prod_logs_abc123"); // Raw value fallback
        assert_eq!(entry.subsystem_name, "my-stream");

        // Test case 3: Missing metadata key - should use defaults since it's a template
        let missing_key_regex = r#"{{ nonexistent.key | r'^(.*)$' }}"#;
        let entry = convert_to_processed_log(
            log.to_string(),
            missing_key_regex,
            missing_key_regex,
            &mctx,
            &config,
        );

        // Should use defaults since templates reference non-existent metadata keys
        assert_eq!(entry.application_name, "unknown-application");
        assert_eq!(entry.subsystem_name, "unknown-subsystem");

        // Test case 4: Template references missing metadata key - should use defaults, not hierarchy
        let empty_mctx = process::MetadataContext::default();
        empty_mctx.insert("s3.bucket".to_string(), Some("test-bucket".to_string()));
        empty_mctx.insert(
            "s3.object.key".to_string(),
            Some("logs/app.log".to_string()),
        );

        // Using realistic CloudWatch template but no CloudWatch metadata available
        let cw_template =
            r#"{{ cw.log.group | r'^/ecs/([a-z0-9-]+?)(?:-[a-z]+)?_logs_[a-z0-9]+$|^(.*)$' }}"#;

        let entry = convert_to_processed_log(
            log.to_string(),
            cw_template, // App name template references cw.log.group (not available)
            "{{ cw.log.stream }}", // Subsystem template references cw.log.stream (not available)
            &empty_mctx,
            &config,
        );

        // Should use defaults since templates reference non-existent metadata keys
        assert_eq!(entry.application_name, "unknown-application");
        assert_eq!(entry.subsystem_name, "unknown-subsystem");

        // Test case 5: No metadata at all - should use default fallbacks
        let completely_empty_mctx = process::MetadataContext::default();

        let entry = convert_to_processed_log(
            log.to_string(),
            missing_key_regex,
            missing_key_regex,
            &completely_empty_mctx,
            &config,
        );

        assert_eq!(entry.application_name, "unknown-application");
        assert_eq!(entry.subsystem_name, "unknown-subsystem");
    }

    #[test]
    fn test_kinesis_no_app_name_configured() {
        let log = r#"{"message": "test log from kinesis"}"#;
        let mctx = process::MetadataContext::default();

        // Set up CloudWatch metadata that would be available from Kinesis
        mctx.insert(
            "cw.log.group".to_string(),
            Some("/aws/lambda/my-function".to_string()),
        );
        mctx.insert(
            "cw.log.stream".to_string(),
            Some("2024/01/01/my-stream".to_string()),
        );

        let config = test_config();

        // Test: When no app_name is configured, Kinesis uses "NO APPLICATION NAME"
        let entry = convert_to_processed_log(
            log.to_string(),
            "NO APPLICATION NAME", // This is what kinesis_logs passes when config.app_name is None
            "NO SUBSYSTEM NAME",   // This is what kinesis_logs passes when config.sub_name is None
            &mctx,
            &config,
        );

        // Since "NO APPLICATION NAME" is not a template, it gets processed by our improved fallback
        // The evaluate() method returns it as-is because it's not a template (no {{ }})
        // So the final result should be the literal string
        assert_eq!(entry.application_name, "NO APPLICATION NAME");
        assert_eq!(entry.subsystem_name, "NO SUBSYSTEM NAME");
    }

    #[test]
    fn test_dynamic_fallback_when_regex_fails() {
        let log = r#"{"message": "test log"}"#;
        let mctx = process::MetadataContext::default();

        // Set up metadata where the key exists but won't match the regex
        mctx.insert(
            "cw.log.group".to_string(),
            Some("/not-matching-ecs-pattern".to_string()),
        );
        mctx.insert("s3.bucket".to_string(), Some("backup-bucket".to_string()));

        let config = test_config();

        // Scenario 1: Key exists, regex fails → should return raw value of the specific key
        let failing_regex = r#"{{ cw.log.group | r'^/ecs/([a-z0-9-]+?)_logs_[a-z0-9]+$' }}"#;

        let entry = convert_to_processed_log(
            log.to_string(),
            failing_regex,
            "{{ cw.log.group }}", // Simple template without regex
            &mctx,
            &config,
        );

        // Dynamic fallback: uses raw value of cw.log.group (the key referenced in template)
        assert_eq!(entry.application_name, "/not-matching-ecs-pattern");
        assert_eq!(entry.subsystem_name, "/not-matching-ecs-pattern");

        // Scenario 2: Key doesn't exist → should use defaults (not hierarchy)
        let missing_key_template = r#"{{ nonexistent.key | r'^(.*)$' }}"#;

        let entry2 = convert_to_processed_log(
            log.to_string(),
            missing_key_template,
            missing_key_template,
            &mctx,
            &config,
        );

        // Templates with missing keys use defaults, not hierarchy
        assert_eq!(entry2.application_name, "unknown-application");
        assert_eq!(entry2.subsystem_name, "unknown-subsystem");

        // Scenario 3: Non-template values → should return as-is when not JSON paths
        let entry3 = convert_to_processed_log(
            log.to_string(),
            "some-plain-app-name", // Not a template, not a JSON path
            "some-plain-sub-name", // Not a template, not a JSON path
            &mctx,
            &config,
        );

        // Non-template values should return the original input string
        assert_eq!(entry3.application_name, "some-plain-app-name");
        assert_eq!(entry3.subsystem_name, "some-plain-sub-name");
    }

    #[test]
    fn test_all_metadata_keys_dynamic_fallback() {
        let log = r#"{"message": "test log"}"#;
        let config = test_config();

        // All metadata keys from the documentation
        let all_metadata_keys = vec![
            // S3 metadata
            "s3.bucket",
            "s3.object.key",
            // CloudWatch metadata
            "cw.log.group",
            "cw.log.stream",
            "cw.owner",
            // Kafka metadata
            "kafka.topic",
            // Kinesis metadata
            "kinesis.event.id",
            "kinesis.event.name",
            "kinesis.event.source",
            "kinesis.event.source_arn",
            // SQS metadata
            "sqs.event.source",
            "sqs.event.id",
            // ECR metadata
            "ecr.scan.id",
            "ecr.scan.source",
        ];

        for key in all_metadata_keys {
            // Test 1: When the referenced metadata key EXISTS
            let mctx_with_key = process::MetadataContext::default();
            mctx_with_key.insert(key.to_string(), Some(format!("test-value-for-{}", key)));

            let template = format!("{{{{ {} | r'^(.*)$' }}}}", key);

            let entry = convert_to_processed_log(
                log.to_string(),
                &template,
                &template,
                &mctx_with_key,
                &config,
            );

            // Should use the specific metadata key value
            assert_eq!(
                entry.application_name,
                format!("test-value-for-{}", key),
                "Failed for metadata key '{}' when key exists",
                key
            );
            assert_eq!(
                entry.subsystem_name,
                format!("test-value-for-{}", key),
                "Failed for metadata key '{}' when key exists",
                key
            );

            // Test 2: When the referenced metadata key DOESN'T EXIST
            let mctx_without_key = process::MetadataContext::default();
            // Add some other random metadata to ensure it doesn't fall back to unrelated keys
            mctx_without_key.insert(
                "some.other.key".to_string(),
                Some("should-not-be-used".to_string()),
            );

            let entry2 = convert_to_processed_log(
                log.to_string(),
                &template,
                &template,
                &mctx_without_key,
                &config,
            );

            // Should use defaults, NOT any other available metadata
            assert_eq!(
                entry2.application_name,
                "unknown-application",
                "Failed for metadata key '{}' when key missing - should use defaults, not other metadata",
                key
            );
            assert_eq!(
                entry2.subsystem_name,
                "unknown-subsystem",
                "Failed for metadata key '{}' when key missing - should use defaults, not other metadata",
                key
            );
        }
    }

    #[test]
    fn test_into_batches_includes_empty_entries_without_filter() {
        // Without the post-transform filter, empty/whitespace strings would be batched and shipped.
        // This test validates that into_batches_of_estimated_size does not filter them -
        // the caller (process_batches) must filter before batching.
        let config = test_config();
        let logs = vec![
            "valid".to_string(),
            "".to_string(),
            "   ".to_string(),
            "\t\n".to_string(),
            "another valid".to_string(),
        ];
        let batches = into_batches_of_estimated_size(logs, &config);
        let total: usize = batches.iter().map(|b| b.len()).sum();
        assert_eq!(
            total, 5,
            "into_batches_of_estimated_size does not filter empty entries"
        );

        let flat: Vec<_> = batches.into_iter().flatten().collect();
        assert!(flat.contains(&"".to_string()));
        assert!(flat.contains(&"   ".to_string()));
    }

    #[test]
    fn test_into_batches_splits_when_exceeding_size_limit() {
        // Test that logs are split into multiple batches when total size exceeds target
        let mut config = test_config();
        config.batches_max_size = 1; // 1MB target size

        // Create logs that will exceed 1MB when combined
        // Each log is ~100KB, so 15 of them = ~1.5MB > 1MB target
        let large_log = "x".repeat(100_000);
        let logs: Vec<String> = (0..15).map(|_| large_log.clone()).collect();

        let batches = into_batches_of_estimated_size(logs, &config);

        // Should be split into multiple batches
        assert!(
            batches.len() > 1,
            "Expected multiple batches when logs exceed size limit, got {} batch(es)",
            batches.len()
        );

        // All logs should still be present
        let total_logs: usize = batches.iter().map(|b| b.len()).sum();
        assert_eq!(total_logs, 15, "All logs should be present across batches");
    }

    #[test]
    fn test_into_batches_single_batch_when_under_limit() {
        // Test that small logs stay in a single batch
        let config = test_config(); // 4MB default

        // Create 100 small logs (~10 bytes each = ~1KB total, well under 4MB)
        let logs: Vec<String> = (0..100).map(|i| format!("log_{}", i)).collect();

        let batches = into_batches_of_estimated_size(logs, &config);

        assert_eq!(batches.len(), 1, "Small logs should fit in a single batch");
        assert_eq!(batches[0].len(), 100, "All 100 logs should be in the batch");
    }

    #[test]
    fn test_into_batches_respects_overhead_estimation() {
        // Test that the 200-byte overhead per log is accounted for
        let mut config = test_config();
        config.batches_max_size = 1; // 1MB = 1,048,576 bytes

        // With 200-byte overhead, each log "costs" log.len() + 200 bytes
        // Create logs where the overhead pushes us over the limit
        // 5000 empty logs = 5000 * 200 = 1,000,000 bytes of overhead alone
        // This is close to 1MB, so adding more should split
        let logs: Vec<String> = (0..6000).map(|_| "x".to_string()).collect();

        let batches = into_batches_of_estimated_size(logs, &config);

        // With overhead, 6000 logs * (1 + 200) = ~1.2MB, should need 2 batches
        assert!(
            batches.len() >= 2,
            "Overhead should cause batch splitting, got {} batch(es)",
            batches.len()
        );
    }

    #[test]
    fn test_into_batches_large_single_log_gets_own_batch() {
        // Test that a single log larger than target size gets its own batch
        let mut config = test_config();
        config.batches_max_size = 1; // 1MB target

        let small_log = "small".to_string();
        let large_log = "x".repeat(2_000_000); // 2MB log, exceeds target
        let logs = vec![small_log.clone(), large_log.clone(), small_log.clone()];

        let batches = into_batches_of_estimated_size(logs, &config);

        // The large log should cause a batch split
        assert!(batches.len() >= 2, "Large log should cause batch splitting");

        // Verify all logs are present
        let all_logs: Vec<String> = batches.into_iter().flatten().collect();
        assert_eq!(all_logs.len(), 3, "All 3 logs should be present");
        assert!(all_logs.contains(&large_log), "Large log should be present");
    }
}
