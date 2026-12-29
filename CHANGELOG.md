# Changelog

## v1.6.1 / 2026-12-22

### 🧰 Bug fixes 🧰

- **S3Csv keeps quoted fields together.** A comma inside a quoted value, such as
  `"Amazon Web Services, Inc."` or a JSON column in a CUR 2.0 export, no longer
  splits the value and moves the columns after it. Outer quotes are removed and
  `""` becomes `"`. A quoted number (`"1"`) is now sent as a number. Lines with
  no quotes, VPC flow logs and CloudFront logs do not change. Check parsing
  rules that expect the quotes in values.

## v1.6.0 / 2026-12-15

### Logs

- **Upgrade impact for RDS and Aurora logs.** Enrichment is enabled by default
  for `/aws/rds/` log groups, even with an empty `AddMetadata` setting. This can
  break parsing rules that depend on the previous log structure. Previously
  unwrapped text moves under `text`, other non-object JSON values move under
  `message`, and JSON objects gain metadata fields at the root. Test affected
  parsers and post-metadata Starlark scripts before upgrading.
- RDS and Aurora logs now include the CloudWatch log group, stream, owner,
  and the region when available.
- The shipper tags RDS and Aurora logs as `db-logs` over REST and OTLP.
  REST routing requires an endpoint that supports `cxSourceIntegrationType`.
  Older endpoints can accept the logs without applying Database Monitoring routing.
- You can select `cw.region` in `AddMetadata` for any CloudWatch log group.
- Raw Kinesis records no longer inherit CloudWatch metadata from an earlier
  record in the same batch.
- The Coralogix Rust SDK upgrade fixes REST batch size calculations and
  supports an integration type on each REST Singles entry.

## v1.5.4 / 2026-12-13

### 🔐 Security 🔐

- Update Protofetch to 0.1.23 to remove the optional `rsa` and `crypto-bigint`
  entries from the lockfile (CVE-2023-49092 and RUSTSEC-2026-0387).

## v1.5.3 / 2026-12-09

### 🔐 Security 🔐

- Update `rustix` to 1.1.6 (RUSTSEC-2026-0486) and `serde_json` to 1.0.157
  (RUSTSEC-2026-0659, -0649, -0650).

### Metrics

- **New optional `METRICS_FAIL_ON_SEND_ERROR` env var (default `false`).**
  When `true`, metrics mode fails the invocation when Coralogix answers with a non-2xx
  status, so Firehose retries the batch and finally writes it to the S3
  `processing-failed` prefix. Default keeps today's behaviour: the status is only logged.

### GovCloud

- **GovCloud ships the same build as commercial, on the AWS-LC FIPS v4 module.** NIST
  validated v4 as certificate #5596, so the GovCloud-only build on the v3 module, with
  its separate lockfile and patched `rustls-webpki`, is removed. GovCloud still runs
  with FIPS mode on, and now also gets the rustls fixes the v3 build could not take
  (RUSTSEC-2026-0285, -0346, -0348, -0349).
- **`template-govcloud.yaml` loads the shipper from the GovCloud distribution buckets
  and deploys 1.5.3.** The default code bucket for the shipper and its custom resource
  is now `coralogix-public-artifacts-<region>`, which holds every release from 1.4.23
  on, and the default release moves from 1.5.0 to 1.5.3. An existing stack changes
  only when it's updated with this template. Stacks that set `LambdaCodeBucket`,
  `CustomResourceCodeBucket`, `LambdaCodeKey` or `CustomResourceCodeKey` may need
  changes; see "Moving to the distribution buckets" in the README.

## v1.5.2 / 2026-11-12

### 💡 Enhancements 💡

- Add support for US3 region

## v1.5.1 / 2026-11-08

### 🧰 Bug fixes 🧰

- **Starlark after metadata: names now come from fields the script writes.** With
  `StarlarkTransformAfterMetadata` on, application and subsystem names were resolved
  before the script ran, so a name that reads a field the script adds fell back to
  `unknown-application` / `unknown-subsystem`. Names that read a body field (a
  `{{ $.path }}` template or a plain path) are now read again from each transformed
  record, including records the script fans out, and used where the field's value
  changed. A missing or unchanged field keeps the name resolved before the script.
  Severity and timestamp are unchanged, and nothing changes when the setting is off.

## v1.5.0 / 2026-11-05

### ✨ Features ✨

- **Custom headers on Collector delivery:** `OtlpHeaders` sends semicolon-separated
  `key=value` pairs as gRPC metadata on every export to `OTLPEndpoint` — for gateways
  that authenticate with their own header. Applies to Collector logs and Transaction
  Search spans; the direct Coralogix routes are unchanged and ignore it.

### 🔐 Security 🔐

- **Build-time dependency fixes:** pulldown-cmark 0.13.6 (RUSTSEC-2026-0433) and
  libz-sys 1.1.31 (RUSTSEC-2026-0418), in both the commercial and GovCloud lockfiles.
  Both reach the build only through the OTLP SDK's build script, not the shipped binary.

## v1.4.23 / 2026-10-29

### 🔐 Security 🔐

- **GovCloud: the eMudhra certificate fix on the NIST-validated FIPS module.** GovCloud
  now has its own build. It distrusts the 8 compromised eMudhra intermediate keys
  (CVE-2026-111943) while staying on AWS-LC FIPS v3, certificates #5314 and #5298.
  `template-govcloud.yaml` now deploys 1.4.23.

## v1.4.22 / 2026-10-25

### 🧰 Bug fixes 🧰

- **GovCloud artifacts are reachable without pinning a version:** the unversioned keys the
  Terraform module reads by default are now published to GovCloud as well, so an unpinned
  deployment there no longer resolves to a key that was never published. They track the
  release `template-govcloud.yaml` deploys rather than the newest one, so an unpinned
  deployment stays on the NIST-validated FIPS module while 1.4.20 remains opt-in.
- **A reused release tag fails the release:** a tag that already named a different commit
  was skipped with a warning, so the published artifacts and the source
  `git clone --branch <version>` resolves to could be different builds.

## v1.4.21 / 2026-10-25

### 🔐 Security 🔐

- **Dropped the unused SigV4a signing feature:** it was the only thing pulling in
  `crypto-bigint`, which has a reported timing-side-channel advisory
  (RUSTSEC-2026-0387) with no upgrade available. SigV4a is used solely for S3
  multi-region access points. If you set `DLQS3Bucket` to an access-point ARN,
  switch it to a regular bucket name in the same region.

## v1.4.20 / 2026-10-21

### 🧰 Bug fixes 🧰

- **eMudhra CA compromise (CVE-2026-111943):** Bump `webpki-roots` and `webpki-root-certs` to 1.0.10 and `rustls-webpki` to 0.103.16 (RUSTSEC-2026-0382), so every TLS path rejects the compromised eMudhra intermediates. This requires `aws-lc-rs` 1.18 (AWS-LC FIPS v4 module, submitted to NIST but not yet certified), which also lets `rustls` move to 0.23.46 and clears RUSTSEC-2026-0285/0346/0348/0349.
- **GovCloud is opt-in for 1.4.20:** `template-govcloud.yaml` keeps defaulting to 1.4.19, which uses the NIST-validated FIPS v3 module. The 1.4.20 GovCloud artifacts are published; to use them, set `LambdaCodeKey` to `coralogix-aws-shipper-<arch>-1.4.20.zip` (CloudFormation) or `source_code_version = "1.4.20"` (Terraform). 1.4.19 and earlier remain affected by CVE-2026-111943.

## v1.4.19 / 2026-10-16

### 💡 Enhancements 💡

- **Post-metadata Starlark transformation:** Add the opt-in `StarlarkTransformAfterMetadata` parameter so scripts can inspect and modify configured AWS and custom metadata before export. The default remains the existing pre-metadata behavior.
- **Transformed log batching:** Recompute REST request batches from final transformed bodies when post-metadata transformation is enabled, preventing fan-out or expanded events from creating oversized requests.

### 🧰 Bug fixes 🧰

- **Send-path future Send compliance:** Rework the send pipeline so stream futures capture only owned data, restoring compilation under the `#[async_recursion]` handler's `Send` requirement; batches are converted, transformed, and sent lazily per stream item so memory stays bounded during fan-out.
- **Typed transform results:** Preserve result types through the post-metadata transform — a log whose content is a JSON string literal (e.g. `"123"`) keeps its string type after even an identity script, and deliberate `to_json(event)` stringification survives. Script failures restore the original body verbatim.

## v1.4.18 / 2026-10-18

### 🚀 Enhancements 🚀

- **GovCloud artifacts are hosted by Coralogix:** the artifact bucket and key parameters
  in `template-govcloud.yaml` are now optional, so GovCloud deployments no longer need to
  stage the Lambda packages first. Your own bucket still works.

### 🧰 Bug fixes 🧰

- **Stack updates now pick up the new Lambda:** the template referenced keys that did not
  change between releases, so updating a stack left the function on its previous code.

### 🔐 Security 🔐

- **Artifacts carry checksums:** each one has a `<key>.sha256` alongside it, verifiable
  with `sha256sum -c`.
- **A published version is never replaced:** republishing an existing version is refused,
  and the `skip-version-check` commit-message escape that forced one is removed.

## v1.4.17 / 2026-10-14

### 🧰 Bug fixes 🧰

- **Clear dependency advisories (INFOSEC-9164):** updated the dependency tree to resolve
  eight reported advisories — `aws-smithy-json` (CVE-2026-18140), `lru`
  (RUSTSEC-2026-0253), `quinn-proto` (RUSTSEC-2026-0338/0339/0340/0341/0342), and `scc`
  (RUSTSEC-2026-0205), which leaves the tree entirely. This bumps the AWS SDK crates and
  raises the minimum supported Rust version to 1.94.1.
- **Hold the validated FIPS module:** `rustls`, `rustls-webpki` and `aws-lc-rs` stay
  pinned so the NIST-validated AWS-LC FIPS v3 module (certificates #5314 and #5298) is
  retained rather than the uncertified v4. `cargo-deny` now bans `aws-lc-rs >= 1.18`
  outright so the upgrade cannot return unnoticed.

## v1.4.16 / 2026-09-10

### 🧰 Bug fixes 🧰

- **Reject foreign triggers in traces mode:** `SQSIsSet` and `SNSIsSet` are decided by
  their ARN parameters alone, without consulting `IntegrationType` or `TelemetryMode`
  (unlike the Kinesis and MSK conditions). Switching an existing SQS or SNS stack to
  `TelemetryMode=traces` therefore left its event source mapping in place, delivering
  events the traces handler cannot read — each one failing and retrying until the
  queue's retention expired. `ValidateTracesMode` now requires the SQS and SNS ARN
  parameters to be left at their defaults. Fresh deployments were unaffected.

## v1.4.15 / 2026-09-08

### 💡 Enhancements 💡

- **Traces telemetry mode:** Add `TelemetryMode=traces`, forwarding AWS CloudWatch
  Transaction Search spans from the `aws/spans` log group as OTLP/gRPC traces. Covers
  AWS-managed services that cannot be instrumented directly, such as Step Functions,
  API Gateway and AppSync. Set `IntegrationType=CloudWatch` and
  `CloudWatchLogGroupName=aws/spans`; delivery uses the existing CloudWatch Logs
  subscription trigger. Updates `template.yaml` and `template-govcloud.yaml`.
  - Transaction Search writes each span twice, once in progress and once complete. Only
    the completed record is forwarded, so spans are not duplicated.
  - Span timestamps are parsed as 64-bit integers, attribute value types are preserved,
    and error status plus exception span events are carried through.
  - Requests are split to stay within the OTLP request size limit, and a partial
    rejection fails the batch so existing retry and DLQ handling applies.
  - Supports both OTLP routes, selected by `OTLPEndpoint` exactly as the OTLP log path
    does: direct to Coralogix (`ingress.<domain>`, resolved from the region or custom
    domain) or through a Collector, which is what makes traces work from a Lambda in a
    private subnet. The Collector route is unauthenticated, so the Coralogix API key is
    never sent to a customer-configured endpoint.
  - An unset `SubsystemName` falls back to the originating log group, matching the
    CloudWatch logs path.
  - Template rules validate the mode at deploy time: `CloudWatchLogGroupName` must be
    exactly `aws/spans`, `ApiKey` is required for direct delivery, a custom domain must
    be supplied for direct delivery, `UsePrivateLink=true` requires an `OTLPEndpoint`,
    and `EnableDLQ=true` is rejected — the dead-letter queue replays as SQS events,
    which the traces handler does not read.
  - `OTLPEndpoint` is validated at startup with the same rules as the OTLP log path
    (absolute `http`/`https` origin, no userinfo, path or query), and the parameter now
    carries an `AllowedPattern` so a whitespace-only value cannot be mistaken for a
    configured Collector. Previously such a value selected the Collector route in the
    template - suppressing `CORALOGIX_DOMAIN` - while the runtime trimmed it away, so
    the function had no endpoint to fall back to and failed on every cold start. This
    also fixes the same latent mismatch on the OTLP **log** route.

### 🧰 Known limitations 🧰

- **Child spans have no `service.name`:** AWS records `service.name` only on the root
  span of a trace. Child spans arrive with no service name and no resource identifier,
  so they are forwarded unnamed rather than being given a substituted value. Traces
  render correctly, but service-level views are incomplete. Raised with AWS; tracked
  internally by them as a feature request.
  - A span's name is derived only from its own record, never from other records in the
    same batch. Borrowing from the root of the same trace was measured on live traffic
    and rejected: CloudWatch batches a root with its first child and not the rest, so it
    named a minority of children while leaving every trace split across two services and
    making identical executions produce different data.

## v1.4.14 / 2026-08-14

### 💡 Enhancements 💡

- **Optional SNS topic KMS:** Add `SnsKmsKeyArn` to encrypt the Lambda failure-notification SNS topic with a customer-managed KMS key. Leave empty to keep the topic unencrypted. The key policy must allow `sns.amazonaws.com` and the Lambda execution role to use `kms:Decrypt` and `kms:GenerateDataKey*`. Reuses the SAM OnFailure topic logical ID so existing email subscriptions are not replaced.

## v1.4.13 / 2026-08-11

### 🧰 Bug fixes 🧰

- Update Rust dependencies and lockfile to address Dependabot security advisories:
  - `quinn-proto` → `0.11.16` (GHSA-4w2j-m93h-cj5j)
  - `serde_with` → `3.22.0` (GHSA-7gcf-g7xr-8hxj)
  - `opentelemetry_sdk` → `0.32.1` via `opentelemetry-proto` `0.32.0` (CVE-2026-48504 / GHSA-w9wp-h8wv-79jx)

## v1.4.12 / 2026-07-29

### ⚠️ Breaking changes ⚠️

- **Amazon Linux 2 runtime removed:** `FunctionRunTime=provided.al2` is no
  longer supported because release artifacts are built for Amazon Linux 2023.
  Existing stacks using `provided.al2` must change the parameter to
  `provided.al2023` when upgrading to v1.4.12.

### 💡 Enhancements 💡

- **OTLP/gRPC log export:** Add `LogExportProtocol` (`coralogix_rest` default, or `otlp_grpc`) and optional `OTLPEndpoint`. Supports Coralogix REST, direct Coralogix OTLP/gRPC (API key + domain), and unauthenticated Collector OTLP/gRPC. Updates `template.yaml`, `template-govcloud.yaml`, and README.
- **Optional severity detection:** Add `DisableLogSeverityDetection` (`false` by default). When enabled, keyword detection is skipped and logs use protocol-level `Info` severity without changing the original body. Applies to REST and OTLP/gRPC log delivery.

### 🧰 Bug fixes 🧰

- **OTLP PrivateLink routing:** Reject direct OTLP/gRPC deployments with
  `UsePrivateLink=true` unless a Collector `OTLPEndpoint` is supplied.
- **OTLP partial rejection:** Fail the logical log batch when Coralogix or a
  Collector reports rejected records, allowing existing Lambda retry/DLQ
  handling to run. Delivery remains at-least-once, so records accepted before
  the failure may be duplicated on retry. Warning-only responses with zero
  rejected records remain successful.

## v1.4.11 / 2026-07-20

### 🧰 Bug fixes 🧰

- **S3 custom resource — preserve EventBridge notifications:** Stack updates and deletion now retain the bucket's EventBridge notification setting while removing or replacing the shipper Lambda notification.

## v1.4.10 / 2026-06-19

### 💡 Enhancements 💡

- **Starlark regex builtins:** Add `re_match` and `re_sub` to `starlark_extras` for pattern matching and replacement in transformation scripts (fixes [#211](https://github.com/coralogix/coralogix-aws-shipper/issues/211)).

## v1.4.9 / 2026-06-07

### 💡 Enhancements 💡

- Enable full Checkov CloudFormation scanning in PR tests with documented resource-level baseline skips and GovCloud SNS topic encryption.

### 🧰 Bug fixes 🧰

- Update Rust lockfile to consume the Coralogix SDK security fixes and move `quinn-proto` to `0.11.14`, resolving GHSA-6xvm-j4wr-6v98 / CVE-2026-31812.

### 💡 Chore 💡

- Add CI lint coverage for Rust, CloudFormation, Python custom resources, dependency policy, and infrastructure checks.

## v1.4.8 / 2026-05-28

### 💡 Enhancements 💡

- Added FIPS support for AWS connections on Gov Cloud.

### 🧰 Bug fixes 🧰

- **Custom resource — redact API key from logs**: The custom-resource orchestrator logged the full CloudFormation event on every invocation. When `StoreAPIKeyInSecretsManager=false` the raw Coralogix API key was passed through `ResourceProperties.Parameters` and written to CloudWatch Logs. Sensitive parameters (`ApiKey`, `CoralogixAPIKey`) are now redacted before logging.
- **Custom resource — CloudWatch permission cleanup with no prefix**: `CloudWatchLogGroupPrefix.split(',')` returns `['']` (not `[]`) when the prefix is empty, so the per-log-group `lambda:InvokeFunction` permission added during create was never removed on delete/update, leaking stale permission statements. The guard now handles the `['']` case.
- **Custom resource — duplicate S3 notifications on retry**: On a CloudFormation Create retry, `create()` appended a second Lambda notification configuration to the bucket without removing the previous one, producing a duplicate/ambiguous trigger for the same shipper. Existing configurations for the shipper ARN are now removed before re-adding.

## v1.4.7 / 2026-04-08

### 💡 Enhancements 💡

- **Firehose metrics — AWS resource tag enrichment:** When `TelemetryMode=metrics`, the shipper can enrich CloudWatch metric stream datapoints with **resource tags** using the **Resource Groups Tagging API** and a **YACE-compatible** service map and associator (embedded registry derived from YACE `services.go`). New stack parameters: **`MetricsTagEnrichmentEnabled`**, **`MetricsContinueOnResourceFailure`**, **`MetricsFileCacheEnabled`**, **`MetricsFileCachePath`**, **`MetricsFileCacheExpiration`**. IAM statements for `tag:GetResources` and related read APIs are added when enrichment is enabled.
- **Firehose metrics — static labels:** **`CustomMetadata`** is applied to metrics the same way as logs: comma-separated `key=value` pairs; only the first `=` splits key and value (values may contain `=`).

## v1.4.6 / 2026-03-17

### 💡 Enhancements 💡

- **Kinesis batching performance fix**: Kinesis records are now collected and sent in a single batched API call instead of being processed sequentially. This significantly improves throughput for high-volume Kinesis streams (e.g., 700 records now result in ~1 API call instead of ~700).
- **SQS batching performance fix**: SQS text messages are now collected and sent in a single batched API call instead of being processed sequentially (same pattern as Kinesis).

### 🧰 Bug fixes 🧰

- Fixed `BATCHES_MAX_CONCURRENCY` environment variable being ignored. The config value is now properly used to control concurrent batch sending (was previously hardcoded to 5).
- **Kinesis/SQS per-record metadata preservation**: Dynamic `APP_NAME`/`SUB_NAME` templates (e.g. `{{kinesis.event.source_arn}}`, `{{sqs.event.id}}`) and `add_metadata` enrichment now resolve correctly for each log entry using its own record's metadata context. Previously, batching caused all entries in a Lambda invocation to inherit only the last record's metadata values.

## v1.4.5 / 2026-03-12

### 💡 Enhancements 💡

- Add `LogStreamFilter` parameter to filter CloudWatch log events by log stream name before shipping ([#170](https://github.com/coralogix/coralogix-aws-shipper/issues/170)). Accepts a regex pattern; only matching streams are sent to Coralogix.

## v1.4.4 / 2026-03-02

### 🧰 Bug fixes 🧰

- Fixed `AccessDeniedException` when enabling DLQ on an existing stack. `lambda:ListEventSourceMappings` is a List-type IAM action that requires `Resource: "*"` — it cannot be scoped to specific function or event-source-mapping ARNs. Separated it into its own policy statement with wildcard resource while keeping the remaining CRUD actions scoped to specific ARNs.

## v1.4.3 / 2026-02-26

### 🧰 Bug fixes 🧰

- Fixed DLQ deployment failure when the generated SQS queue name exceeded the 80-character AWS limit. Removed the hardcoded `QueueName` (which used `${AWS::StackName}` as a suffix) so CloudFormation auto-generates a unique name, consistent with the Terraform module behavior.

## v1.4.2 / 2026-02-24

### 🧰 Bug fixes 🧰

- Fixed issue when deploying CloudWatch integration where `PutSubscriptionFilter` would fail because the Lambda invoke permission was not created for log groups not covered by a prefix-based permission. Permissions are now added individually for uncovered log groups and propagation delay increased from 1s to 15s.

### 💡 Enhancements 💡

- Added `Outputs` section to SAR template exposing `LambdaArn` for programmatic consumption

## v1.4.1 / 2026-02-23

### 🧰 Bug fixes 🧰

- Replaced custom `print()` Starlark helper with Starlark's native `LibraryExtension::Print`. The `print()` built-in now writes directly to stderr, which is captured by Lambda and visible in CloudWatch Logs without requiring `LogLevel=DEBUG`.

## v1.4.0 / 2026-02-11

### 💡 Enhancements 💡

- Add Starlark scripting support for log transformation. Users can define a `transform(event)` function in a Starlark script to unnest, filter, enrich, or modify logs before shipping. Scripts can be loaded from S3, HTTP/HTTPS URLs, base64-encoded strings, or inline. Includes built-in `parse_json`, `to_json`, and `print` helpers. Fail-open behavior ensures original logs are preserved on transform errors and on script resolution/compilation failures (transient S3/HTTP issues, IAM, or invalid script).

## v1.3.15 / 2026-02-09

### 💡 Enhancements 💡

- Update Rust dependencies and lockfile to address security advisories.

## v1.3.14 / 2026-01-09

### 💡 Enhancements 💡

- Add support for CloudWatch log group tags. Tags are automatically fetched and included in log metadata as `cw.tags`. Includes configurable TTL-based caching to optimize API calls. Errors are not cached, allowing immediate retry on transient failures.

## v1.3.13 / 2025-11-06

### 💡 Enhancements 💡

- Add batching support for metrics processing
- Lower logging to kinesis processing.

## v1.3.12 / 2025-10-07

### 💡 Enhancements 💡

- Update CoralogixRegionMap to use new standardized endpoint format

## v1.3.11 / 2025-08-11

### 💡 Enhancements 💡

- Add support for S3 bucket KMS key using `S3BucketKMSKeyARN`

## v1.3.10 / 2025-08-04

### 🧰 Bug fixes 🧰

- Fixed issue when deploying S3 integration with bucket names containing periods (e.g., `my-bucket.example.com`). The custom resource now sanitizes bucket names by replacing periods with underscores in Lambda permission statement IDs to comply with AWS naming constraints.

## v1.3.9 / 2025-02-08

### 🧰 Bug fixes 🧰

- Fixed dynamic metadata fallback behavior to use defaults when template references missing metadata keys instead of falling back to unrelated metadata

## v1.3.8 / 2025-02-07

### 🧰 Bug fixes 🧰

- Remove MaxLength for the `S3BucketName` parameter, as it could accept a comma-separated list of buckets

## v1.3.7 / 2025-6-9

### 💡 Enhancements 💡

- Add support for AP3 region

## v1.3.6 / 2025-05-01

### 🧰 Bug fixes 🧰

- Update package version for openssl and tokio to fix security vulnerabilities

### 💡 Chore 💡

- Update package dependencies to most recent compatible versions
- Removed unused imports
- Fixed deprecation warnings in the codebase

## v1.3.6 / 2025-04-02

### 🧰 Bug fixes 🧰

- Remove all special characters from the statement ID for CloudWatch integration to avoid AWS validation error

## v1.3.5 / 2025-02-20

### 💡 Enhancements 💡

- Added support for metrics filter for Cloudwatch Metric Streams, with CloudWatch private link integration

## v1.3.4 / 2025-02-19

### 🧰 Bug fixes 🧰

- Fixed issue when deploying S3 integration with bucket name longer than 40 characters.

## v1.3.3 / 2025-02-13

### 🧰 Bug fixes 🧰

- Fixed issue when updating an existing CF stack with S3, CloudTrail, VpcFlow or S3Csv integration type.

## v1.3.2 / 2025-02-12

### 💡 Chore 💡

- Update dependencies to fix security vulnerabilities
  - `github.com/coralogix/coralogix-aws-shipper/security/dependabot/7`

## v1.3.1 / 2025-02-04

### 🧰 Bug fixes 🧰

- Added support for dynamic allocation of Application and Subsystem names based on json key from log.

## v1.3.0 / 2025-01-20

### 💡 Enhancements 💡

- New intergration workflow added for ingesting Cloudwatch Stream Metrics via Firehose over PrivateLink
- Add Cloudwatch Metrics Stream creation to custom resource function

## v1.2.0 / 2025-01-7

### 🧰 Bug fixes 🧰

- Add permissions to custom lambda for `event-source-mapping`

### 💡 Enhancements 💡

- Add support to deploy 1 integration with multiple S3 buckets by passing comma seperated list to `S3BucketName` parameter

## v1.1.2 / 2025-12-31

### 🧰 Bug fixes 🧰

- cds-1756 - Restricted Lambda `EventSourceMapping` permissions used by custom resource function, so it won't have a wildcard/full resource access

## v1.1.1 / 2025-12-27

### 🧰 Bug fixes 🧰

- cds-1747 - Removed `iam:*` permissions from Shipper, as they were leftover from older versions as the Custom Resource use to be responsible for editing the policy directly

## v1.1.0 / 2025-12-11

### 💡 Enhancements (Breaking) 💡

- cds-1705 - updated support for dynamic value allocation of Application and Subsystem names based on internal metadata
- cds-1706 - updated how metadata is recorded and propagated throughout the function, including adding more metadata fields and updating the names of others.
  - stream_name --> cw.log.stream
  - bucket_name --> s3.bucket
  - key_name --> s3.object.key
  - topic_name --> kafka.topic
  - log_group_name --> cw.log.group

- [cds-1707] - Added new syntax for evaluating dynamic allocation fields. `{{ metadata | r'regex' }}`

## v1.0.16 / 2024-11-20

### 🧰 Bug fixes 🧰

- cds-1690 - Fixed a bug that when you update cloudwatch log group for an existing integraiotn from the CF the stack will fail.
- cds-1670 - Fixed a bug where Kinesis Integration was not correctly checking for Cloudwatch Formatted Logs in payload.

## v1.0.15 / 2024-11-09

### 💡 Enhancements 💡

- Add new parameter `LambdaAssumeRoleARN` which accept role arn, that the lambda will use for Execution role.
- Update internal code to support the new parameter `LambdaAssumeRoleARN`
- Add new parameter ReservedConcurrentExecutions to the lambda function.
- Removed circular dependency between DeadLetterQueue and CustomResourceFunction

## v1.0.14 / 2024-01-24

### 💡 Enhancements 💡

- Internal code refactoring to isolate logs workflow from additional telemetry workflows to come.

## v1.0.14 / 2024-01-10

### 🧰 Bug fixes 🧰

- Allow matches with arn of aws secretmanager in govcloud, previously only matched with public cloud secretmanager arn

## v1.0.13 / 2024-11-08

### 🧰 Bug fixes 🧰

- Allow the lambda to use the runtime `provided.al2`, by changing the binary build of cargo to a version that will support it in the Makefile. Add a parameter `FunctionRunTime` to allow users to choose the function runtime

## v1.0.12 / 2024-08-02

### 💡 Enhancements 💡

- Added support for CloudWatch over Kinesis Stream

## v1.0.11 / 2024-07-30

### 🧰 Bug fixes 🧰

- fix bug when trying to deploy CloudWatch integration. deploy with log group, with a name longer than 70 letters hit a limit with aws permission length, update the function so in case that the name is longer than 70 letters it will take the first 65 letters and the last 5.

## v1.0.10 / 2024-07-23

### 💡 Enhancements 💡

- Improved tamplate.yaml

## v1.0.9 / 2024-07-22

### 💡 Enhancements 💡

- Improved gzip process to support truncanted gzip files.

### 🚀 New components 🚀

- Added topic_name as option for Add_Metadata
- Allow user to pass S3 Object URL as topic name or CloudWatchLogGroup, the code will ge the parameter value from this file.

## v1.0.8 / 2024-05-13

### 💡 Enhancements 💡

- Disabled ANSI characters in tracing crate logs
- Minor documentation updates
  
### 🧰 Bug fixes 🧰

- Fix a bug with MSK integration - misssing command line in **LambdaTriggerMskTopic** custom lambda

## v1.0.7 / 2024-05-13

### 💡 Enhancements 💡

- Added support for blocking pattern in CloudWatch integration
- Update dependencies

### 🧰 Bug fixes 🧰

- Fix duplication bug in CloudWatch Integration.

## v1.0.6 / 2024-04-25

### 🧰 Bug fixes 🧰

- Fixed Issue with S3 files naming containing "+"

## v1.0.5 / 2024-04-25

### 🧰 Bug fixes 🧰

- Fix runtime bug affecting Amazon Linux 2 by updating build runtime to Amazon Linux 2023

## v1.0.4 / 2024-04-24

### 🧰 Bug fixes 🧰

- Fix bug when deploying cloudwatch integration using log groups with "/" get an error

### 💡 Enhancements 💡

- Added support for DLQ

## v1.0.3 / 2024-04-09

### 💡 Enhancements 💡

- Support multiple topics for msk integration

### 🚀 New components 🚀

- Custom Metadata can be added to the log messages.
- Added Support for Custom CSV Header

### 🧰 Bug fixes 🧰

- Update CloudWatch custom lambda, so you will be able to see log group as trigger in the UI
- Update cloudwatch integration to delete log group subscription after the lambda deletion

## v1.0.2 / 2024-03-21

### 🧰 Bug fixes 🧰

- Ecr integration lambda trigger bug fix

## v1.0.1 / 2024-03-06

- Update dependencies to fix security vulnerabilities
  - `github.com/coralogix/coralogix-aws-shipper/security/dependabot/2`

## v1.0.1 / 2024-03-01

### 🚀 New components 🚀

- Added LogGroup Name to CloudWatch Metadata
- Added X86 support

## v1.0.0 🎉 / 2024-02-04

- GA release of Coralogix AWS Shipper

## v0.0.14 Beta / 2024-02-03

### 🚀 New components 🚀

- Added support for ECR Image Scan

## v0.0.13 Beta / 2024-02-01

### 🧰 Bug fixes 🧰

- Fix bug causing non-kafka events to show up as kafka event

## v0.0.12 Beta / 2024-01-31

### 🧰 Bug fixes 🧰

- Update aws_lambda_events

## v0.0.11 Beta / 2024-01-25

### 🚀 New components 🚀

- Added support for AWS MSK and Kafka Integration type
- Updated Cloudformation template with resources for MSK and Kafka

## v0.0.10 Beta / 2024-01-17

### 🧰 Bug fixes 🧰

- Fix typo in Coralogix region selection US --> US1

## v0.0.9 Beta / 2024-01-16

### 🚀 New components 🚀

- Added support for Cloudfront Access logs

### 💡 Enhancements 💡

- Support for adding metadata to logs (bucket_name, key_name, stream_name)

## v0.0.8 Beta / 2024-01-16

### 🧰 Bug fixes 🧰

- Fix issue with decompression of some gzip files

## v0.0.7 Beta / 2024-01-08

### 🚀 New components 🚀

- Added support for kinesis Text and Cloudwatch Logs

## v0.0.6 Beta / 2024-01-04

### 🧰 Bug fixes 🧰

- Allow to choose Sqs as integrationType
  
## v0.0.5 Beta / 2024-01-03

### 🧰 Bug fixes 🧰

- Bug Fix in SNS email notification

## v0.0.4 Beta / 2024-01-03

### 🚀 New components 🚀

- Added support for sqs for s3 and sqs messages

### 🧰 Bug fixes 🧰

- Fix Sns and Sqs space in key bug

## v0.0.3 Beta / 2023-12-26

### 🛑 Breaking changes 🛑

- Update the CoralogixRegion param list to be the same as the list in the [website](https://coralogix.com/docs/coralogix-domain/)

### 💡 Enhancements 💡

- Moved internal logic to lib.rs and Added Integration tests
- Added s3_key variable for app and subsystem name

### 🧰 Bug fixes 🧰

- Fixed readme badge link for version
- Reduce Secret Manage IAM permissions
- Added default App or Subsystem name.

## v0.0.2 Beta / 2023-12-15

### 🧰 Bug fixes 🧰

- Lambda fail on empty empty gzip file for ELB logs.
- Change LogLevel to WARN

### 💡 Enhancements 💡

- Added key_path to ungzip error log for reference.
- added Variables BATCHES_MAX_SIZE and BATCHES_MAX_CONCURRENCY

## v0.0.1 Beta / 2023-12-12

- First release of Coralogix AWS Shipper
- Updated template version
