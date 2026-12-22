use async_trait::async_trait;
use aws_config::{BehaviorVersion, SdkConfig};
use aws_sdk_cloudwatchlogs::config::Credentials as LogsCredentials;
use aws_sdk_cloudwatchlogs::config::Region as LogsRegion;
use aws_sdk_cloudwatchlogs::Client as LogsClient;
use aws_sdk_ecr::Client as EcrClient;
use aws_sdk_s3::Client as S3Client;
use aws_sdk_sqs::Client as SqsClient;
// use coralogix_aws_shipper::combined_event::Combined;
use coralogix_aws_shipper::clients::AwsClients;
use coralogix_aws_shipper::events::Combined;
use coralogix_aws_shipper::logs::config::Config;
use coralogix_aws_shipper::logs::exporter::{LogExportError, LogExporter};
use coralogix_aws_shipper::logs::model::ProcessedLog;
use lambda_runtime::{Context, LambdaEvent};
use serde_json::Value;

use std::string::String;
use std::sync::Arc;
use std::sync::Mutex;

pub fn s3event_string(bucket: &str, key: &str) -> String {
    format!(
        r#"{{
        "Records": [
            {{
            "eventVersion": "2.0",
            "eventSource": "aws:s3",
            "awsRegion": "eu-west-1",
            "eventTime": "1970-01-01T00:00:00.000Z",
            "eventName": "ObjectCreated:Put",
            "userIdentity": {{
                "principalId": "EXAMPLE"
            }},
            "requestParameters": {{
                "sourceIPAddress": "127.0.0.1"
            }},
            "responseElements": {{
                "x-amz-request-id": "EXAMPLE123456789",
                "x-amz-id-2": "EXAMPLE123/5678abcdefghijklambdaisawesome/mnopqrstuvwxyzABCDEFGH"
            }},
            "s3": {{
                "s3SchemaVersion": "1.0",
                "configurationId": "testConfigRule",
                "bucket": {{
                "name": "{}",
                "ownerIdentity": {{
                    "principalId": "EXAMPLE"
                }},
                "arn": "arn:aws:s3:::{}"
                }},
                "object": {{
                "key": "{}",
                "size": 311000048,
                "eTag": "0123456789abcdef0123456789abcdef",
                "sequencer": "0A1B2C3D4E5F678901"
                }}
            }}
            }}
        ]
    }}"#,
        bucket, bucket, key
    )
}
fn get_mock_ecrclient(src: Option<&str>) -> Result<EcrClient, String> {
    let data = match src {
        Some(source) => {
            let data = std::fs::read(source).map_err(|e| e.to_string())?;
            aws_smithy_types::body::SdkBody::from(data)
        }
        None => aws_smithy_types::body::SdkBody::empty(),
    };
    let replay_event = aws_smithy_http_client::test_util::ReplayEvent::new(
        http::Request::builder()
            .body(aws_smithy_types::body::SdkBody::from(""))
            .unwrap(),
        http::Response::builder().status(200).body(data).unwrap(),
    );

    let conf = aws_sdk_ecr::Config::builder()
        .behavior_version(BehaviorVersion::latest())
        .credentials_provider(aws_sdk_ecr::config::Credentials::new(
            "SOMETESTKEYID",
            "somesecretkey",
            Some("somesessiontoken".to_string()),
            None,
            "",
        ))
        .region(aws_sdk_ecr::config::Region::new("eu-central-1"))
        .http_client(aws_smithy_http_client::test_util::StaticReplayClient::new(
            vec![replay_event],
        ))
        .build();

    Ok(aws_sdk_ecr::Client::from_conf(conf))
}
// get_mock_s3client returns a mock s3 client that returns the data from the given file
fn get_mock_s3client(src: Option<&str>) -> Result<S3Client, String> {
    let data = match src {
        Some(source) => {
            let data = std::fs::read(source).map_err(|e| e.to_string())?;
            aws_smithy_types::body::SdkBody::from(data)
        }
        None => aws_smithy_types::body::SdkBody::empty(),
    };

    let replay_event = aws_smithy_http_client::test_util::ReplayEvent::new(
        http::Request::builder()
            .body(aws_smithy_types::body::SdkBody::from(""))
            .unwrap(),
        http::Response::builder().status(200).body(data).unwrap(),
    );

    let conf = aws_sdk_s3::Config::builder()
        .behavior_version(BehaviorVersion::latest())
        .credentials_provider(aws_sdk_s3::config::Credentials::new(
            "SOMETESTKEYID",
            "somesecretkey",
            Some("somesessiontoken".to_string()),
            None,
            "",
        ))
        .region(aws_sdk_s3::config::Region::new("eu-central-1"))
        .http_client(aws_smithy_http_client::test_util::StaticReplayClient::new(
            vec![replay_event],
        ))
        .build();

    Ok(aws_sdk_s3::Client::from_conf(conf))
}

fn get_mock_sqsclient(src: Option<&str>) -> Result<SqsClient, String> {
    let data = match src {
        Some(source) => {
            let data = std::fs::read(source).map_err(|e| e.to_string())?;
            aws_smithy_types::body::SdkBody::from(data)
        }
        None => aws_smithy_types::body::SdkBody::empty(),
    };

    let replay_event = aws_smithy_http_client::test_util::ReplayEvent::new(
        http::Request::builder()
            .body(aws_smithy_types::body::SdkBody::from(""))
            .unwrap(),
        http::Response::builder().status(200).body(data).unwrap(),
    );

    let replay_client =
        aws_smithy_http_client::test_util::StaticReplayClient::new(vec![replay_event]);

    let conf = aws_sdk_sqs::Config::builder()
        .behavior_version(BehaviorVersion::latest())
        .credentials_provider(aws_sdk_s3::config::Credentials::new(
            "SOMETESTKEYID",
            "somesecretkey",
            Some("somesessiontoken".to_string()),
            None,
            "",
        ))
        .region(aws_sdk_s3::config::Region::new("eu-central-1"))
        .http_client(replay_client)
        .build();

    Ok(aws_sdk_sqs::Client::from_conf(conf))
}

fn get_mock_logsclient(_src: Option<&str>) -> Result<LogsClient, String> {
    // No HTTP calls are expected in current tests; provide a replay client to satisfy the SDK.
    let replay_client = aws_smithy_http_client::test_util::StaticReplayClient::new(vec![]);

    let conf = aws_sdk_cloudwatchlogs::Config::builder()
        .behavior_version(BehaviorVersion::latest())
        .credentials_provider(LogsCredentials::new(
            "SOMETESTKEYID",
            "somesecretkey",
            Some("somesessiontoken".to_string()),
            None,
            "",
        ))
        .region(LogsRegion::new("eu-central-1"))
        .http_client(replay_client)
        .build();

    Ok(aws_sdk_cloudwatchlogs::Client::from_conf(conf))
}

fn build_test_clients(s3: S3Client, sqs: SqsClient, ecr: EcrClient) -> AwsClients {
    let logs = get_mock_logsclient(None).expect("failed to create logs client");
    AwsClients { s3, sqs, ecr, logs }
}

fn test_sdk_config() -> SdkConfig {
    SdkConfig::builder().build()
}

#[derive(Default, Debug, Clone)]
pub struct CapturedRequest {
    pub entries: Vec<ProcessedLog>,
}

#[derive(Default, Debug, Clone)]
pub struct FakeLogExporter {
    requests: Arc<Mutex<Vec<CapturedRequest>>>,
}

impl FakeLogExporter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn take_singles(&self) -> Vec<CapturedRequest> {
        std::mem::take(&mut self.requests.lock().unwrap())
    }
}

#[async_trait]
impl LogExporter for FakeLogExporter {
    async fn export(&self, logs: Vec<ProcessedLog>) -> Result<(), LogExportError> {
        self.requests
            .lock()
            .unwrap()
            .push(CapturedRequest { entries: logs });
        Ok(())
    }
}

// FailingLogExporter used to trigger intential failures for testing
#[derive(Default, Debug, Clone)]
pub struct FailingLogExporter;

#[async_trait]
impl LogExporter for FailingLogExporter {
    async fn export(&self, _: Vec<ProcessedLog>) -> Result<(), LogExportError> {
        Err(LogExportError::OversizedRecord)
    }
}

async fn run_test_s3_event() {
    let s3_client =
        get_mock_s3client(Some("./tests/fixtures/s3.log")).expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let (bucket, key) = ("coralogix-serverless-repo", "coralogix-aws-shipper/s3.log");
    let evt: Combined = serde_json::from_str(s3event_string(bucket, key).as_str())
        .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 4);
    let log_lines = ["172.17.0.1 - - [26/Oct/2023:11:01:10 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:29:33 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:34:52 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:57:06 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\""];
    for (i, log_line) in log_lines.iter().enumerate() {
        assert!(singles[0].entries[i].body == *log_line);
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

async fn run_test_s3_event_with_periods_in_bucket_name() {
    let s3_client =
        get_mock_s3client(Some("./tests/fixtures/s3.log")).expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    // Test bucket name with periods to ensure our custom resource fix works
    let (bucket, key) = ("my-bucket.example.com", "logs/app.log");
    let evt: Combined = serde_json::from_str(s3event_string(bucket, key).as_str())
        .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 4);
    let log_lines = ["172.17.0.1 - - [26/Oct/2023:11:01:10 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:29:33 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:34:52 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:57:06 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\""];
    for (i, log_line) in log_lines.iter().enumerate() {
        assert!(singles[0].entries[i].body == *log_line);
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "my-bucket.example.com",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_s3_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("S3")),
            ("AWS_REGION", Some("eu-central-1")),
        ],
        run_test_s3_event(),
    )
    .await;
}

#[tokio::test]
async fn test_s3_event_with_periods_in_bucket_name() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("S3")),
            ("AWS_REGION", Some("eu-central-1")),
        ],
        run_test_s3_event_with_periods_in_bucket_name(),
    )
    .await;
}

async fn run_test_folder_s3_event() {
    let s3_client =
        get_mock_s3client(Some("./tests/fixtures/s3.log")).expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let (bucket, key) = (
        "coralogix-serverless-repo",
        "coralogix-aws-shipper/elb1/s3.log",
    );
    let evt: Combined = serde_json::from_str(s3event_string(bucket, key).as_str())
        .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);
    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 4);
    let log_lines = ["172.17.0.1 - - [26/Oct/2023:11:01:10 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:29:33 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:34:52 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:57:06 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\""];
    for (i, log_line) in log_lines.iter().enumerate() {
        assert!(singles[0].entries[i].body == *log_line);
    }

    assert!(
        singles[0].entries[0].application_name == "elb1",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_folder_s3_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            (
                "APP_NAME",
                Some(r#"{{ s3.object.key | r'[a-z-]+/(\w+)/.*$' }}"#),
            ),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("S3")),
            ("AWS_REGION", Some("eu-central-1")),
            ("STARLARK_SCRIPT", None),
        ],
        run_test_folder_s3_event(),
    )
    .await;
}

async fn run_cloudtraillogs_s3_event() {
    let s3_client = get_mock_s3client(Some("./tests/fixtures/cloudtrail.log.gz"))
        .expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let evt: Combined = serde_json::from_str(
        s3event_string(
            "coralogix-serverless-repo",
            "coralogix-aws-shipper/cloudtrail.log.gz",
        )
        .as_str(),
    )
    .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 20);
    let log_lines = ["{\"additionalEventData\":{\"AuthenticationMethod\":\"AuthHeader\",\"CipherSuite\":\"ECDHE-RSA-AES128-GCM-SHA256\",\"SignatureVersion\":\"SigV4\",\"bytesTransferredIn\":0,\"bytesTransferredOut\":480,\"x-amz-id-2\":\"1z7a7FcycBJ1A+larL8G04ZyJ3noJ823M3XEMt02L1jPF+QCGCBtudtO82vouBkJ+10K2jbfhA4=\"},\"awsRegion\":\"eu-central-1\",\"eventCategory\":\"Management\",\"eventID\":\"8d50073e-6d4f-4380-918e-cc17dd847be5\",\"eventName\":\"GetBucketAcl\",\"eventSource\":\"s3.amazonaws.com\",\"eventTime\":\"2023-10-17T04:53:21Z\",\"eventType\":\"AwsApiCall\",\"eventVersion\":\"1.09\",\"managementEvent\":true,\"readOnly\":true,\"recipientAccountId\":\"597078901540\",\"requestID\":\"JTT53K6AS8TR39ER\",\"requestParameters\":{\"Host\":\"aws-cloudtrail-logs-597078901540-082ac93e.s3.eu-central-1.amazonaws.com\",\"acl\":\"\",\"bucketName\":\"aws-cloudtrail-logs-597078901540-082ac93e\"},\"resources\":[{\"ARN\":\"arn:aws:s3:::aws-cloudtrail-logs-597078901540-082ac93e\",\"accountId\":\"597078901540\",\"type\":\"AWS::S3::Bucket\"}],\"responseElements\":null,\"sharedEventID\":\"d0264078-8cb0-45eb-8b53-32a8469888af\",\"sourceIPAddress\":\"cloudtrail.amazonaws.com\",\"userAgent\":\"cloudtrail.amazonaws.com\",\"userIdentity\":{\"invokedBy\":\"cloudtrail.amazonaws.com\",\"type\":\"AWSService\"}}",
        "{\"awsRegion\":\"eu-central-1\",\"eventCategory\":\"Management\",\"eventID\":\"5fb5255f-7ad4-4bc6-a0a3-0ab6d1113b8c\",\"eventName\":\"GenerateDataKey\",\"eventSource\":\"kms.amazonaws.com\",\"eventTime\":\"2023-10-17T04:53:24Z\",\"eventType\":\"AwsApiCall\",\"eventVersion\":\"1.08\",\"managementEvent\":true,\"readOnly\":true,\"recipientAccountId\":\"597078901540\",\"requestID\":\"4e67281e-2ae9-4515-b75f-e56cc6873220\",\"requestParameters\":{\"encryptionContext\":{\"aws:cloudtrail:arn\":\"arn:aws:cloudtrail:eu-central-1:597078901540:trail/Mytrail\",\"aws:s3:arn\":\"arn:aws:s3:::aws-cloudtrail-logs-597078901540-082ac93e/AWSLogs/597078901540/CloudTrail/eu-west-1/2023/10/17/597078901540_CloudTrail_eu-west-1_20231017T0450Z_KREKSWgLUgTraBu8.json.gz\"},\"keyId\":\"arn:aws:kms:eu-central-1:597078901540:key/a339d1af-e88e-4801-8d64-5c7861a4405f\",\"keySpec\":\"AES_256\"},\"resources\":[{\"ARN\":\"arn:aws:kms:eu-central-1:597078901540:key/a339d1af-e88e-4801-8d64-5c7861a4405f\",\"accountId\":\"597078901540\",\"type\":\"AWS::KMS::Key\"}],\"responseElements\":null,\"sharedEventID\":\"a2999d91-c0d3-4037-9171-93e6a1a08e53\",\"sourceIPAddress\":\"cloudtrail.amazonaws.com\",\"userAgent\":\"cloudtrail.amazonaws.com\",\"userIdentity\":{\"invokedBy\":\"cloudtrail.amazonaws.com\",\"type\":\"AWSService\"}}",
        "{\"additionalEventData\":{\"AuthenticationMethod\":\"AuthHeader\",\"CipherSuite\":\"ECDHE-RSA-AES128-GCM-SHA256\",\"SignatureVersion\":\"SigV4\",\"bytesTransferredIn\":0,\"bytesTransferredOut\":480,\"x-amz-id-2\":\"q2Jj4jfv73eSK1oWlBOTMMPsCU0YhMcYUcXrCi8W8s4NZfzPEgW9xrSmpir1iMIrV+zs0kR2MwE=\"},\"awsRegion\":\"eu-central-1\",\"eventCategory\":\"Management\",\"eventID\":\"d7ced48b-0d40-43ba-a78c-25b4389654c0\",\"eventName\":\"GetBucketAcl\",\"eventSource\":\"s3.amazonaws.com\",\"eventTime\":\"2023-10-17T04:53:26Z\",\"eventType\":\"AwsApiCall\",\"eventVersion\":\"1.09\",\"managementEvent\":true,\"readOnly\":true,\"recipientAccountId\":\"597078901540\",\"requestID\":\"19XECQVKGPN8JJ6D\",\"requestParameters\":{\"Host\":\"aws-cloudtrail-logs-597078901540-082ac93e.s3.eu-central-1.amazonaws.com\",\"acl\":\"\",\"bucketName\":\"aws-cloudtrail-logs-597078901540-082ac93e\"},\"resources\":[{\"ARN\":\"arn:aws:s3:::aws-cloudtrail-logs-597078901540-082ac93e\",\"accountId\":\"597078901540\",\"type\":\"AWS::S3::Bucket\"}],\"responseElements\":null,\"sharedEventID\":\"f513090d-b111-40e5-940a-81b0f98fe916\",\"sourceIPAddress\":\"cloudtrail.amazonaws.com\",\"userAgent\":\"cloudtrail.amazonaws.com\",\"userIdentity\":{\"invokedBy\":\"cloudtrail.amazonaws.com\",\"type\":\"AWSService\"}}"];

    for (i, log_line) in log_lines.iter().enumerate() {
        let expected: Value = serde_json::from_str(log_line).unwrap();
        assert_eq!(singles[0].entries[i].body, expected);
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_cloudtraillogs_s3_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("CloudTrail")),
        ],
        run_cloudtraillogs_s3_event(),
    )
    .await;
}

async fn run_cloudtraillogs_s3_event_starlark() {
    coralogix_aws_shipper::logs::transform::reset_cache().await;

    let s3_client = get_mock_s3client(Some("./tests/fixtures/cloudtrail.log.gz"))
        .expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let evt: Combined = serde_json::from_str(
        s3event_string(
            "coralogix-serverless-repo",
            "coralogix-aws-shipper/cloudtrail.log.gz",
        )
        .as_str(),
    )
    .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 20);

    let first: Value = serde_json::from_str(&singles[0].entries[0].body.to_string()).unwrap();
    assert_eq!(
        first.get("starlark_enriched").and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(
        first.get("eventSource").and_then(|v| v.as_str()),
        Some("s3.amazonaws.com")
    );

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_cloudtraillogs_s3_event_starlark() {
    use base64::Engine;

    let starlark_script = std::fs::read_to_string("tests/fixtures/starlark/cloudtrail_enrich.star")
        .expect("failed to read starlark script");
    let starlark_script_base64 = base64::engine::general_purpose::STANDARD.encode(&starlark_script);

    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("CloudTrail")),
            ("STARLARK_SCRIPT", Some(starlark_script_base64.as_str())),
        ],
        run_cloudtraillogs_s3_event_starlark(),
    )
    .await;
}

async fn run_csv_s3_event() {
    let s3_client =
        get_mock_s3client(Some("./tests/fixtures/s3csv.log")).expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let (bucket, key) = (
        "coralogix-serverless-repo",
        "coralogix-aws-shipper/s3csv.log",
    );
    let evt: Combined = serde_json::from_str(s3event_string(bucket, key).as_str())
        .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 3);
    let log_lines = ["{\"id\":1,\"message\":\"This is an info message\",\"severity\":\"INFO\",\"timestamp\":\"2019-01-01 00:00:00\",\"region\":\"us-east-1\"}",
        "{\"id\":2,\"message\":\"This is another info message\",\"severity\":\"INFO\",\"timestamp\":\"2019-01-01 00:00:01\",\"region\":\"us-east-1\"}",
        r#"{"id":3,"message":"{\"model\":\"claude\",\"tags\":\"a,b\"}","severity":"WARN, throttled","timestamp":"2019-01-01 00:00:02","region":"eu-west-1"}"#];

    for (i, log_line) in log_lines.iter().enumerate() {
        let expected: Value = serde_json::from_str(log_line).unwrap();
        assert_eq!(singles[0].entries[i].body, expected);
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_csv_s3_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("S3Csv")),
            ("STARLARK_SCRIPT", None),
        ],
        run_csv_s3_event(),
    )
    .await;
}

async fn run_vpcflowlgos_s3_event() {
    let s3_client = get_mock_s3client(Some("./tests/fixtures/vpcflow.log.gz"))
        .expect("failed to create s3 client");
    let config = Config::load_from_env().unwrap();

    let evt: Combined = serde_json::from_str(
        s3event_string(
            "coralogix-serverless-repo",
            "coralogix-aws-shipper/vpcflow.log.gz",
        )
        .as_str(),
    )
    .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 2);
    let log_lines = ["{\"account-id\":\"123456789012\",\"action\":\"ACCEPT\",\"bytes\":4096,\"dstaddr\":\"172.31.9.12\",\"dstport\":3389,\"end\":1418530070,\"interface-id\":\"eni-abc123de\",\"log-status\":\"OK\",\"packets\":20,\"protocol\":6,\"srcaddr\":\"172.31.9.69\",\"srcport\":49761,\"start\":1418530010,\"version\":2}",
        "{\"account-id\":\"123456789012\",\"action\":\"ACCEPT\",\"bytes\":5060,\"dstaddr\":\"172.31.9.21\",\"dstport\":3389,\"end\":1418530070,\"interface-id\":\"eni-abc123de\",\"log-status\":\"OK\",\"packets\":20,\"protocol\":6,\"srcaddr\":\"172.31.9.69\",\"srcport\":49761,\"start\":1418530010,\"version\":2}"];

    for (i, log_line) in log_lines.iter().enumerate() {
        let expected: Value = serde_json::from_str(log_line).unwrap();
        let logentry = singles[0].entries[i].body.to_string();
        let logentry_value: Value = serde_json::from_str(logentry.as_str()).unwrap();
        assert_eq!(logentry_value, expected);
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_vpcflowlgos_s3_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("VpcFlow")),
        ],
        run_vpcflowlgos_s3_event(),
    )
    .await;
}

async fn run_vpcflowlgos_s3_event_starlark() {
    coralogix_aws_shipper::logs::transform::reset_cache().await;

    let s3_client = get_mock_s3client(Some("./tests/fixtures/vpcflow.log.gz"))
        .expect("failed to create s3 client");
    let config = Config::load_from_env().unwrap();

    let evt: Combined = serde_json::from_str(
        s3event_string(
            "coralogix-serverless-repo",
            "coralogix-aws-shipper/vpcflow.log.gz",
        )
        .as_str(),
    )
    .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 2);

    let first: Value = serde_json::from_str(&singles[0].entries[0].body.to_string()).unwrap();
    assert_eq!(
        first.get("starlark_enriched").and_then(|v| v.as_bool()),
        Some(true)
    );
    assert_eq!(first.get("action").and_then(|v| v.as_str()), Some("ACCEPT"));

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_vpcflowlgos_s3_event_starlark() {
    use base64::Engine;

    let starlark_script = std::fs::read_to_string("tests/fixtures/starlark/vpcflow_enrich.star")
        .expect("failed to read starlark script");
    let starlark_script_base64 = base64::engine::general_purpose::STANDARD.encode(&starlark_script);

    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("VpcFlow")),
            ("STARLARK_SCRIPT", Some(starlark_script_base64.as_str())),
        ],
        run_vpcflowlgos_s3_event_starlark(),
    )
    .await;
}

async fn run_sns_event() {
    let config = Config::load_from_env().unwrap();
    let evt: Combined = serde_json::from_str(
        r#"{
            "Records": [
            {
                "EventVersion": "1.0",
                "EventSubscriptionArn": "arn:aws:sns:REGION:ACCOUNT-ID:TOPIC-NAME:SUBSCRIPTION-ID",
                "EventSource": "aws:sns",
                "Sns": {
                "Type": "Notification",
                "MessageId": "95df01b4-ee98-5cb9-9903-4c221d41eb5e",
                "TopicArn": "arn:aws:sns:REGION:ACCOUNT-ID:TOPIC-NAME",
                "Subject": "Amazon S3 Notification",
                "Message": "[INFO] some test log line",
                "Timestamp": "1970-01-01T00:00:00.000Z",
                "SignatureVersion": "1",
                "Signature": "EXAMPLE",
                "SigningCertUrl": "EXAMPLE",
                "UnsubscribeUrl": "EXAMPLE",
                "MessageAttributes": {}
                }
            }
            ]
        }"#,
    )
    .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 1);
    let log_lines = ["[INFO] some test log line"];

    for (i, log_line) in log_lines.iter().enumerate() {
        assert!(
            singles[0].entries[i].body == *log_line,
            "log line: {}",
            singles[0].entries[i].body
        );
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "lambda",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_sns_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("Sns")),
        ],
        run_sns_event(),
    )
    .await;
}

async fn run_sns_event_starlark() {
    coralogix_aws_shipper::logs::transform::reset_cache().await;
    run_sns_event().await;
}

#[tokio::test]
async fn test_sns_event_starlark() {
    use base64::Engine;

    let starlark_script = std::fs::read_to_string("tests/fixtures/starlark/passthrough.star")
        .expect("failed to read starlark script");
    let starlark_script_base64 = base64::engine::general_purpose::STANDARD.encode(&starlark_script);

    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("Sns")),
            ("STARLARK_SCRIPT", Some(starlark_script_base64.as_str())),
        ],
        run_sns_event_starlark(),
    )
    .await;
}

async fn run_test_s3_event_large() {
    let s3_client =
        get_mock_s3client(Some("./tests/fixtures/large.log")).expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let (bucket, key) = (
        "coralogix-serverless-repo",
        "coralogix-aws-shipper/large.log",
    );
    let evt: Combined = serde_json::from_str(s3event_string(bucket, key).as_str())
        .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();

    println!("singles --> {}", singles.len());

    assert!(singles.len() == 10);
    assert!(singles[0].entries.len() == 5321);
    assert!(singles[9].entries.len() == 2104);

    let log_lines = [
        "https 2023-09-05T05:35:00.264447Z app/dummy-alb/0123456789abcdef 203.0.113.10:1438 10.0.1.193:32081 0.001 0.004 0.000 200 200 1839 229 \"POST https://api.example.com:443/v1/track HTTP/1.1\" \"Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/116.0.0.0 Safari/537.36\" ECDHE-RSA-AES128-GCM-SHA256 TLSv1.2 arn:aws:elasticloadbalancing:us-east-1:123456789012:targetgroup/dummy-target/0123456789abcdef \"Root=1-64f6be04-000000000000000000000001\" \"api.example.com\" \"arn:aws:acm:us-east-1:123456789012:certificate/00000000-0000-0000-0000-000000000001\" 0 2023-09-05T05:35:00.258000Z \"waf,forward\" \"-\" \"-\" \"10.0.1.193:32081\" \"200\" \"-\" \"-\"",
        "https 2023-09-05T05:35:00.272291Z app/dummy-alb/0123456789abcdef 198.51.100.20:60451 10.0.2.210:32081 0.001 0.008 0.000 200 200 19931 229 \"POST https://api.example.com:443/v1/track HTTP/1.1\" \"lua-resty-http/0.17.1 (Lua) ngx_lua/10021\" ECDHE-RSA-AES128-GCM-SHA256 TLSv1.2 arn:aws:elasticloadbalancing:us-east-1:123456789012:targetgroup/dummy-target/0123456789abcdef \"Root=1-64f6be04-000000000000000000000002\" \"api.example.com\" \"arn:aws:acm:us-east-1:123456789012:certificate/00000000-0000-0000-0000-000000000001\" 0 2023-09-05T05:35:00.263000Z \"waf,forward\" \"-\" \"-\" \"10.0.2.210:32081\" \"200\" \"-\" \"-\"",
        "https 2023-09-05T05:37:23.688000Z app/dummy-alb/0123456789abcdef 198.51.100.185:5834 10.0.86.211:32081 0.005 0.045 0.000 302 302 28604 153 \"GET https://checkout.example.com:443/health HTTP/1.1\" \"Amazon Simple Notification Service Agent\" ECDHE-RSA-AES128-GCM-SHA256 TLSv1.2 arn:aws:elasticloadbalancing:us-east-1:123456789012:targetgroup/dummy-target/0123456789abcdef \"Root=1-64f6be04-0ef61b1763641328\" \"checkout.example.com\" \"arn:aws:acm:us-east-1:123456789012:certificate/00000000-0000-0000-0000-000000000001\" 0 2023-09-05T05:37:23.137000Z \"waf,forward\" \"-\" \"-\" \"10.0.86.211:32081\" \"302\" \"-\" \"-\"", // last log line
    ];

    // iterate first 2 log lines
    for (i, log_line) in log_lines[0..1].iter().enumerate() {
        assert!(singles[0].entries[i].body == *log_line);
    }

    // iterate last log line
    for (i, log_line) in log_lines[2..].iter().enumerate() {
        assert!(singles[9].entries[i].body == *log_line);
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_s3_event_large() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("S3")),
            ("AWS_REGION", Some("eu-central-1")),
        ],
        run_test_s3_event_large(),
    )
    .await;
}

async fn run_test_s3_event_large_with_sampling() {
    let s3_client =
        get_mock_s3client(Some("./tests/fixtures/large.log")).expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let (bucket, key) = (
        "coralogix-serverless-repo",
        "coralogix-aws-shipper/large.log",
    );
    let evt: Combined = serde_json::from_str(s3event_string(bucket, key).as_str())
        .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();

    assert!(singles.len() == 1);
    assert!(singles[0].entries.len() == 500);

    let log_lines = ["https 2023-09-05T05:35:00.264447Z app/dummy-alb/0123456789abcdef 203.0.113.10:1438 10.0.1.193:32081 0.001 0.004 0.000 200 200 1839 229 \"POST https://api.example.com:443/v1/track HTTP/1.1\" \"Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/116.0.0.0 Safari/537.36\" ECDHE-RSA-AES128-GCM-SHA256 TLSv1.2 arn:aws:elasticloadbalancing:us-east-1:123456789012:targetgroup/dummy-target/0123456789abcdef \"Root=1-64f6be04-000000000000000000000001\" \"api.example.com\" \"arn:aws:acm:us-east-1:123456789012:certificate/00000000-0000-0000-0000-000000000001\" 0 2023-09-05T05:35:00.258000Z \"waf,forward\" \"-\" \"-\" \"10.0.1.193:32081\" \"200\" \"-\" \"-\"",
        "https 2023-09-05T05:35:00.300000Z app/dummy-alb/0123456789abcdef 192.0.2.114:15719 10.0.23.208:32081 0.001 0.012 0.000 304 304 17965 298 \"GET https://cdn.example.com:443/v1/metrics HTTP/1.1\" \"Go-http-client/1.1\" ECDHE-RSA-AES128-GCM-SHA256 TLSv1.2 arn:aws:elasticloadbalancing:us-east-1:123456789012:targetgroup/dummy-target/0123456789abcdef \"Root=1-64f6be04-e42e5037d9f2dd0d\" \"cdn.example.com\" \"arn:aws:acm:us-east-1:123456789012:certificate/00000000-0000-0000-0000-000000000001\" 0 2023-09-05T05:35:00.520000Z \"waf,forward\" \"-\" \"-\" \"10.0.23.208:32081\" \"304\" \"-\" \"-\""];

    // iterate first 2 log lines
    for (i, log_line) in log_lines.iter().enumerate() {
        assert!(singles[0].entries[i].body == *log_line);
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_s3_event_large_with_sampling() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("100")),
            ("INTEGRATION_TYPE", Some("S3")),
            ("AWS_REGION", Some("eu-central-1")),
        ],
        run_test_s3_event_large_with_sampling(),
    )
    .await;
}

async fn run_cloudwatchlogs_event() {
    let config = Config::load_from_env().unwrap();
    let evt: Combined = serde_json::from_str(
        r#"{
            "awslogs": {
              "data": "H4sIAAAAAAAAAHWPwQqCQBCGX0Xm7EFtK+smZBEUgXoLCdMhFtKV3akI8d0bLYmibvPPN3wz00CJxmQnTO41whwWQRIctmEcB6sQbFC3CjW3XW8kxpOpP+OC22d1Wml1qZkQGtoMsScxaczKN3plG8zlaHIta5KqWsozoTYw3/djzwhpLwivWFGHGpAFe7DL68JlBUk+l7KSN7tCOEJ4M3/qOI49vMHj+zCKdlFqLaU2ZHV2a4Ct/an0/ivdX8oYc1UVX860fQDQiMdxRQEAAA=="
            }
          }"#)
    .expect("failed to parse cloudwatchlogs event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());
    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 2);
    let log_lines = ["[ERROR] First test message", "[ERROR] Second test message"];

    for (i, log_line) in log_lines.iter().enumerate() {
        assert!(
            singles[0].entries[i].body == *log_line,
            "log line: {}",
            singles[0].entries[i].body
        );
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "lambda",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_cloudwatchlogs_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("CloudWatch")),
        ],
        run_cloudwatchlogs_event(),
    )
    .await;
}

async fn run_cloudwatchlogs_event_with_log_stream_filter_match() {
    let config = Config::load_from_env().unwrap();
    let evt: Combined = serde_json::from_str(
        r#"{
            "awslogs": {
              "data": "H4sIAAAAAAAAAHWPwQqCQBCGX0Xm7EFtK+smZBEUgXoLCdMhFtKV3akI8d0bLYmibvPPN3wz00CJxmQnTO41whwWQRIctmEcB6sQbFC3CjW3XW8kxpOpP+OC22d1Wml1qZkQGtoMsScxaczKN3plG8zlaHIta5KqWsozoTYw3/djzwhpLwivWFGHGpAFe7DL68JlBUk+l7KSN7tCOEJ4M3/qOI49vMHj+zCKdlFqLaU2ZHV2a4Ct/an0/ivdX8oYc1UVX860fQDQiMdxRQEAAA=="
            }
          }"#,
    )
    .expect("failed to parse cloudwatchlogs event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());
    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(
        singles.len(),
        1,
        "stream matches filter - logs should be exported"
    );
    assert_eq!(singles[0].entries.len(), 2);
    assert_eq!(singles[0].entries[0].body, "[ERROR] First test message");
    assert_eq!(singles[0].entries[1].body, "[ERROR] Second test message");
}

async fn run_cloudwatchlogs_event_with_log_stream_filter_no_match() {
    let config = Config::load_from_env().unwrap();
    let evt: Combined = serde_json::from_str(
        r#"{
            "awslogs": {
              "data": "H4sIAAAAAAAAAHWPwQqCQBCGX0Xm7EFtK+smZBEUgXoLCdMhFtKV3akI8d0bLYmibvPPN3wz00CJxmQnTO41whwWQRIctmEcB6sQbFC3CjW3XW8kxpOpP+OC22d1Wml1qZkQGtoMsScxaczKN3plG8zlaHIta5KqWsozoTYw3/djzwhpLwivWFGHGpAFe7DL68JlBUk+l7KSN7tCOEJ4M3/qOI49vMHj+zCKdlFqLaU2ZHV2a4Ct/an0/ivdX8oYc1UVX860fQDQiMdxRQEAAA=="
            }
          }"#,
    )
    .expect("failed to parse cloudwatchlogs event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());
    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert!(
        singles.is_empty(),
        "stream doesn't match filter - no logs should be exported, got {}",
        singles.len()
    );
}

#[tokio::test]
async fn test_cloudwatchlogs_event_with_log_stream_filter_match() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("CloudWatch")),
            ("LOG_STREAM_FILTER", Some("testLogStream")), // fixture has logStream "testLogStream"
        ],
        run_cloudwatchlogs_event_with_log_stream_filter_match(),
    )
    .await;
}

#[tokio::test]
async fn test_cloudwatchlogs_event_with_log_stream_filter_no_match() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("CloudWatch")),
            ("LOG_STREAM_FILTER", Some("^develop")), // fixture has logStream "testLogStream" - no match
        ],
        run_cloudwatchlogs_event_with_log_stream_filter_no_match(),
    )
    .await;
}

async fn run_cloudwatchlogs_event_starlark() {
    coralogix_aws_shipper::logs::transform::reset_cache().await;

    let config = Config::load_from_env().unwrap();
    let evt: Combined = serde_json::from_str(
        r#"{
            "awslogs": {
              "data": "H4sIAAAAAAAAAHWPwQqCQBCGX0Xm7EFtK+smZBEUgXoLCdMhFtKV3akI8d0bLYmibvPPN3wz00CJxmQnTO41whwWQRIctmEcB6sQbFC3CjW3XW8kxpOpP+OC22d1Wml1qZkQGtoMsScxaczKN3plG8zlaHIta5KqWsozoTYw3/djzwhpLwivWFGHGpAFe7DL68JlBUk+l7KSN7tCOEJ4M3/qOI49vMHj+zCKdlFqLaU2ZHV2a4Ct/an0/ivdX8oYc1UVX860fQDQiMdxRQEAAA=="
            }
          }"#)
    .expect("failed to parse cloudwatchlogs event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());
    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 2);

    let expected_messages = ["[ERROR] First test message", "[ERROR] Second test message"];
    for (i, expected_msg) in expected_messages.iter().enumerate() {
        let actual: Value = serde_json::from_str(&singles[0].entries[i].body.to_string()).unwrap();
        assert_eq!(
            actual.get("message").and_then(|v| v.as_str()),
            Some(*expected_msg)
        );
        assert_eq!(
            actual.get("starlark_enriched").and_then(|v| v.as_bool()),
            Some(true)
        );
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "lambda",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_cloudwatchlogs_event_starlark() {
    use base64::Engine;

    let starlark_script = std::fs::read_to_string("tests/fixtures/starlark/cloudwatch_enrich.star")
        .expect("failed to read starlark script");
    let starlark_script_base64 = base64::engine::general_purpose::STANDARD.encode(&starlark_script);

    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("CloudWatch")),
            ("STARLARK_SCRIPT", Some(starlark_script_base64.as_str())),
        ],
        run_cloudwatchlogs_event_starlark(),
    )
    .await;
}

async fn run_cloudwatchlogs_event_with_tags() {
    let config = Config::load_from_env().unwrap();
    let evt: Combined = serde_json::from_str(
        r#"{
            "awslogs": {
              "data": "H4sIAAAAAAAAAHWPwQqCQBCGX0Xm7EFtK+smZBEUgXoLCdMhFtKV3akI8d0bLYmibvPPN3wz00CJxmQnTO41whwWQRIctmEcB6sQbFC3CjW3XW8kxpOpP+OC22d1Wml1qZkQGtoMsScxaczKN3plG8zlaHIta5KqWsozoTYw3/djzwhpLwivWFGHGpAFe7DL68JlBUk+l7KSN7tCOEJ4M3/qOI49vMHj+zCKdlFqLaU2ZHV2a4Ct/an0/ivdX8oYc1UVX860fQDQiMdxRQEAAA=="
            }
          }"#)
    .expect("failed to parse cloudwatchlogs event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());
    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    // When ENABLE_LOG_GROUP_TAGS is true, the code will attempt to fetch tags
    // The API call will fail (no real AWS credentials), but processing should continue
    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 2);

    // Verify that processing completed successfully even though tag fetch failed
    // Tags won't be present because the API call failed, but that's expected
    let log_lines = ["[ERROR] First test message", "[ERROR] Second test message"];
    for (i, log_line) in log_lines.iter().enumerate() {
        assert!(
            singles[0].entries[i].body.to_string().contains(log_line),
            "log line: {}",
            singles[0].entries[i].body
        );
    }
}

#[tokio::test]
async fn test_cloudwatchlogs_event_with_tags() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("CloudWatch")),
            ("ENABLE_LOG_GROUP_TAGS", Some("true")),
        ],
        run_cloudwatchlogs_event_with_tags(),
    )
    .await;
}

async fn run_cloudwatchlogs_event_without_tags_enabled() {
    let config = Config::load_from_env().unwrap();
    // Verify that enable_log_group_tags is false
    assert!(
        !config.enable_log_group_tags,
        "enable_log_group_tags should be false"
    );

    let evt: Combined = serde_json::from_str(
        r#"{
            "awslogs": {
              "data": "H4sIAAAAAAAAAHWPwQqCQBCGX0Xm7EFtK+smZBEUgXoLCdMhFtKV3akI8d0bLYmibvPPN3wz00CJxmQnTO41whwWQRIctmEcB6sQbFC3CjW3XW8kxpOpP+OC22d1Wml1qZkQGtoMsScxaczKN3plG8zlaHIta5KqWsozoTYw3/djzwhpLwivWFGHGpAFe7DL68JlBUk+l7KSN7tCOEJ4M3/qOI49vMHj+zCKdlFqLaU2ZHV2a4Ct/an0/ivdX8oYc1UVX860fQDQiMdxRQEAAA=="
            }
          }"#)
    .expect("failed to parse cloudwatchlogs event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());
    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 2);

    // Verify logs are processed normally
    let log_lines = ["[ERROR] First test message", "[ERROR] Second test message"];
    for (i, log_line) in log_lines.iter().enumerate() {
        assert!(
            singles[0].entries[i].body.to_string().contains(log_line),
            "log line: {}",
            singles[0].entries[i].body
        );
    }
}

#[tokio::test]
async fn test_cloudwatchlogs_event_without_tags_enabled() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("CloudWatch")),
            ("ENABLE_LOG_GROUP_TAGS", Some("false")),
        ],
        run_cloudwatchlogs_event_without_tags_enabled(),
    )
    .await;
}

async fn run_blocking_and_newline_pattern() {
    let s3_client = get_mock_s3client(Some("./tests/fixtures/multiline.log"))
        .expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let (bucket, key) = (
        "coralogix-serverless-repo",
        "coralogix-aws-shipper/multiline.log",
    );

    let evt: Combined = serde_json::from_str(s3event_string(bucket, key).as_str())
        .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 1);
    let log_lines = ["00:40:45.810 [main] INFO  example.MapMessageExample"];

    for (i, log_line) in log_lines.iter().enumerate() {
        assert!(
            singles[0].entries[i].body == *log_line,
            "log line: {}",
            singles[0].entries[i].body
        );
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "lambda",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_blocking_and_newline_pattern() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("S3")),
            ("BLOCKING_PATTERN", Some("ERROR")), // blocking pattern
            ("NEWLINE_PATTERN", Some(r"<\|>")),  // newline pattern
        ],
        run_blocking_and_newline_pattern(),
    )
    .await;
}

async fn run_test_empty_s3_event() {
    let s3_client =
        get_mock_s3client(Some("./tests/fixtures/empty.log")).expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let (bucket, key) = (
        "coralogix-serverless-repo",
        "coralogix-aws-shipper/empty.log",
    );
    let evt: Combined = serde_json::from_str(s3event_string(bucket, key).as_str())
        .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);
    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert!(singles.is_empty());
}

#[tokio::test]
async fn test_empty_s3_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("S3")),
        ],
        run_test_empty_s3_event(),
    )
    .await;
}

async fn run_sqs_s3_event() {
    let s3_client =
        get_mock_s3client(Some("./tests/fixtures/s3.log")).expect("failed to create s3 client");
    let config = Config::load_from_env().unwrap();

    let evt: Combined = serde_json::from_str(
        r#"{
            "Records": [
              {
                "attributes": {
                  "ApproximateFirstReceiveTimestamp": "0",
                  "ApproximateReceiveCount": "1",
                  "SenderId": "SENDERID:EXAMPLE",
                  "SentTimestamp": "0"
                },
                "awsRegion": "us-east-1",
                "body": "{\"Records\":[{\"eventVersion\":\"2.1\",\"eventSource\":\"aws:s3\",\"awsRegion\":\"us-east-1\",\"eventTime\":\"1970-01-01T00:00:00.000Z\",\"eventName\":\"ObjectCreated:Put\",\"userIdentity\":{\"principalId\":\"PRINCIPALID:EXAMPLE\"},\"requestParameters\":{\"sourceIPAddress\":\"192.0.2.1\"},\"responseElements\":{\"x-amz-request-id\":\"REQUESTIDEXAMPLE\",\"x-amz-id-2\":\"IDEXAMPLE\"},\"s3\":{\"s3SchemaVersion\":\"1.0\",\"configurationId\":\"CONFIGEXAMPLE\",\"bucket\":{\"name\":\"coralogix-serverless-repo\",\"ownerIdentity\":{\"principalId\":\"OWNERIDEXAMPLE\"},\"arn\":\"arn:aws:s3:::coralogix-serverless-repo\"},\"object\":{\"key\":\"coralogix-aws-shipper/s3.log\",\"size\":123,\"eTag\":\"ETAGEXAMPLE\",\"sequencer\":\"SEQUENCEREXAMPLE\"}}}]}",
                "eventSource": "aws:sqs",
                "eventSourceARN": "arn:aws:sqs:us-east-1:123456789012:SQSDLQ",
                "md5OfBody": "MD5EXAMPLE",
                "messageAttributes": {},
                "messageId": "00000000-0000-0000-0000-000000000000",
                "receiptHandle": "RECEIPTHANDLEEXAMPLE"
              }
            ]
          }"#
        )
    .expect("failed to parse sqs_s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 4);
    let log_lines = ["172.17.0.1 - - [26/Oct/2023:11:01:10 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:29:33 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:34:52 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:57:06 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\""];
    for (i, log_line) in log_lines.iter().enumerate() {
        assert!(singles[0].entries[i].body == *log_line);
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}
#[tokio::test]
async fn test_sqs_s3_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("S3")),
            ("AWS_REGION", Some("eu-central-1")),
        ],
        run_sqs_s3_event(),
    )
    .await;
}

async fn run_sqs_event() {
    run_sqs_event_with(|entry| {
        assert_eq!(entry.body, "[INFO] some test log line");
    })
    .await;
}

/// Shared SQS-event runner. Each test supplies its own body assertion so the
/// plain-path assertion does not depend on an unrelated feature flag.
async fn run_sqs_event_with(
    body_assert: impl Fn(&coralogix_aws_shipper::logs::model::ProcessedLog),
) {
    let config = Config::load_from_env().unwrap();
    let evt: Combined = serde_json::from_str(
        r#"{
            "Records": [
              {
                "attributes": {
                  "ApproximateFirstReceiveTimestamp": "0",
                  "ApproximateReceiveCount": "1",
                  "SenderId": "SENDERID:EXAMPLE",
                  "SentTimestamp": "0"
                },
                "awsRegion": "us-east-1",
                "body": "[INFO] some test log line",
                "eventSource": "aws:sqs",
                "eventSourceARN": "arn:aws:sqs:us-east-1:123000000000:SQSQUEUE",
                "md5OfBody": "MD5EXAMPLE",
                "messageAttributes": {},
                "messageId": "00000000-0000-0000-0000-000000000000",
                "receiptHandle": "RECEIPTHANDLEEXAMPLE"
              }
            ]
          }"#,
    )
    .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 1);
    let entry = &singles[0].entries[0];
    body_assert(entry);

    assert!(
        entry.application_name == "integration-testing",
        "got application_name: {}",
        entry.application_name
    );
    assert!(
        entry.subsystem_name == "lambda",
        "got subsystem_name: {}",
        entry.subsystem_name
    );
}
#[tokio::test]
async fn test_sqs_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("Sqs")),
        ],
        run_sqs_event(),
    )
    .await;
}

async fn run_sqs_event_starlark() {
    coralogix_aws_shipper::logs::transform::reset_cache().await;
    run_sqs_event().await;
}

#[tokio::test]
async fn test_sqs_event_starlark() {
    use base64::Engine;

    let starlark_script = std::fs::read_to_string("tests/fixtures/starlark/passthrough.star")
        .expect("failed to read starlark script");
    let starlark_script_base64 = base64::engine::general_purpose::STANDARD.encode(&starlark_script);

    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("Sqs")),
            ("STARLARK_SCRIPT", Some(starlark_script_base64.as_str())),
        ],
        run_sqs_event_starlark(),
    )
    .await;
}

async fn run_sqs_event_starlark_after_metadata() {
    coralogix_aws_shipper::logs::transform::reset_cache().await;
    run_sqs_event_with(|entry| {
        assert_eq!(
            entry.body["metadata_seen_by_script"],
            "00000000-0000-0000-0000-000000000000"
        );
    })
    .await;
    coralogix_aws_shipper::logs::transform::reset_cache().await;
}

#[tokio::test]
async fn test_sqs_event_starlark_after_metadata() {
    let script = r#"
def transform(event):
    event["metadata_seen_by_script"] = event["sqs.event.id"]
    return [event]
"#;

    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("test-key")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("INTEGRATION_TYPE", Some("Sqs")),
            ("ADD_METADATA", Some("sqs.event.id")),
            ("STARLARK_SCRIPT", Some(script)),
            ("STARLARK_TRANSFORM_AFTER_METADATA", Some("true")),
        ],
        run_sqs_event_starlark_after_metadata(),
    )
    .await;
}

async fn run_sqs_multiple_records_batched() {
    let config = Config::load_from_env().unwrap();
    // Event with 3 separate SQS records - these should be batched together in a single API call
    let evt: Combined = serde_json::from_str(
        r#"{
            "Records": [
              {
                "attributes": {
                  "ApproximateFirstReceiveTimestamp": "0",
                  "ApproximateReceiveCount": "1",
                  "SenderId": "SENDERID:EXAMPLE",
                  "SentTimestamp": "0"
                },
                "awsRegion": "us-east-1",
                "body": "SQS Message 1",
                "eventSource": "aws:sqs",
                "eventSourceARN": "arn:aws:sqs:us-east-1:123000000000:SQSQUEUE",
                "md5OfBody": "MD5EXAMPLE1",
                "messageAttributes": {},
                "messageId": "00000000-0000-0000-0000-000000000001",
                "receiptHandle": "RECEIPTHANDLEEXAMPLE1"
              },
              {
                "attributes": {
                  "ApproximateFirstReceiveTimestamp": "0",
                  "ApproximateReceiveCount": "1",
                  "SenderId": "SENDERID:EXAMPLE",
                  "SentTimestamp": "0"
                },
                "awsRegion": "us-east-1",
                "body": "SQS Message 2",
                "eventSource": "aws:sqs",
                "eventSourceARN": "arn:aws:sqs:us-east-1:123000000000:SQSQUEUE",
                "md5OfBody": "MD5EXAMPLE2",
                "messageAttributes": {},
                "messageId": "00000000-0000-0000-0000-000000000002",
                "receiptHandle": "RECEIPTHANDLEEXAMPLE2"
              },
              {
                "attributes": {
                  "ApproximateFirstReceiveTimestamp": "0",
                  "ApproximateReceiveCount": "1",
                  "SenderId": "SENDERID:EXAMPLE",
                  "SentTimestamp": "0"
                },
                "awsRegion": "us-east-1",
                "body": "SQS Message 3",
                "eventSource": "aws:sqs",
                "eventSourceARN": "arn:aws:sqs:us-east-1:123000000000:SQSQUEUE",
                "md5OfBody": "MD5EXAMPLE3",
                "messageAttributes": {},
                "messageId": "00000000-0000-0000-0000-000000000003",
                "receiptHandle": "RECEIPTHANDLEEXAMPLE3"
              }
            ]
          }"#,
    )
    .expect("failed to parse sqs_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();

    // Key assertion: All 3 records should be batched into a SINGLE API call
    assert_eq!(
        singles.len(),
        1,
        "Multiple SQS records should be batched into a single API call, got {} calls",
        singles.len()
    );

    // All 3 log entries should be in that single batch
    assert_eq!(
        singles[0].entries.len(),
        3,
        "All 3 records should be in the batch"
    );

    // Verify the content of each record
    let expected_logs = ["SQS Message 1", "SQS Message 2", "SQS Message 3"];
    for (i, expected) in expected_logs.iter().enumerate() {
        assert_eq!(
            singles[0].entries[i].body,
            *expected,
            "Record {} content mismatch",
            i + 1
        );
    }
}

#[tokio::test]
async fn test_sqs_multiple_records_batched() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("Sqs")),
        ],
        run_sqs_multiple_records_batched(),
    )
    .await;
}

async fn run_kinesis_event() {
    let config = Config::load_from_env().unwrap();
    let evt: Combined = serde_json::from_str(
        r#"{
            "Records": [
                {
                    "awsRegion": "us-east-1",
                    "eventID": "shardId-000000000000:00000000000000000000000000000000000000000000000000000000",
                    "eventName": "aws:kinesis:record",
                    "eventSource": "aws:kinesis",
                    "eventSourceARN": "arn:aws:kinesis:us-east-1:0000000000:stream/mystream",
                    "eventVersion": "1.0",
                    "invokeIdentityArn": "arn:aws:iam::0000000000:role/cargo-lambda-role-0000000-0000-0000-0000-00000000000",
                    "kinesis": {
                        "approximateArrivalTimestamp": 1704715421.323,
                        "data": "RHVtbXkgZGF0YQ==",
                        "kinesisSchemaVersion": "1.0",
                        "partitionKey": "partition_key",
                        "sequenceNumber": "49647983248916725783135500075978324609922193443375808530"
                    }
                }
            ]
        }"#,
    )
    .expect("failed to parse kinesis_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());
    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 1);
    let log_lines = ["Dummy data"];

    for (i, log_line) in log_lines.iter().enumerate() {
        assert!(
            singles[0].entries[i].body == *log_line,
            "log line: {}",
            singles[0].entries[i].body
        );
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "lambda",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}
#[tokio::test]
async fn test_kinesis_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("Kinesis")),
        ],
        run_kinesis_event(),
    )
    .await;
}

async fn run_kinesis_event_starlark() {
    coralogix_aws_shipper::logs::transform::reset_cache().await;
    run_kinesis_event().await;
}

#[tokio::test]
async fn test_kinesis_event_starlark() {
    use base64::Engine;

    let starlark_script = std::fs::read_to_string("tests/fixtures/starlark/passthrough.star")
        .expect("failed to read starlark script");
    let starlark_script_base64 = base64::engine::general_purpose::STANDARD.encode(&starlark_script);

    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("Kinesis")),
            ("STARLARK_SCRIPT", Some(starlark_script_base64.as_str())),
        ],
        run_kinesis_event_starlark(),
    )
    .await;
}

async fn run_kinesis_with_cloudwatch_event() {
    let config = Config::load_from_env().unwrap();
    let evt: Combined = serde_json::from_str(
        r#"{
            "Records": [
                {
                    "awsRegion": "us-east-1",
                    "eventID": "shardId-000000000000:00000000000000000000000000000000000000000000000000000000",
                    "eventName": "aws:kinesis:record",
                    "eventSource": "aws:kinesis",
                    "eventSourceARN": "arn:aws:kinesis:us-east-1:0000000000:stream/mystream",
                    "eventVersion": "1.0",
                    "invokeIdentityArn": "arn:aws:iam::0000000000:role/cargo-lambda-role-0000000-0000-0000-0000-00000000000",
                    "kinesis": {
                        "approximateArrivalTimestamp": 1704715421.323,
                        "data": "eyJvd25lciI6ICIxMTExMTExMTExMTEiLCAibG9nR3JvdXAiOiAiQ2xvdWRUcmFpbC9sb2dzIiwgImxvZ1N0cmVhbSI6ICIxMTExMTExMTExMTFfQ2xvdWRUcmFpbC9sb2dzX3VzLWVhc3QtMSIsICJzdWJzY3JpcHRpb25GaWx0ZXJzIjogWyJEZXN0aW5hdGlvbiJdLCAibWVzc2FnZVR5cGUiOiAiREFUQV9NRVNTQUdFIiwgImxvZ0V2ZW50cyI6IFt7ImlkIjogIjMxOTUzMTA2NjA2OTY2OTgzMzc4ODA5MDI1MDc5ODA0MjExMTQzMjg5NjE1NDI0Mjk4MjIxNTY4IiwgInRpbWVzdGFtcCI6IDE0MzI4MjY4NTUwMDAsICJtZXNzYWdlIjogImhlbGxvIHdvcmxkIn0sIHsiaWQiOiAiMzE5NTMxMDY2MDY5NjY5ODMzNzg4MDkwMjUwNzk4MDQyMTExNDMyODk2MTU0MjQyOTgyMjE1NjkiLCAidGltZXN0YW1wIjogMTQzMjgyNjg1NTAwMCwgIm1lc3NhZ2UiOiAiZ29vZGJ5ZSBkcmVhbXMifV19Cg==",
                        "kinesisSchemaVersion": "1.0",
                        "partitionKey": "partition_key",
                        "sequenceNumber": "49647983248916725783135500075978324609922193443375808530"
                    }
                }
            ]
        }"#,
    )
    .expect("failed to parse kinesis_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());
    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 2);
    let log_lines = ["hello world", "goodbye dreams"];

    for (i, log_line) in log_lines.iter().enumerate() {
        assert!(
            singles[0].entries[i].body == *log_line,
            "log line: {}",
            singles[0].entries[i].body
        );
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "lambda",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_kinesis_with_cloudwatch_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("Kinesis")),
        ],
        run_kinesis_with_cloudwatch_event(),
    )
    .await;
}

async fn run_kinesis_multiple_records_batched() {
    let config = Config::load_from_env().unwrap();
    // Event with 3 separate Kinesis records - these should be batched together in a single API call
    // Each record contains base64-encoded data: "Record 1", "Record 2", "Record 3"
    let evt: Combined = serde_json::from_str(
        r#"{
            "Records": [
                {
                    "awsRegion": "us-east-1",
                    "eventID": "shardId-000000000000:00000000000000000000000000000000000000000000000001",
                    "eventName": "aws:kinesis:record",
                    "eventSource": "aws:kinesis",
                    "eventSourceARN": "arn:aws:kinesis:us-east-1:0000000000:stream/mystream",
                    "eventVersion": "1.0",
                    "invokeIdentityArn": "arn:aws:iam::0000000000:role/cargo-lambda-role",
                    "kinesis": {
                        "approximateArrivalTimestamp": 1704715421.323,
                        "data": "UmVjb3JkIDE=",
                        "kinesisSchemaVersion": "1.0",
                        "partitionKey": "pk1",
                        "sequenceNumber": "49647983248916725783135500075978324609922193443375808531"
                    }
                },
                {
                    "awsRegion": "us-east-1",
                    "eventID": "shardId-000000000000:00000000000000000000000000000000000000000000000002",
                    "eventName": "aws:kinesis:record",
                    "eventSource": "aws:kinesis",
                    "eventSourceARN": "arn:aws:kinesis:us-east-1:0000000000:stream/mystream",
                    "eventVersion": "1.0",
                    "invokeIdentityArn": "arn:aws:iam::0000000000:role/cargo-lambda-role",
                    "kinesis": {
                        "approximateArrivalTimestamp": 1704715421.324,
                        "data": "UmVjb3JkIDI=",
                        "kinesisSchemaVersion": "1.0",
                        "partitionKey": "pk2",
                        "sequenceNumber": "49647983248916725783135500075978324609922193443375808532"
                    }
                },
                {
                    "awsRegion": "us-east-1",
                    "eventID": "shardId-000000000000:00000000000000000000000000000000000000000000000003",
                    "eventName": "aws:kinesis:record",
                    "eventSource": "aws:kinesis",
                    "eventSourceARN": "arn:aws:kinesis:us-east-1:0000000000:stream/mystream",
                    "eventVersion": "1.0",
                    "invokeIdentityArn": "arn:aws:iam::0000000000:role/cargo-lambda-role",
                    "kinesis": {
                        "approximateArrivalTimestamp": 1704715421.325,
                        "data": "UmVjb3JkIDM=",
                        "kinesisSchemaVersion": "1.0",
                        "partitionKey": "pk3",
                        "sequenceNumber": "49647983248916725783135500075978324609922193443375808533"
                    }
                }
            ]
        }"#,
    )
    .expect("failed to parse kinesis_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());
    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();

    // Key assertion: All 3 records should be batched into a SINGLE API call
    assert_eq!(
        singles.len(),
        1,
        "Multiple Kinesis records should be batched into a single API call, got {} calls",
        singles.len()
    );

    // All 3 log entries should be in that single batch
    assert_eq!(
        singles[0].entries.len(),
        3,
        "All 3 records should be in the batch"
    );

    // Verify the content of each record
    let expected_logs = ["Record 1", "Record 2", "Record 3"];
    for (i, expected) in expected_logs.iter().enumerate() {
        assert_eq!(
            singles[0].entries[i].body,
            *expected,
            "Record {} content mismatch",
            i + 1
        );
    }
}

#[tokio::test]
async fn test_kinesis_multiple_records_batched() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("Kinesis")),
        ],
        run_kinesis_multiple_records_batched(),
    )
    .await;
}

async fn run_kinesis_dynamic_app_name_per_record() {
    let config = Config::load_from_env().unwrap();
    // Three Kinesis records with distinct eventSourceARNs.
    // APP_NAME is set to {{kinesis.event.source_arn}}, so each log entry must carry
    // the application_name of its own record, not the last record's value.
    let evt: Combined = serde_json::from_str(
        r#"{
            "Records": [
                {
                    "awsRegion": "us-east-1",
                    "eventID": "shardId-000000000000:00000000000000000000000000000000000000000000000001",
                    "eventName": "aws:kinesis:record",
                    "eventSource": "aws:kinesis",
                    "eventSourceARN": "arn:aws:kinesis:us-east-1:000000000000:stream/stream-A",
                    "eventVersion": "1.0",
                    "invokeIdentityArn": "arn:aws:iam::000000000000:role/role",
                    "kinesis": {
                        "approximateArrivalTimestamp": 1704715421.323,
                        "data": "UmVjb3JkIEE=",
                        "kinesisSchemaVersion": "1.0",
                        "partitionKey": "pk1",
                        "sequenceNumber": "49647983248916725783135500075978324609922193443375808531"
                    }
                },
                {
                    "awsRegion": "us-east-1",
                    "eventID": "shardId-000000000000:00000000000000000000000000000000000000000000000002",
                    "eventName": "aws:kinesis:record",
                    "eventSource": "aws:kinesis",
                    "eventSourceARN": "arn:aws:kinesis:us-east-1:000000000000:stream/stream-B",
                    "eventVersion": "1.0",
                    "invokeIdentityArn": "arn:aws:iam::000000000000:role/role",
                    "kinesis": {
                        "approximateArrivalTimestamp": 1704715421.324,
                        "data": "UmVjb3JkIEI=",
                        "kinesisSchemaVersion": "1.0",
                        "partitionKey": "pk2",
                        "sequenceNumber": "49647983248916725783135500075978324609922193443375808532"
                    }
                },
                {
                    "awsRegion": "us-east-1",
                    "eventID": "shardId-000000000000:00000000000000000000000000000000000000000000000003",
                    "eventName": "aws:kinesis:record",
                    "eventSource": "aws:kinesis",
                    "eventSourceARN": "arn:aws:kinesis:us-east-1:000000000000:stream/stream-C",
                    "eventVersion": "1.0",
                    "invokeIdentityArn": "arn:aws:iam::000000000000:role/role",
                    "kinesis": {
                        "approximateArrivalTimestamp": 1704715421.325,
                        "data": "UmVjb3JkIEM=",
                        "kinesisSchemaVersion": "1.0",
                        "partitionKey": "pk3",
                        "sequenceNumber": "49647983248916725783135500075978324609922193443375808533"
                    }
                }
            ]
        }"#,
    )
    .expect("failed to parse kinesis_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());
    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();

    assert_eq!(
        singles.len(),
        1,
        "Multiple Kinesis records should still be sent in a single batched API call"
    );
    assert_eq!(
        singles[0].entries.len(),
        3,
        "All 3 records should produce one log entry each"
    );

    // Each entry must carry the application_name from its OWN record's source ARN.
    assert_eq!(
        singles[0].entries[0].application_name,
        "arn:aws:kinesis:us-east-1:000000000000:stream/stream-A",
        "Entry 0 should have stream-A as application_name"
    );
    assert_eq!(
        singles[0].entries[1].application_name,
        "arn:aws:kinesis:us-east-1:000000000000:stream/stream-B",
        "Entry 1 should have stream-B as application_name"
    );
    assert_eq!(
        singles[0].entries[2].application_name,
        "arn:aws:kinesis:us-east-1:000000000000:stream/stream-C",
        "Entry 2 should have stream-C as application_name"
    );
}

#[tokio::test]
async fn test_kinesis_dynamic_app_name_per_record() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            // Dynamic APP_NAME template that resolves from per-record Kinesis metadata
            ("APP_NAME", Some("{{kinesis.event.source_arn}}")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("Kinesis")),
        ],
        run_kinesis_dynamic_app_name_per_record(),
    )
    .await;
}

async fn run_sqs_dynamic_app_name_per_record() {
    let config = Config::load_from_env().unwrap();
    // Three SQS records with distinct message IDs.
    // APP_NAME is set to {{sqs.event.id}}, so each log entry must carry
    // the application_name of its own SQS message, not the last record's value.
    let evt: Combined = serde_json::from_str(
        r#"{
            "Records": [
                {
                    "attributes": {
                        "ApproximateFirstReceiveTimestamp": "0",
                        "ApproximateReceiveCount": "1",
                        "SenderId": "SENDERID",
                        "SentTimestamp": "0"
                    },
                    "awsRegion": "us-east-1",
                    "body": "SQS Message A",
                    "eventSource": "aws:sqs",
                    "eventSourceARN": "arn:aws:sqs:us-east-1:123000000000:SQSQUEUE",
                    "md5OfBody": "md5a",
                    "messageAttributes": {},
                    "messageId": "msg-id-A",
                    "receiptHandle": "rh1"
                },
                {
                    "attributes": {
                        "ApproximateFirstReceiveTimestamp": "0",
                        "ApproximateReceiveCount": "1",
                        "SenderId": "SENDERID",
                        "SentTimestamp": "0"
                    },
                    "awsRegion": "us-east-1",
                    "body": "SQS Message B",
                    "eventSource": "aws:sqs",
                    "eventSourceARN": "arn:aws:sqs:us-east-1:123000000000:SQSQUEUE",
                    "md5OfBody": "md5b",
                    "messageAttributes": {},
                    "messageId": "msg-id-B",
                    "receiptHandle": "rh2"
                },
                {
                    "attributes": {
                        "ApproximateFirstReceiveTimestamp": "0",
                        "ApproximateReceiveCount": "1",
                        "SenderId": "SENDERID",
                        "SentTimestamp": "0"
                    },
                    "awsRegion": "us-east-1",
                    "body": "SQS Message C",
                    "eventSource": "aws:sqs",
                    "eventSourceARN": "arn:aws:sqs:us-east-1:123000000000:SQSQUEUE",
                    "md5OfBody": "md5c",
                    "messageAttributes": {},
                    "messageId": "msg-id-C",
                    "receiptHandle": "rh3"
                }
            ]
        }"#,
    )
    .expect("failed to parse sqs_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());
    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();

    assert_eq!(
        singles.len(),
        1,
        "Multiple SQS records should still be sent in a single batched API call"
    );
    assert_eq!(
        singles[0].entries.len(),
        3,
        "All 3 SQS messages should produce one log entry each"
    );

    // Each entry must carry the application_name from its OWN SQS message ID.
    assert_eq!(
        singles[0].entries[0].application_name, "msg-id-A",
        "Entry 0 should have msg-id-A as application_name"
    );
    assert_eq!(
        singles[0].entries[1].application_name, "msg-id-B",
        "Entry 1 should have msg-id-B as application_name"
    );
    assert_eq!(
        singles[0].entries[2].application_name, "msg-id-C",
        "Entry 2 should have msg-id-C as application_name"
    );
}

#[tokio::test]
async fn test_sqs_dynamic_app_name_per_record() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            // Dynamic APP_NAME template that resolves from per-record SQS metadata
            ("APP_NAME", Some("{{sqs.event.id}}")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("Sqs")),
        ],
        run_sqs_dynamic_app_name_per_record(),
    )
    .await;
}

async fn run_cloudfront_s3_event() {
    let s3_client = get_mock_s3client(Some("./tests/fixtures/cloudfront.gz"))
        .expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let (bucket, key) = (
        "coralogix-serverless-repo",
        "coralogix-aws-shipper/cloudfront.gz",
    );
    let evt: Combined = serde_json::from_str(s3event_string(bucket, key).as_str())
        .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 4);

    let log_lines = ["{\"c-ip\": \"179.37.223.62\",\n  \"c-port\": 49375,\n  \"cs(Cookie)\": \"-\",\n  \"cs(Host)\": \"d2s17x7wkoojlc.cloudfront.net\",\n  \"cs(Referer)\": \"-\",\n  \"cs(User-Agent)\": \"Mozilla/5.0%20(Macintosh;%20Intel%20Mac%20OS%20X%2010_15_7)%20AppleWebKit/537.36%20(KHTML,%20like%20Gecko)%20Chrome/119.0.0.0%20Safari/537.36\",\n  \"cs-bytes\": 453,\n  \"cs-method\": \"GET\",\n  \"cs-protocol\": \"https\",\n  \"cs-protocol-version\": \"HTTP/2.0\",\n  \"cs-uri-query\": \"-\",\n  \"cs-uri-stem\": \"/\",\n  \"date\": \"2024-01-08\",\n  \"fle-encrypted-fields\": \"-\",\n  \"fle-status\": \"-\",\n  \"sc-bytes\": 780,\n  \"sc-content-len\": 507,\n  \"sc-content-type\": \"text/html\",\n  \"sc-range-end\": \"-\",\n  \"sc-range-start\": \"-\",\n  \"sc-status\": 502,\n  \"ssl-cipher\": \"TLS_AES_128_GCM_SHA256\",\n  \"ssl-protocol\": \"TLSv1.3\",\n  \"time\": \"16:56:53\",\n  \"time-taken\": \"0.167\",\n  \"time-to-first-byte\": \"0.167\",\n  \"x-edge-detailed-result-type\": \"OriginDnsError\",\n  \"x-edge-location\": \"EZE50-P2\",\n  \"x-edge-request-id\": \"3vr84z1By73gt94sb9ctFnbgUb1EK6rqQpoCPMSwbwok7D49uf3cVw==\",\n  \"x-edge-response-result-type\": \"Error\",\n  \"x-edge-result-type\": \"Error\",\n  \"x-forwarded-for\": \"-\",\n  \"x-host-header\": \"d2s17x7wkoojlc.cloudfront.net\"}",
        "{\"c-ip\": \"179.37.223.62\",\n  \"c-port\": 49375,\n  \"cs(Cookie)\": \"-\",\n  \"cs(Host)\": \"d2s17x7wkoojlc.cloudfront.net\",\n  \"cs(Referer)\": \"https://d2s17x7wkoojlc.cloudfront.net/\",\n  \"cs(User-Agent)\": \"Mozilla/5.0%20(Macintosh;%20Intel%20Mac%20OS%20X%2010_15_7)%20AppleWebKit/537.36%20(KHTML,%20like%20Gecko)%20Chrome/119.0.0.0%20Safari/537.36\",\n  \"cs-bytes\": 136,\n  \"cs-method\": \"GET\",\n  \"cs-protocol\": \"https\",\n  \"cs-protocol-version\": \"HTTP/2.0\",\n  \"cs-uri-query\": \"-\",\n  \"cs-uri-stem\": \"/favicon.ico\",\n  \"date\": \"2024-01-08\",\n  \"fle-encrypted-fields\": \"-\",\n  \"fle-status\": \"-\",\n  \"sc-bytes\": 781,\n  \"sc-content-len\": 507,\n  \"sc-content-type\": \"text/html\",\n  \"sc-range-end\": \"-\",\n  \"sc-range-start\": \"-\",\n  \"sc-status\": 502,\n  \"ssl-cipher\": \"TLS_AES_128_GCM_SHA256\",\n  \"ssl-protocol\": \"TLSv1.3\",\n  \"time\": \"16:56:54\",\n  \"time-taken\": \"0.163\",\n  \"time-to-first-byte\": \"0.163\",\n  \"x-edge-detailed-result-type\": \"OriginDnsError\",\n  \"x-edge-location\": \"EZE50-P2\",\n  \"x-edge-request-id\": \"bBnwFlTyBT0c29Ba_AuVD6ALSSu5nrUXzyW7XG74CwVMsbgpvdEF3Q==\",\n  \"x-edge-response-result-type\": \"Error\",\n  \"x-edge-result-type\": \"Error\",\n  \"x-forwarded-for\": \"-\",\n  \"x-host-header\": \"d2s17x7wkoojlc.cloudfront.net\"}",
        "{\"c-ip\": \"179.37.223.62\",\n  \"c-port\": 49391,\n  \"cs(Cookie)\": \"-\",\n  \"cs(Host)\": \"d2s17x7wkoojlc.cloudfront.net\",\n  \"cs(Referer)\": \"-\",\n  \"cs(User-Agent)\": \"Mozilla/5.0%20(Macintosh;%20Intel%20Mac%20OS%20X%2010_15_7)%20AppleWebKit/537.36%20(KHTML,%20like%20Gecko)%20Chrome/119.0.0.0%20Safari/537.36\",\n  \"cs-bytes\": 462,\n  \"cs-method\": \"GET\",\n  \"cs-protocol\": \"https\",\n  \"cs-protocol-version\": \"HTTP/2.0\",\n  \"cs-uri-query\": \"-\",\n  \"cs-uri-stem\": \"/\",\n  \"date\": \"2024-01-08\",\n  \"fle-encrypted-fields\": \"-\",\n  \"fle-status\": \"-\",\n  \"sc-bytes\": 785,\n  \"sc-content-len\": 507,\n  \"sc-content-type\": \"text/html\",\n  \"sc-range-end\": \"-\",\n  \"sc-range-start\": \"-\",\n  \"sc-status\": 502,\n  \"ssl-cipher\": \"TLS_AES_128_GCM_SHA256\",\n  \"ssl-protocol\": \"TLSv1.3\",\n  \"time\": \"16:56:59\",\n  \"time-taken\": \"0.001\",\n  \"time-to-first-byte\": \"0.001\",\n  \"x-edge-detailed-result-type\": \"Error\",\n  \"x-edge-location\": \"EZE50-P2\",\n  \"x-edge-request-id\": \"g9c8US-JEZ87C92_2dChfj-RiZ1aza8n0scq8XoXOESNqK94Yrpw9Q==\",\n  \"x-edge-response-result-type\": \"Error\",\n  \"x-edge-result-type\": \"Error\",\n  \"x-forwarded-for\": \"-\",\n  \"x-host-header\": \"d2s17x7wkoojlc.cloudfront.net\"}",
        "{\"c-ip\": \"179.37.223.62\",\n  \"c-port\": 49391,\n  \"cs(Cookie)\": \"-\",\n  \"cs(Host)\": \"d2s17x7wkoojlc.cloudfront.net\",\n  \"cs(Referer)\": \"https://d2s17x7wkoojlc.cloudfront.net/\",\n  \"cs(User-Agent)\": \"Mozilla/5.0%20(Macintosh;%20Intel%20Mac%20OS%20X%2010_15_7)%20AppleWebKit/537.36%20(KHTML,%20like%20Gecko)%20Chrome/119.0.0.0%20Safari/537.36\",\n  \"cs-bytes\": 136,\n  \"cs-method\": \"GET\",\n  \"cs-protocol\": \"https\",\n  \"cs-protocol-version\": \"HTTP/2.0\",\n  \"cs-uri-query\": \"-\",\n  \"cs-uri-stem\": \"/favicon.ico\",\n  \"date\": \"2024-01-08\",\n  \"fle-encrypted-fields\": \"-\",\n  \"fle-status\": \"-\",\n  \"sc-bytes\": 785,\n  \"sc-content-len\": 507,\n  \"sc-content-type\": \"text/html\",\n  \"sc-range-end\": \"-\",\n  \"sc-range-start\": \"-\",\n  \"sc-status\": 502,\n  \"ssl-cipher\": \"TLS_AES_128_GCM_SHA256\",\n  \"ssl-protocol\": \"TLSv1.3\",\n  \"time\": \"16:56:59\",\n  \"time-taken\": \"0.000\",\n  \"time-to-first-byte\": \"0.000\",\n  \"x-edge-detailed-result-type\": \"Error\",\n  \"x-edge-location\": \"EZE50-P2\",\n  \"x-edge-request-id\": \"d9gtwwsExRoLvnTr319jrfihZOGY3PbRbWOZq-_pPx0bVO00TKyEkw==\",\n  \"x-edge-response-result-type\": \"Error\",\n  \"x-edge-result-type\": \"Error\",\n  \"x-forwarded-for\": \"-\",\n  \"x-host-header\": \"d2s17x7wkoojlc.cloudfront.net\"}"];

    for (i, log_line) in log_lines.iter().enumerate() {
        let expected: Value = serde_json::from_str(log_line).unwrap();
        assert_eq!(singles[0].entries[i].body, expected);
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_cloudfront_s3_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("CloudFront")),
        ],
        run_cloudfront_s3_event(),
    )
    .await;
}

async fn run_test_s3_event_with_metadata() {
    let s3_client =
        get_mock_s3client(Some("./tests/fixtures/s3.log")).expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let (bucket, key) = ("coralogix-serverless-repo", "coralogix-aws-shipper/s3.log");
    let evt: Combined = serde_json::from_str(s3event_string(bucket, key).as_str())
        .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 4);
    let log_lines = ["{\"key_name\":\"coralogix-aws-shipper/s3.log\",\"bucket_name\":\"coralogix-serverless-repo\",\"message\":\"172.17.0.1 - - [26/Oct/2023:11:01:10 +0000] \\\"GET / HTTP/1.1\\\" 304 0 \\\"-\\\" \\\"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\\\" \\\"-\\\"\"}",
        "{\"key_name\":\"coralogix-aws-shipper/s3.log\",\"bucket_name\":\"coralogix-serverless-repo\",\"message\":\"172.17.0.1 - - [26/Oct/2023:11:29:33 +0000] \\\"GET / HTTP/1.1\\\" 304 0 \\\"-\\\" \\\"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\\\" \\\"-\\\"\"}",
        "{\"key_name\":\"coralogix-aws-shipper/s3.log\",\"bucket_name\":\"coralogix-serverless-repo\",\"message\":\"172.17.0.1 - - [26/Oct/2023:11:34:52 +0000] \\\"GET / HTTP/1.1\\\" 304 0 \\\"-\\\" \\\"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\\\" \\\"-\\\"\"}",
        "{\"key_name\":\"coralogix-aws-shipper/s3.log\",\"bucket_name\":\"coralogix-serverless-repo\",\"message\":\"172.17.0.1 - - [26/Oct/2023:11:57:06 +0000] \\\"GET / HTTP/1.1\\\" 304 0 \\\"-\\\" \\\"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\\\" \\\"-\\\"\"}"];
    for (i, log_line) in log_lines.iter().enumerate() {
        let expected: Value = serde_json::from_str(log_line).unwrap();
        assert_eq!(singles[0].entries[i].body, expected);
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_s3_event_with_metadata() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("S3")),
            ("AWS_REGION", Some("eu-central-1")),
            ("ADD_METADATA", Some("bucket_name,key_name")),
        ],
        run_test_s3_event_with_metadata(),
    )
    .await;
}

async fn run_test_s3_event_elb() {
    let s3_client =
        get_mock_s3client(Some("./tests/fixtures/elb.log.gz")).expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let (bucket, key) = (
        "coralogix-serverless-repo",
        "coralogix-aws-shipper/elb.log.gz",
    );
    let evt: Combined = serde_json::from_str(s3event_string(bucket, key).as_str())
        .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();

    // print number of entries and singles
    println!("singles: {:?}", singles.len());
    println!("entries: {:?}", singles[0].entries.len());

    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 576);

    let first_line = r#"grpcs 2024-01-15T12:10:00.200705Z app/dummy-alb/0123456789abcdef 203.0.113.50:36584 10.0.3.185:9002 0.000 0.023 0.000 200 200 588 429 "POST https://metrics.example.com:443/example.metrics.v1.MetricsService/ReportMetrics HTTP/2.0" "grpc-go/1.46.2" TLS_AES_128_GCM_SHA256 TLSv1.3 arn:aws:elasticloadbalancing:us-east-1:123456789012:targetgroup/dummy-target/0123456789abcdef "Root=1-65a52098-000000000000000000000001" "metrics.example.com" "arn:aws:acm:us-east-1:123456789012:certificate/00000000-0000-0000-0000-000000000002" 2 2024-01-15T12:10:00.176000Z "forward" "-" "-" "10.0.3.185:9002" "200" "-" "-""#;
    let last_line = r#"grpcs 2024-01-15T12:15:00.094329Z app/dummy-alb/0123456789abcdef 203.0.113.50:36584 10.0.3.185:9002 0.000 0.001 0.000 200 200 324 433 "POST https://metrics.example.com:443/example.brain.hello.v1.HelloService/Hello HTTP/2.0" "grpc-go/1.46.2" TLS_AES_128_GCM_SHA256 TLSv1.3 arn:aws:elasticloadbalancing:us-east-1:123456789012:targetgroup/dummy-target/0123456789abcdef "Root=1-65a521c4-000000000000000000000576" "metrics.example.com" "arn:aws:acm:us-east-1:123456789012:certificate/00000000-0000-0000-0000-000000000002" 2 2024-01-15T12:15:00.092000Z "forward" "-" "-" "10.0.3.185:9002" "200" "-" "-""#;

    assert!(
        first_line == singles[0].entries[0].body,
        "got: {}",
        singles[0].entries[0].body
    );
    assert!(
        last_line == singles[0].entries.last().unwrap().body,
        "got: {}",
        singles[0].entries.last().unwrap().body
    );

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_s3_event_elb() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("S3")),
            ("AWS_REGION", Some("eu-central-1")),
        ],
        run_test_s3_event_elb(),
    )
    .await;
}

async fn run_kafka_event() {
    let config = Config::load_from_env().unwrap();
    let evt: Combined = serde_json::from_str(
        r#"{
            "eventSource": "SelfManagedKafka",
            "bootstrapServers":"b-2.demo-cluster-1.a1bcde.c1.kafka.us-east-1.amazonaws.com:9092,b-1.demo-cluster-1.a1bcde.c1.kafka.us-east-1.amazonaws.com:9092",
            "records":{
               "mytopic-0":[
                  {
                     "topic":"mytopic",
                     "partition":0,
                     "offset":15,
                     "timestamp":1545084650987,
                     "timestampType":"CREATE_TIME",
                     "key":"abcDEFghiJKLmnoPQRstuVWXyz1234==",
                     "value":"some log message",
                     "headers":[
                        {
                           "headerKey":[
                              104,
                              101,
                              97,
                              100,
                              101,
                              114,
                              86,
                              97,
                              108,
                              117,
                              101
                           ]
                        }
                     ]
                  }
               ]
            }
         }"#,
    )
    .expect("failed to parse kafka_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 1);
    let log_line = "some log message";
    assert!(
        singles[0].entries[0].body == *log_line,
        "log line: {}",
        singles[0].entries[0].body
    );

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "lambda",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

async fn run_kafka_event_starlark() {
    coralogix_aws_shipper::logs::transform::reset_cache().await;
    run_kafka_event().await;
}

#[tokio::test]
async fn test_kafka_event_starlark() {
    use base64::Engine;

    let starlark_script = std::fs::read_to_string("tests/fixtures/starlark/passthrough.star")
        .expect("failed to read starlark script");
    let starlark_script_base64 = base64::engine::general_purpose::STANDARD.encode(&starlark_script);

    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("MSK")),
            ("STARLARK_SCRIPT", Some(starlark_script_base64.as_str())),
        ],
        run_kafka_event_starlark(),
    )
    .await;
}

async fn run_kafka_event_with_base64() {
    let config = Config::load_from_env().unwrap();
    let evt: Combined = serde_json::from_str(
        r#"{
            "Records": [
                {
                    "messageId": "b5156cca-4ed0-4cb7-9442-8e46ae4b3e5d",
                    "receiptHandle": "AQEB6ta8ohm23aNk42lK81DX7DIjGRhxS9LVXbHV5JrRknqXQiwvEy7+vg6ugf5Fxq1wqs6IoEItfCfiy1vicHYgeyIlGfMT3WvVtt52SWxPZ+3+nw1xdD8VVg+pfDmciCo+MvlprgYCzxF6LtTo7zI3NDr3pSV80vhA1LVr7kSX2SfAJPKDhiaa15GGE4IlBKugKhIPITDkuUqyTPbIYpEp8c7SCcTOer2V/P36t2h/q2mhyc8CKPCiPgzEjrYoqN/j4jHpuBfoZwREXWG6rRvor1SWVNUEsqM+0PXOXIqn01fPq1DXVhSakgbayE0ubVZzwyo+PAgyRot5gbauGBNuZA2UVKOV1uIhZknBBKnY8tS3KXAW73gbo9HnC2QSVCLEaVJHpkeFCnYFLcKPbtzQHQ==",
                    "body": "{\"eventSource\": \"SelfManagedKafka\", \"bootstrapServers\": \"b-2.demo-cluster-1.a1bcde.c1.kafka.us-east-1.amazonaws.com:9092,b-1.demo-cluster-1.a1bcde.c1.kafka.us-east-1.amazonaws.com:9092\", \"records\": {\"mytopic-0\": [{\"topic\": \"mytopic\", \"partition\": 0, \"offset\": 15, \"timestamp\": 1545084650987, \"timestampType\": \"CREATE_TIME\", \"key\": \"abcDEFghiJKLmnoPQRstuVWXyz1234==\", \"value\": \"c29tZSBsb2cgbWVzc2FnZQ==\", \"headers\": [{\"headerKey\": [104, 101, 97, 100, 101, 114, 86, 97, 108, 117, 101]}]}]}}",
                    "attributes": {
                        "ApproximateReceiveCount": "1",
                        "AWSTraceHeader": "Root=1-65ee26d2-7c8c4bb474a1c68815406000;Parent=79bf6658adb7892f;Sampled=0;Lineage=baa0488a:0",
                        "SentTimestamp": "1710106323275",
                        "SenderId": "AROAQQXZCKJODR6OC5JA7:awslambda_165_20240310213203238",
                        "ApproximateFirstReceiveTimestamp": "1710106323276"
                    },
                    "messageAttributes": {
                        "RequestID": {
                            "stringValue": "44893703-7ce3-4038-87f1-ba00988ba1c5",
                            "stringListValues": [],
                            "binaryListValues": [],
                            "dataType": "String"
                        },
                        "ErrorCode": {
                            "stringValue": "200",
                            "stringListValues": [],
                            "binaryListValues": [],
                            "dataType": "Number"
                        },
                        "ErrorMessage": {
                            "stringValue": "Something went wrong",
                            "stringListValues": [],
                            "binaryListValues": [],
                            "dataType": "String"
                        }
                    },
                    "md5OfMessageAttributes": "6cc09da96b76ed00eb8583de71c9ca23",
                    "md5OfBody": "4062d4b3c73c4a11695cff4713bd1911",
                    "eventSource": "aws:sqs",
                    "eventSourceARN": "arn:aws:sqs:eu-west-1:035955823196:dlq-EchoDLQ-ZhCQ49N5iRjT",
                    "awsRegion": "eu-west-1"
                }
            ]
        }"#,
    )
    .expect("failed to parse kinesis_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());
    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 1);
    let log_line = "some log message";
    assert!(
        singles[0].entries[0].body == *log_line,
        "log line: {}",
        singles[0].entries[0].body
    );

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "lambda",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[test_log::test(tokio::test)]
async fn test_kafka_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("MSK")),
            ("RUST_LOG", Some("debug")),
            ("STARLARK_SCRIPT", None),
        ],
        run_kafka_event(),
    )
    .await;

    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("Kafka")),
            ("RUST_LOG", Some("debug")),
            ("STARLARK_SCRIPT", None),
        ],
        run_kafka_event(),
    )
    .await;

    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("SUB_NAME", Some("lambda")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("Kafka")),
            ("RUST_LOG", Some("debug")),
        ],
        run_kafka_event_with_base64(),
    )
    .await;
}

#[tokio::test]
async fn test_invalid_event() {
    let r = serde_json::from_str::<Combined>(
        r#"{
        "test": "unsupported event",
        "type": "invalid"
    }"#,
    )
    .map_err(|e| e.to_string());

    assert!(r.is_err());
    assert!(r.err() == Some("unsupported or bad event type: {\"test\":\"unsupported event\",\"type\":\"invalid\"}".to_string()));
}

async fn run_test_ecrscan_event() {
    let ecr_client = get_mock_ecrclient(Some("./tests/fixtures/ecr_scan.log"))
        .expect("failed to create ecr client");
    let config = Config::load_from_env().expect("failed to load config from env");
    let evt: Combined = serde_json::from_str(
        r#"{
            "account": "0000000000",
            "detail": {
              "finding-severity-counts": {
                "CRITICAL": 3,
                "HIGH": 18,
                "LOW": 1,
                "MEDIUM": 5,
                "UNDEFINED": 1
              },
              "image-digest": "sha256:f4268a8ed09f97f520000e7687b681d7d000780c8ef30d7fc0f23140234a7206",
              "image-tags": [
                "latest"
              ],
              "repository-name": "lopp",
              "scan-status": "COMPLETE"
            },
            "detail-type": "ECR Image Scan",
            "id": "903ef8eb-7379-683e-0000-be8a83c17ae1",
            "region": "us-east-1",
            "resources": [
              "arn:aws:ecr:us-east-1:00000000000:repository/lopp"
            ],
            "source": "aws.ecr",
            "time": "2024-01-18T11:06:24Z",
            "version": "0"
          }"#,
    ).expect("failed to parse ecrscan_event");
    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();
    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 4);
    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_ecrscan_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("SUB_NAME", Some("coralogix-serverless-repo")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("EcrScan")),
            ("AWS_REGION", Some("eu-central-1")),
        ],
        run_test_ecrscan_event(),
    )
    .await;
}

async fn run_test_s3_retry_limit_reached_dlq_event() {
    let evt: Combined = serde_json::from_str(r#"{
        "Records": [
            {
                "messageId": "b5156cca-4ed0-4cb7-9442-8e46ae4b3e5d",
                "receiptHandle": "AQEB6ta8ohm23aNk42lK81DX7DIjGRhxS9LVXbHV5JrRknqXQiwvEy7+vg6ugf5Fxq1wqs6IoEItfCfiy1vicHYgeyIlGfMT3WvVtt52SWxPZ+3+nw1xdD8VVg+pfDmciCo+MvlprgYCzxF6LtTo7zI3NDr3pSV80vhA1LVr7kSX2SfAJPKDhiaa15GGE4IlBKugKhIPITDkuUqyTPbIYpEp8c7SCcTOer2V/P36t2h/q2mhyc8CKPCiPgzEjrYoqN/j4jHpuBfoZwREXWG6rRvor1SWVNUEsqM+0PXOXIqn01fPq1DXVhSakgbayE0ubVZzwyo+PAgyRot5gbauGBNuZA2UVKOV1uIhZknBBKnY8tS3KXAW73gbo9HnC2QSVCLEaVJHpkeFCnYFLcKPbtzQHQ==",
                "body": "{\"Records\": [{\"eventVersion\": \"2.0\", \"eventSource\": \"aws:s3\", \"awsRegion\": \"us-east-1\", \"eventTime\": \"1970-01-01T00:00:00.000Z\", \"eventName\": \"ObjectCreated:Put\", \"userIdentity\": {\"principalId\": \"EXAMPLE\"}, \"requestParameters\": {\"sourceIPAddress\": \"127.0.0.1\"}, \"responseElements\": {\"x-amz-request-id\": \"EXAMPLE123456789\", \"x-amz-id-2\": \"EXAMPLE123/5678abcdefghijklambdaisawesome/mnopqrstuvwxyzABCDEFGH\"}, \"s3\": {\"s3SchemaVersion\": \"1.0\", \"configurationId\": \"testConfigRule\", \"bucket\": {\"name\": \"example-bucket\", \"ownerIdentity\": {\"principalId\": \"EXAMPLE\"}, \"arn\": \"arn:aws:s3:::example-bucket\"}, \"object\": {\"key\": \"test/key\", \"size\": 1024, \"eTag\": \"0123456789abcdef0123456789abcdef\", \"sequencer\": \"0A1B2C3D4E5F678901\"}}}]}",
                "attributes": {
                    "ApproximateReceiveCount": "1",
                    "AWSTraceHeader": "Root=1-65ee26d2-7c8c4bb474a1c68815406000;Parent=79bf6658adb7892f;Sampled=0;Lineage=baa0488a:0",
                    "SentTimestamp": "1710106323275",
                    "SenderId": "AROAQQXZCKJODR6OC5JA7:awslambda_165_20240310213203238",
                    "ApproximateFirstReceiveTimestamp": "1710106323276"
                },
                "messageAttributes": {
                    "RequestID": {
                        "stringValue": "44893703-7ce3-4038-87f1-ba00988ba1c5",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "String"
                    },
                    "ErrorCode": {
                        "stringValue": "200",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "Number"
                    },
                    "ErrorMessage": {
                        "stringValue": "Something went wrong",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "String"
                    },
                    "retry": {
                        "stringValue": "3",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "String"
                    }
                },
                "md5OfMessageAttributes": "6cc09da96b76ed00eb8583de71c9ca23",
                "md5OfBody": "4062d4b3c73c4a11695cff4713bd1911",
                "eventSource": "aws:sqs",
                "eventSourceARN": "arn:aws:sqs:eu-west-1:035955823196:dlq-EchoDLQ-ZhCQ49N5iRjT",
                "awsRegion": "eu-west-1"
            }
        ]
    }"#).expect("failed to parse ecrscan_event");

    let s3_replay_event_failure = aws_smithy_http_client::test_util::ReplayEvent::new(
        http::Request::builder()
            .body(aws_smithy_types::body::SdkBody::empty())
            .unwrap(),
        http::Response::builder()
            .status(500) // invooke server error
            .body(aws_smithy_types::body::SdkBody::empty())
            .unwrap(),
    );

    let response_data = std::fs::read("tests/fixtures/s3.log")
        .map_err(|e| e.to_string())
        .expect("failed to read test fixture: tests/fixtures/s3.log");

    let s3_replay_event_get_object = aws_smithy_http_client::test_util::ReplayEvent::new(
        http::Request::builder()
            .body(aws_smithy_types::body::SdkBody::empty())
            .unwrap(),
        http::Response::builder()
            .status(200) // invooke server error
            .body(aws_smithy_types::body::SdkBody::from(response_data))
            .unwrap(),
    );

    let s3_relay_client = aws_smithy_http_client::test_util::StaticReplayClient::new(vec![
        s3_replay_event_failure,
        s3_replay_event_get_object,
        // s3_replay_event_result,
    ]);

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = make_client!(aws_sdk_s3, s3_relay_client);
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    let config = Config::load_from_env().expect("failed to load config from env");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());
    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let req_count = s3_relay_client.actual_requests().count();
    assert_eq!(req_count, 2, "expected 2 requests, got {}", req_count);

    // Assert the replayed S3 response body was read and processed: exporter received logs from tests/fixtures/s3.log
    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1, "expected 1 export batch");
    assert_eq!(
        singles[0].entries.len(),
        4,
        "expected 4 log lines from s3.log fixture"
    );
    let expected_log_lines = [
        "172.17.0.1 - - [26/Oct/2023:11:01:10 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:29:33 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:34:52 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:57:06 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
    ];
    for (i, expected) in expected_log_lines.iter().enumerate() {
        assert_eq!(
            singles[0].entries[i].body,
            *expected,
            "log line {} should match fixture content",
            i + 1
        );
    }
}

#[tokio::test]
async fn test_s3_retry_limit_reached_dlq_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("SUB_NAME", Some("coralogix-serverless-repo")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("S3")),
            ("AWS_REGION", Some("eu-central-1")),
            (
                "DLQ_ARN",
                Some("arn:aws:sqs:eu-west-1:035955823196:dlq-EchoDLQ-ZhCQ49N5iRjT"),
            ),
            (
                "DLQ_URL",
                Some("https://sqs.eu-west-1.amazonaws.com/035955823196/dlq-EchoDLQ-ZhCQ49N5iRjT"),
            ),
            ("DLQ_RETRY_LIMIT", Some("2")),
            ("DLQ_S3_BUCKET", Some("dlq_bucket")),
        ],
        run_test_s3_retry_limit_reached_dlq_event(),
    )
    .await;
}

async fn run_test_cloudwatch_retry_limit_reached_dlq_event() {
    let evt: Combined = serde_json::from_str(r#"{
        "Records": [
            {
                "messageId": "b5156cca-4ed0-4cb7-9442-8e46ae4b3e5d",
                "receiptHandle": "AQEB6ta8ohm23aNk42lK81DX7DIjGRhxS9LVXbHV5JrRknqXQiwvEy7+vg6ugf5Fxq1wqs6IoEItfCfiy1vicHYgeyIlGfMT3WvVtt52SWxPZ+3+nw1xdD8VVg+pfDmciCo+MvlprgYCzxF6LtTo7zI3NDr3pSV80vhA1LVr7kSX2SfAJPKDhiaa15GGE4IlBKugKhIPITDkuUqyTPbIYpEp8c7SCcTOer2V/P36t2h/q2mhyc8CKPCiPgzEjrYoqN/j4jHpuBfoZwREXWG6rRvor1SWVNUEsqM+0PXOXIqn01fPq1DXVhSakgbayE0ubVZzwyo+PAgyRot5gbauGBNuZA2UVKOV1uIhZknBBKnY8tS3KXAW73gbo9HnC2QSVCLEaVJHpkeFCnYFLcKPbtzQHQ==",
                "body": "{\"awslogs\": {\"data\": \"H4sIAAAAAAAAAHWPwQqCQBCGX0Xm7EFtK+smZBEUgXoLCdMhFtKV3akI8d0bLYmibvPPN3wz00CJxmQnTO41whwWQRIctmEcB6sQbFC3CjW3XW8kxpOpP+OC22d1Wml1qZkQGtoMsScxaczKN3plG8zlaHIta5KqWsozoTYw3/djzwhpLwivWFGHGpAFe7DL68JlBUk+l7KSN7tCOEJ4M3/qOI49vMHj+zCKdlFqLaU2ZHV2a4Ct/an0/ivdX8oYc1UVX860fQDQiMdxRQEAAA==\"}}",
                "attributes": {
                    "ApproximateReceiveCount": "1",
                    "AWSTraceHeader": "Root=1-65ee26d2-7c8c4bb474a1c68815406000;Parent=79bf6658adb7892f;Sampled=0;Lineage=baa0488a:0",
                    "SentTimestamp": "1710106323275",
                    "SenderId": "AROAQQXZCKJODR6OC5JA7:awslambda_165_20240310213203238",
                    "ApproximateFirstReceiveTimestamp": "1710106323276"
                },
                "messageAttributes": {
                    "RequestID": {
                        "stringValue": "44893703-7ce3-4038-87f1-ba00988ba1c5",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "String"
                    },
                    "ErrorCode": {
                        "stringValue": "200",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "Number"
                    },
                    "ErrorMessage": {
                        "stringValue": "Something went wrong",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "String"
                    },
                    "retry": {
                        "stringValue": "3",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "String"
                    }
                },
                "md5OfMessageAttributes": "6cc09da96b76ed00eb8583de71c9ca23",
                "md5OfBody": "4062d4b3c73c4a11695cff4713bd1911",
                "eventSource": "aws:sqs",
                "eventSourceARN": "arn:aws:sqs:eu-west-1:035955823196:dlq-EchoDLQ-ZhCQ49N5iRjT",
                "awsRegion": "eu-west-1"
            }
        ]
    }"#).expect("failed to parse ecrscan_event");

    let s3_replay_event_result = aws_smithy_http_client::test_util::ReplayEvent::new(
        http::Request::builder()
            .body(aws_smithy_types::body::SdkBody::empty())
            .unwrap(),
        http::Response::builder()
            .status(200) // invooke server error
            .body(aws_smithy_types::body::SdkBody::empty())
            .unwrap(),
    );

    let s3_relay_client =
        aws_smithy_http_client::test_util::StaticReplayClient::new(vec![s3_replay_event_result]);

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = make_client!(aws_sdk_s3, s3_relay_client);
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    let config = Config::load_from_env().expect("failed to load config from env");

    let exporter = Arc::new(FailingLogExporter);
    let event = LambdaEvent::new(evt, Context::default());
    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let req_count = s3_relay_client.actual_requests().count();
    assert_eq!(req_count, 1, "expected 1 requests, got {}", req_count);

    s3_relay_client.actual_requests().for_each(|v| {
        let val = std::str::from_utf8(v.body().bytes().unwrap()).unwrap();
        println!("{}", val);
        println!("{}", v.uri());

        let time_prefix = chrono::Local::now()
            .format("coraligx-aws-shipper/failed-events/%Y/%m/%d/%H")
            .to_string();

        let expected_uri = format!(
            "https://s3.eu-central-1.amazonaws.com/dlq_bucket/{}/testLogGroup/testLogStream/edcd7c7fd888d56191a8073d5b0283d1.json?x-id=PutObject", 
            time_prefix
        );

        assert_eq!(expected_uri, v.uri(), "request uri does not match expect");
        assert_eq!(
            r#"{"awslogs": {"data": "H4sIAAAAAAAAAHWPwQqCQBCGX0Xm7EFtK+smZBEUgXoLCdMhFtKV3akI8d0bLYmibvPPN3wz00CJxmQnTO41whwWQRIctmEcB6sQbFC3CjW3XW8kxpOpP+OC22d1Wml1qZkQGtoMsScxaczKN3plG8zlaHIta5KqWsozoTYw3/djzwhpLwivWFGHGpAFe7DL68JlBUk+l7KSN7tCOEJ4M3/qOI49vMHj+zCKdlFqLaU2ZHV2a4Ct/an0/ivdX8oYc1UVX860fQDQiMdxRQEAAA=="}}"#,
            val,
            "request both does not match"
        )
    });
}

#[tokio::test]
async fn test_cloudwatch_retry_limit_reached_dlq_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("SUB_NAME", Some("coralogix-serverless-repo")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("CloudWatch")),
            ("AWS_REGION", Some("eu-central-1")),
            (
                "DLQ_ARN",
                Some("arn:aws:sqs:eu-west-1:035955823196:dlq-EchoDLQ-ZhCQ49N5iRjT"),
            ),
            (
                "DLQ_URL",
                Some("https://sqs.eu-west-1.amazonaws.com/035955823196/dlq-EchoDLQ-ZhCQ49N5iRjT"),
            ),
            ("DLQ_RETRY_LIMIT", Some("2")),
            ("DLQ_S3_BUCKET", Some("dlq_bucket")),
        ],
        run_test_cloudwatch_retry_limit_reached_dlq_event(),
    )
    .await;
}

async fn run_test_route_failed_event_to_dlq() {
    let evt: Combined = serde_json::from_str(r#"{
        "Records": [
            {
                "messageId": "b5156cca-4ed0-4cb7-9442-8e46ae4b3e5d",
                "receiptHandle": "AQEB6ta8ohm23aNk42lK81DX7DIjGRhxS9LVXbHV5JrRknqXQiwvEy7+vg6ugf5Fxq1wqs6IoEItfCfiy1vicHYgeyIlGfMT3WvVtt52SWxPZ+3+nw1xdD8VVg+pfDmciCo+MvlprgYCzxF6LtTo7zI3NDr3pSV80vhA1LVr7kSX2SfAJPKDhiaa15GGE4IlBKugKhIPITDkuUqyTPbIYpEp8c7SCcTOer2V/P36t2h/q2mhyc8CKPCiPgzEjrYoqN/j4jHpuBfoZwREXWG6rRvor1SWVNUEsqM+0PXOXIqn01fPq1DXVhSakgbayE0ubVZzwyo+PAgyRot5gbauGBNuZA2UVKOV1uIhZknBBKnY8tS3KXAW73gbo9HnC2QSVCLEaVJHpkeFCnYFLcKPbtzQHQ==",
                "body": "{\"Records\": [{\"eventVersion\": \"2.0\", \"eventSource\": \"aws:s3\", \"awsRegion\": \"us-east-1\", \"eventTime\": \"1970-01-01T00:00:00.000Z\", \"eventName\": \"ObjectCreated:Put\", \"userIdentity\": {\"principalId\": \"EXAMPLE\"}, \"requestParameters\": {\"sourceIPAddress\": \"127.0.0.1\"}, \"responseElements\": {\"x-amz-request-id\": \"EXAMPLE123456789\", \"x-amz-id-2\": \"EXAMPLE123/5678abcdefghijklambdaisawesome/mnopqrstuvwxyzABCDEFGH\"}, \"s3\": {\"s3SchemaVersion\": \"1.0\", \"configurationId\": \"testConfigRule\", \"bucket\": {\"name\": \"example-bucket\", \"ownerIdentity\": {\"principalId\": \"EXAMPLE\"}, \"arn\": \"arn:aws:s3:::example-bucket\"}, \"object\": {\"key\": \"test/key\", \"size\": 1024, \"eTag\": \"0123456789abcdef0123456789abcdef\", \"sequencer\": \"0A1B2C3D4E5F678901\"}}}]}",
                "attributes": {
                    "ApproximateReceiveCount": "1",
                    "AWSTraceHeader": "Root=1-65ee26d2-7c8c4bb474a1c68815406000;Parent=79bf6658adb7892f;Sampled=0;Lineage=baa0488a:0",
                    "SentTimestamp": "1710106323275",
                    "SenderId": "AROAQQXZCKJODR6OC5JA7:awslambda_165_20240310213203238",
                    "ApproximateFirstReceiveTimestamp": "1710106323276"
                },
                "messageAttributes": {
                    "RequestID": {
                        "stringValue": "44893703-7ce3-4038-87f1-ba00988ba1c5",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "String"
                    },
                    "ErrorCode": {
                        "stringValue": "200",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "Number"
                    },
                    "ErrorMessage": {
                        "stringValue": "Something went wrong",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "String"
                    },
                    "retry": {
                        "stringValue": "3",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "String"
                    }
                },
                "md5OfMessageAttributes": "6cc09da96b76ed00eb8583de71c9ca23",
                "md5OfBody": "4062d4b3c73c4a11695cff4713bd1911",
                "eventSource": "aws:sqs",
                "eventSourceARN": "arn:aws:sqs:eu-west-1:035955823196:dlq-EchoDLQ-ZhCQ49N5iRjT",
                "awsRegion": "eu-west-1"
            }
        ]
    }"#).expect("failed to parse ecrscan_event");

    let sqs_replay_event = aws_smithy_http_client::test_util::ReplayEvent::new(
        http::Request::builder()
            .body(aws_smithy_types::body::SdkBody::empty())
            .unwrap(),
        http::Response::builder()
            .status(200)
            .body(aws_smithy_types::body::SdkBody::empty())
            .unwrap(),
    );

    let s3_replay_event = aws_smithy_http_client::test_util::ReplayEvent::new(
        http::Request::builder()
            .body(aws_smithy_types::body::SdkBody::empty())
            .unwrap(),
        http::Response::builder()
            .status(500) // invooke server error
            .body(aws_smithy_types::body::SdkBody::empty())
            .unwrap(),
    );

    let sqs_replay_client =
        aws_smithy_http_client::test_util::StaticReplayClient::new(vec![sqs_replay_event]);

    let s3_relay_client =
        aws_smithy_http_client::test_util::StaticReplayClient::new(vec![s3_replay_event]);

    let sqs_client = make_client!(aws_sdk_sqs, sqs_replay_client);
    let s3_client = make_client!(aws_sdk_s3, s3_relay_client);
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());
    let config = Config::load_from_env().expect("failed to load config from env");

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let req_count = sqs_replay_client.actual_requests().count();
    assert_eq!(req_count, 1, "expected 1 request, got {}", req_count);

    sqs_replay_client.actual_requests().for_each(|x| {
        let v = std::str::from_utf8(x.body().bytes().unwrap()).unwrap();
        let got: serde_json::Value = serde_json::from_str(v).unwrap();
        let expected: serde_json::Value = serde_json::from_str(r#"{"MessageAttributes": {"LastError": {"DataType": "String", "StringValue": "dispatch failure"}, "retry": {"DataType": "String", "StringValue": "4"}}, "MessageBody": "{\"Records\": [{\"eventVersion\": \"2.0\", \"eventSource\": \"aws:s3\", \"awsRegion\": \"us-east-1\", \"eventTime\": \"1970-01-01T00:00:00.000Z\", \"eventName\": \"ObjectCreated:Put\", \"userIdentity\": {\"principalId\": \"EXAMPLE\"}, \"requestParameters\": {\"sourceIPAddress\": \"127.0.0.1\"}, \"responseElements\": {\"x-amz-request-id\": \"EXAMPLE123456789\", \"x-amz-id-2\": \"EXAMPLE123/5678abcdefghijklambdaisawesome/mnopqrstuvwxyzABCDEFGH\"}, \"s3\": {\"s3SchemaVersion\": \"1.0\", \"configurationId\": \"testConfigRule\", \"bucket\": {\"name\": \"example-bucket\", \"ownerIdentity\": {\"principalId\": \"EXAMPLE\"}, \"arn\": \"arn:aws:s3:::example-bucket\"}, \"object\": {\"key\": \"test/key\", \"size\": 1024, \"eTag\": \"0123456789abcdef0123456789abcdef\", \"sequencer\": \"0A1B2C3D4E5F678901\"}}}]}", "QueueUrl": "https://sqs.eu-west-1.amazonaws.com/035955823196/dlq-EchoDLQ-ZhCQ49N5iRjT"}"#).unwrap();
        assert_eq!(got, expected, "sdk body does not match expected");
    });
}

#[tokio::test]
async fn test_route_failed_event_to_dlq() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("SUB_NAME", Some("coralogix-serverless-repo")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("S3")),
            ("AWS_REGION", Some("eu-central-1")),
            (
                "DLQ_ARN",
                Some("arn:aws:sqs:eu-west-1:035955823196:dlq-EchoDLQ-ZhCQ49N5iRjT"),
            ),
            (
                "DLQ_URL",
                Some("https://sqs.eu-west-1.amazonaws.com/035955823196/dlq-EchoDLQ-ZhCQ49N5iRjT"),
            ),
            ("DLQ_RETRY_LIMIT", Some("4")),
            ("DLQ_S3_BUCKET", Some("some_bucket")),
        ],
        run_test_route_failed_event_to_dlq(),
    )
    .await;
}

async fn run_dlq_success_msg() {
    let evt: Combined = serde_json::from_str(r#"{
        "Records": [
            {
                "messageId": "b5156cca-4ed0-4cb7-9442-8e46ae4b3e5d",
                "receiptHandle": "AQEB6ta8ohm23aNk42lK81DX7DIjGRhxS9LVXbHV5JrRknqXQiwvEy7+vg6ugf5Fxq1wqs6IoEItfCfiy1vicHYgeyIlGfMT3WvVtt52SWxPZ+3+nw1xdD8VVg+pfDmciCo+MvlprgYCzxF6LtTo7zI3NDr3pSV80vhA1LVr7kSX2SfAJPKDhiaa15GGE4IlBKugKhIPITDkuUqyTPbIYpEp8c7SCcTOer2V/P36t2h/q2mhyc8CKPCiPgzEjrYoqN/j4jHpuBfoZwREXWG6rRvor1SWVNUEsqM+0PXOXIqn01fPq1DXVhSakgbayE0ubVZzwyo+PAgyRot5gbauGBNuZA2UVKOV1uIhZknBBKnY8tS3KXAW73gbo9HnC2QSVCLEaVJHpkeFCnYFLcKPbtzQHQ==",
                "body": "{\"Records\": [{\"eventVersion\": \"2.0\", \"eventSource\": \"aws:s3\", \"awsRegion\": \"us-east-1\", \"eventTime\": \"1970-01-01T00:00:00.000Z\", \"eventName\": \"ObjectCreated:Put\", \"userIdentity\": {\"principalId\": \"EXAMPLE\"}, \"requestParameters\": {\"sourceIPAddress\": \"127.0.0.1\"}, \"responseElements\": {\"x-amz-request-id\": \"EXAMPLE123456789\", \"x-amz-id-2\": \"EXAMPLE123/5678abcdefghijklambdaisawesome/mnopqrstuvwxyzABCDEFGH\"}, \"s3\": {\"s3SchemaVersion\": \"1.0\", \"configurationId\": \"testConfigRule\", \"bucket\": {\"name\": \"example-bucket\", \"ownerIdentity\": {\"principalId\": \"EXAMPLE\"}, \"arn\": \"arn:aws:s3:::example-bucket\"}, \"object\": {\"key\": \"test/key\", \"size\": 1024, \"eTag\": \"0123456789abcdef0123456789abcdef\", \"sequencer\": \"0A1B2C3D4E5F678901\"}}}]}",
                "attributes": {
                    "ApproximateReceiveCount": "1",
                    "AWSTraceHeader": "Root=1-65ee26d2-7c8c4bb474a1c68815406000;Parent=79bf6658adb7892f;Sampled=0;Lineage=baa0488a:0",
                    "SentTimestamp": "1710106323275",
                    "SenderId": "AROAQQXZCKJODR6OC5JA7:awslambda_165_20240310213203238",
                    "ApproximateFirstReceiveTimestamp": "1710106323276"
                },
                "messageAttributes": {
                    "RequestID": {
                        "stringValue": "44893703-7ce3-4038-87f1-ba00988ba1c5",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "String"
                    },
                    "ErrorCode": {
                        "stringValue": "200",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "Number"
                    },
                    "ErrorMessage": {
                        "stringValue": "Something went wrong",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "String"
                    },
                    "retry": {
                        "stringValue": "3",
                        "stringListValues": [],
                        "binaryListValues": [],
                        "dataType": "String"
                    }
                },
                "md5OfMessageAttributes": "6cc09da96b76ed00eb8583de71c9ca23",
                "md5OfBody": "4062d4b3c73c4a11695cff4713bd1911",
                "eventSource": "aws:sqs",
                "eventSourceARN": "arn:aws:sqs:eu-west-1:035955823196:dlq-EchoDLQ-ZhCQ49N5iRjT",
                "awsRegion": "eu-west-1"
            }
        ]
    }"#).expect("failed to parse ecrscan_event");

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let s3_client = get_mock_s3client(Some("./tests/fixtures/s3.log")).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());
    let config = Config::load_from_env().expect("failed to load config from env");

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 4);
    let log_lines = ["172.17.0.1 - - [26/Oct/2023:11:01:10 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:29:33 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:34:52 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\"",
        "172.17.0.1 - - [26/Oct/2023:11:57:06 +0000] \"GET / HTTP/1.1\" 304 0 \"-\" \"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\" \"-\""];
    for (i, log_line) in log_lines.iter().enumerate() {
        assert!(singles[0].entries[i].body == *log_line);
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_success_msg_from_dlq() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("SUB_NAME", Some("coralogix-serverless-repo")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("S3")),
            ("AWS_REGION", Some("eu-central-1")),
            (
                "DLQ_ARN",
                Some("arn:aws:sqs:eu-west-1:035955823196:dlq-EchoDLQ-ZhCQ49N5iRjT"),
            ),
            (
                "DLQ_URL",
                Some("https://sqs.eu-west-1.amazonaws.com/035955823196/dlq-EchoDLQ-ZhCQ49N5iRjT"),
            ),
            ("DLQ_RETRY_LIMIT", Some("4")),
            ("DLQ_S3_BUCKET", Some("some_bucket")),
        ],
        run_dlq_success_msg(),
    )
    .await;
}

#[macro_export]
macro_rules! make_client {
    ($sdk:ident, $relay_client:ident) => {
        $sdk::Client::from_conf(
            $sdk::Config::builder()
                .behavior_version(BehaviorVersion::latest())
                .credentials_provider($sdk::config::Credentials::new(
                    "SOMETESTKEYID",
                    "somesecretkey",
                    Some("somesessiontoken".to_string()),
                    None,
                    "",
                ))
                .region($sdk::config::Region::new("eu-central-1"))
                .http_client($relay_client.clone())
                .build(),
        )
    };
}

async fn run_test_s3_event_with_custom_metadata() {
    let s3_client =
        get_mock_s3client(Some("./tests/fixtures/s3.log")).expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let (bucket, key) = ("coralogix-serverless-repo", "coralogix-aws-shipper/s3.log");
    let evt: Combined = serde_json::from_str(s3event_string(bucket, key).as_str())
        .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 4);
    let log_lines = ["{\"client\":\"client1\",\"env\":\"prod\",\"message\":\"172.17.0.1 - - [26/Oct/2023:11:01:10 +0000] \\\"GET / HTTP/1.1\\\" 304 0 \\\"-\\\" \\\"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\\\" \\\"-\\\"\"}",
        "{\"client\":\"client1\",\"env\":\"prod\",\"message\":\"172.17.0.1 - - [26/Oct/2023:11:29:33 +0000] \\\"GET / HTTP/1.1\\\" 304 0 \\\"-\\\" \\\"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\\\" \\\"-\\\"\"}",
        "{\"client\":\"client1\",\"env\":\"prod\",\"message\":\"172.17.0.1 - - [26/Oct/2023:11:34:52 +0000] \\\"GET / HTTP/1.1\\\" 304 0 \\\"-\\\" \\\"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\\\" \\\"-\\\"\"}",
        "{\"client\":\"client1\",\"env\":\"prod\",\"message\":\"172.17.0.1 - - [26/Oct/2023:11:57:06 +0000] \\\"GET / HTTP/1.1\\\" 304 0 \\\"-\\\" \\\"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/118.0.0.0 Safari/537.36\\\" \\\"-\\\"\"}"];
    for (i, log_line) in log_lines.iter().enumerate() {
        let expected: Value = serde_json::from_str(log_line).unwrap();
        assert_eq!(singles[0].entries[i].body, expected);
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_s3_event_with_custom_metadata() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("S3")),
            ("AWS_REGION", Some("eu-central-1")),
            ("CUSTOM_METADATA", Some("client=client1,env=prod")),
        ],
        run_test_s3_event_with_custom_metadata(),
    )
    .await;
}
async fn run_csv_s3_custom_headers_event() {
    let s3_client =
        get_mock_s3client(Some("./tests/fixtures/s3csv.log")).expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let (bucket, key) = (
        "coralogix-serverless-repo",
        "coralogix-aws-shipper/s3csv.log",
    );
    let evt: Combined = serde_json::from_str(s3event_string(bucket, key).as_str())
        .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 3);
    let log_lines = ["{\"client\":1,\"text\":\"This is an info message\",\"sev\":\"INFO\",\"time\":\"2019-01-01 00:00:00\",\"zone\":\"us-east-1\"}",
        "{\"client\":2,\"text\":\"This is another info message\",\"sev\":\"INFO\",\"time\":\"2019-01-01 00:00:01\",\"zone\":\"us-east-1\"}",
        r#"{"client":3,"text":"{\"model\":\"claude\",\"tags\":\"a,b\"}","sev":"WARN, throttled","time":"2019-01-01 00:00:02","zone":"eu-west-1"}"#];

    for (i, log_line) in log_lines.iter().enumerate() {
        let expected: Value = serde_json::from_str(log_line).unwrap();
        assert_eq!(singles[0].entries[i].body, expected);
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_csv_s3_custom_headers_event() {
    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("AWS_REGION", Some("eu-central-1")),
            ("INTEGRATION_TYPE", Some("S3Csv")),
            ("CUSTOM_CSV_HEADER", Some("time,client,sev,text,zone")),
            ("STARLARK_SCRIPT", None),
        ],
        run_csv_s3_custom_headers_event(),
    )
    .await;
}

async fn run_csv_s3_event_starlark() {
    coralogix_aws_shipper::logs::transform::reset_cache().await;

    let s3_client =
        get_mock_s3client(Some("./tests/fixtures/s3csv.log")).expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let (bucket, key) = (
        "coralogix-serverless-repo",
        "coralogix-aws-shipper/s3csv.log",
    );
    let evt: Combined = serde_json::from_str(s3event_string(bucket, key).as_str())
        .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    assert_eq!(singles[0].entries.len(), 3);
    let expected = [
        serde_json::json!({"id": 1, "message": "This is an info message", "severity": "INFO", "timestamp": "2019-01-01 00:00:00", "region": "us-east-1", "source": "csv", "transformed": true}),
        serde_json::json!({"id": 2, "message": "This is another info message", "severity": "INFO", "timestamp": "2019-01-01 00:00:01", "region": "us-east-1", "source": "csv", "transformed": true}),
        serde_json::json!({"id": 3, "message": r#"{"model":"claude","tags":"a,b"}"#, "severity": "WARN, throttled", "timestamp": "2019-01-01 00:00:02", "region": "eu-west-1", "source": "csv", "transformed": true}),
    ];
    for (entry, expected) in singles[0].entries.iter().zip(expected) {
        assert_eq!(entry.body, expected);
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_csv_s3_event_starlark() {
    use base64::Engine;

    let starlark_script = std::fs::read_to_string("tests/fixtures/starlark/csv_enrich.star")
        .expect("failed to read starlark script");
    let starlark_script_base64 = base64::engine::general_purpose::STANDARD.encode(&starlark_script);

    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("S3Csv")),
            ("AWS_REGION", Some("eu-central-1")),
            ("STARLARK_SCRIPT", Some(starlark_script_base64.as_str())),
        ],
        run_csv_s3_event_starlark(),
    )
    .await;
}

async fn run_test_s3_event_starlark_unnest() {
    coralogix_aws_shipper::logs::transform::reset_cache().await;

    let s3_client = get_mock_s3client(Some("./tests/fixtures/starlark/unnest.log"))
        .expect("failed to create s3 client");
    let config = Config::load_from_env().expect("failed to load config from env");

    let (bucket, key) = (
        "coralogix-serverless-repo",
        "coralogix-aws-shipper/starlark_unnest.log",
    );
    let evt: Combined = serde_json::from_str(s3event_string(bucket, key).as_str())
        .expect("failed to parse s3_event");

    let exporter = Arc::new(FakeLogExporter::new());
    let event = LambdaEvent::new(evt, Context::default());

    let sqs_client = get_mock_sqsclient(None).unwrap();
    let ecr_client = get_mock_ecrclient(None).unwrap();
    let clients = build_test_clients(s3_client, sqs_client, ecr_client);

    coralogix_aws_shipper::logs::handler(
        &clients,
        exporter.clone(),
        &config,
        &test_sdk_config(),
        event,
    )
    .await
    .unwrap();

    let singles = exporter.take_singles();
    assert_eq!(singles.len(), 1);
    // The starlark script should unnest the logs array, so we should have 3 log entries
    // (2 from the first line, 1 from the second line)
    assert_eq!(singles[0].entries.len(), 2);

    // Verify the log entries are the unnested individual logs
    let expected_logs: Vec<Value> = vec![
        serde_json::json!({"msg": "log1", "level": "info"}),
        serde_json::json!({"msg": "log3", "level": "error"}),
    ];

    for (i, expected) in expected_logs.iter().enumerate() {
        let actual: Value = serde_json::from_str(&singles[0].entries[i].body.to_string()).unwrap();
        assert_eq!(actual, *expected, "Log entry {} did not match", i);
    }

    assert!(
        singles[0].entries[0].application_name == "integration-testing",
        "got application_name: {}",
        singles[0].entries[0].application_name
    );
    assert!(
        singles[0].entries[0].subsystem_name == "coralogix-serverless-repo",
        "got subsystem_name: {}",
        singles[0].entries[0].subsystem_name
    );
}

#[tokio::test]
async fn test_s3_event_starlark_unnest() {
    use base64::Engine;

    let starlark_script = std::fs::read_to_string("tests/fixtures/starlark/unnest_filter.star")
        .expect("failed to read starlark script");
    let starlark_script_base64 = base64::engine::general_purpose::STANDARD.encode(&starlark_script);

    temp_env::async_with_vars(
        [
            ("CORALOGIX_API_KEY", Some("1234456789X")),
            ("APP_NAME", Some("integration-testing")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("S3")),
            ("AWS_REGION", Some("eu-central-1")),
            ("STARLARK_SCRIPT", Some(starlark_script_base64.as_str())),
            ("DEBUG", Some("1")),
        ],
        run_test_s3_event_starlark_unnest(),
    )
    .await;
}

mod namespace_enrichment {
    use super::*;
    use aws_lambda_events::{cloudwatch_logs::AwsLogs, kinesis::KinesisEventRecord};
    use coralogix_aws_shipper::logs::{
        model::LogSeverity,
        process::{cloudwatch_logs, kinesis_logs, MetadataContext},
    };
    use serde_json::json;

    const INSTANCE: &str = "/aws/rds/instance/db/error";
    const CLUSTER: &str = "/aws/rds/cluster/aurora/postgresql";

    fn envelope(group: &str, message: &str) -> Value {
        json!({"owner":"123","logGroup":group,"logStream":"stream","subscriptionFilters":[],
            "messageType":"DATA_MESSAGE","logEvents":[{"id":"1","timestamp":1,"message":message}]})
    }

    async fn direct(event: Value, selected: &str, tags: bool) -> ProcessedLog {
        let mut config = Config::load_from_env().unwrap();
        config.add_metadata = selected.into();
        direct_batch(event, config, tags).await.remove(0)
    }

    async fn direct_batch(event: Value, config: Config, tags: bool) -> Vec<ProcessedLog> {
        let metadata = MetadataContext::default();
        if tags {
            metadata.insert("cw.tags".into(), Some(json!({"env":"prod"}).to_string()));
        }
        let mut logs = AwsLogs::default();
        logs.data = serde_json::from_value(event).unwrap();
        let exporter = Arc::new(FakeLogExporter::new());
        cloudwatch_logs(
            &metadata,
            logs,
            exporter.clone(),
            &config,
            &get_mock_logsclient(None).unwrap(),
            &test_sdk_config(),
        )
        .await
        .unwrap();
        let mut batches = exporter.take_singles();
        assert_eq!(batches.len(), 1);
        batches.remove(0).entries
    }

    fn vars(
        region: Option<&'static str>,
        custom: Option<&'static str>,
    ) -> [(&'static str, Option<&'static str>); 8] {
        [
            ("CORALOGIX_API_KEY", Some("test")),
            ("CORALOGIX_ENDPOINT", Some("localhost:8080")),
            ("APP_NAME", Some("app")),
            ("SUB_NAME", Some("sub")),
            ("AWS_REGION", region),
            ("SAMPLING", Some("1")),
            ("INTEGRATION_TYPE", Some("CloudWatch")),
            ("CUSTOM_METADATA", custom),
        ]
    }

    #[tokio::test]
    async fn direct_defaults_and_selected_fields_share_one_envelope() {
        temp_env::async_with_vars(vars(Some("eu-west-1"), None), async {
            for group in [INSTANCE, CLUSTER] {
                let mut event = envelope(group, r#"{"level":"ERROR","id":1}"#);
                event["logEvents"][0]["extractedFields"] = json!({"@aws.region":"us-east-2"});
                for selected in [
                    "",
                    "cw.owner",
                    "cw.log.group,cw.log.stream",
                    "cw.owner,cw.region,cw.log.group,cw.log.stream,cw.owner",
                ] {
                    let log = direct(event.clone(), selected, false).await;
                    assert_eq!(log.source_integration_type, Some("db-logs"));
                    assert_eq!(log.severity, LogSeverity::Error);
                    assert_eq!(
                        (&*log.application_name, &*log.subsystem_name),
                        ("app", "sub")
                    );
                    let mut expected = json!({
                        "cw.log.group":group, "cw.log.stream":"stream",
                        "cw.owner":"123", "cw.region":"us-east-2"
                    });
                    if selected.is_empty() {
                        expected["level"] = json!("ERROR");
                        expected["id"] = json!(1);
                    } else {
                        expected["message"] = json!({"level":"ERROR","id":1});
                    }
                    assert_eq!(log.body, expected);
                }
            }
            let plain = direct(envelope(INSTANCE, "hello"), "", true).await;
            assert_eq!(plain.body["text"], "hello");
            assert_eq!(plain.body["cw.tags"], json!({"env":"prod"}));
            assert_eq!(plain.body["cw.region"], "eu-west-1");
            let array = direct(envelope(CLUSTER, "[1,2]"), "", false).await;
            assert_eq!(array.body["message"], json!([1, 2]));
            let existing = direct(
                envelope(CLUSTER, r#"{"cw.owner":"mine","cw.tags":{"x":1}}"#),
                "",
                true,
            )
            .await;
            assert_eq!(existing.body["cw.owner"], "mine");
            assert_eq!(existing.body["cw.tags"], json!({"x":1}));
            let other = direct(envelope("/aws/lambda/a", "hello"), "cw.region", false).await;
            assert_eq!(other.source_integration_type, None);
            assert_eq!(
                other.body,
                json!({"message":"hello","cw.region":"eu-west-1"})
            );
        })
        .await;
    }

    #[tokio::test]
    async fn event_regions_survive_filtering_sampling_and_fan_out() {
        temp_env::async_with_vars(vars(Some("us-east-1"), None), async {
            let mut event = envelope(CLUSTER, "unused");
            event["logEvents"] = json!([
                {"id":"0","timestamp":0,"message":"blocked","extractedFields":{"@aws.region":"us-east-2"}},
                {"id":"1","timestamp":1,"message":"same","extractedFields":{"@aws.region":"eu-west-3"}},
                {"id":"2","timestamp":2,"message":"skipped"},
                {"id":"3","timestamp":3,"message":"same","extractedFields":{"@aws.region":"ap-south-1"}},
                {"id":"4","timestamp":4,"message":"skipped"},
                {"id":"5","timestamp":5,"message":"same","extractedFields":{"@aws.region":" "}}
            ]);
            for after in [false, true] {
                let mut config = Config::load_from_env().unwrap();
                config.starlark_script = Some("def transform(event):\n    return [event, event]\n".into());
                config.starlark_transform_after_metadata = after;
                config.blocking_pattern = "^blocked$".into();
                config.sampling = 2;
                config.sub_name = Some("{{cw.region}}".into());
                let logs = direct_batch(event.clone(), config, true).await;
                assert_eq!(logs.len(), 6);
                for (pair, region) in logs.chunks_exact(2).zip(["eu-west-3", "ap-south-1", "us-east-1"]) {
                    for log in pair {
                        assert_eq!(log.body["text"], "same");
                        assert_eq!(log.body["cw.region"], region);
                        assert_eq!(log.subsystem_name, region);
                        assert_eq!(log.body["cw.tags"], json!({"env":"prod"}));
                    }
                }
            }
        }).await;
    }

    #[tokio::test]
    async fn custom_fields_aliases_and_missing_region() {
        let env = vars(None, Some("cw.owner=custom,team=data"));
        temp_env::async_with_vars(env, async {
            let log = direct(
                envelope(CLUSTER, "hello"),
                "stream_name,loggroup_name,cw.owner",
                true,
            )
            .await;
            let expected = json!({
                "message":"hello", "cw.log.group":CLUSTER, "cw.log.stream":"stream",
                "cw.owner":"custom", "stream_name":"stream", "loggroup_name":CLUSTER,
                "team":"data", "cw.tags":{"env":"prod"}
            });
            assert_eq!(log.body, expected);
        })
        .await;
    }

    #[tokio::test]
    async fn mixed_kinesis_keeps_routing_local_through_fan_out() {
        temp_env::async_with_vars(vars(Some("eu-west-1"), None), async {
            let mut config = Config::load_from_env().unwrap();
            config.integration_type = coralogix_aws_shipper::logs::config::IntegrationType::Kinesis;
            let mut record = KinesisEventRecord::default();
            record.event_id = Some("record-1".into());
            record.kinesis.data.0 = serde_json::to_vec(&envelope(INSTANCE, "hello")).unwrap();
            let exporter = Arc::new(FakeLogExporter::new());
            config.add_metadata = "kinesis.event.id,cw.owner".into();
            kinesis_logs(
                &MetadataContext::default(),
                vec![record],
                exporter.clone(),
                &config,
                &test_sdk_config(),
            )
            .await
            .unwrap();
            assert_eq!(
                exporter.take_singles()[0].entries[0].body,
                json!({
                    "message":"hello", "cw.log.group":INSTANCE, "cw.log.stream":"stream",
                    "cw.region":"eu-west-1", "cw.owner":"123", "kinesis.event.id":"record-1"
                })
            );
            config.add_metadata.clear();
            for after in [false, true] {
                config.starlark_transform_after_metadata = after;
                config.starlark_script =
                    Some("def transform(event):\n    return [event, event]\n".into());
                let mut db = envelope(INSTANCE, r#"{"id":1}"#);
                db["logEvents"][0]["extractedFields"] = json!({"@aws.region":"us-west-2"});
                db["logEvents"].as_array_mut().unwrap().push(json!({
                    "id":"2", "timestamp":2, "message":"{}", "extractedFields":{"@aws.region":"eu-west-3"}
                }));
                let records = [
                    db,
                    json!({"cw.log.group":INSTANCE}),
                    envelope(CLUSTER, r#"{"id":2}"#),
                    envelope("/aws/lambda/x", r#"{"id":3}"#),
                ]
                .into_iter()
                .map(|value| {
                    let mut record = KinesisEventRecord::default();
                    record.kinesis.data.0 = serde_json::to_vec(&value).unwrap();
                    record
                })
                .collect();
                let exporter = Arc::new(FakeLogExporter::new());
                kinesis_logs(
                    &MetadataContext::default(),
                    records,
                    exporter.clone(),
                    &config,
                    &test_sdk_config(),
                )
                .await
                .unwrap();
                let batches = exporter.take_singles();
                assert_eq!(batches.len(), 1);
                let logs = &batches[0].entries;
                assert_eq!(logs.len(), 10);
                for (pair, region) in logs.chunks_exact(2).zip([
                    Some("us-west-2"), Some("eu-west-3"), None, Some("eu-west-1"), None
                ]) {
                    for log in pair {
                        assert_eq!(log.source_integration_type, region.map(|_| "db-logs"));
                        assert_eq!((&*log.application_name, &*log.subsystem_name), ("app", "sub"));
                        assert_eq!(log.body.get("cw.region").and_then(Value::as_str), region);
                    }
                }
                for log in &logs[4..6] {
                    assert_eq!(log.body, json!({"cw.log.group":INSTANCE}));
                    // The raw message contains the literal "/error" suffix.
                    assert_eq!(log.severity, LogSeverity::Error);
                }
                for log in &logs[8..] {
                    assert_eq!(log.body, json!({"id":3}));
                    assert_eq!(log.severity, LogSeverity::Info);
                }
            }
        })
        .await;
    }
}
