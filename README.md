# Forward AWS Logs via Lambda Shipper

[![license](https://img.shields.io/github/license/coralogix/coralogix-aws-shipper.svg)](https://raw.githubusercontent.com/coralogix/coralogix-aws-shipper/master/LICENSE) ![publish workflow](https://github.com/coralogix/coralogix-aws-shipper/actions/workflows/publish.yaml/badge.svg) ![Dynamic TOML Badge](https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2Fcoralogix%2Fcoralogix-aws-shipper%2Fmaster%2FCargo.toml&query=%24.package.version&label=version) [![Rust Report Card](https://rust-reportcard.xuri.me/badge/github.com/coralogix/coralogix-aws-shipper)](https://rust-reportcard.xuri.me/report/github.com/coralogix/coralogix-aws-shipper) ![Static Badge](https://img.shields.io/badge/status-GA-brightgreen)

> [!WARNING]
> **Security advisory** (Priority: Low): On October 20, 2026, the private keys for 8 intermediate certificate authorities operated by eMudhra were reported compromised. This is an industry-wide issue, not specific to Coralogix. Out of an abundance of caution, update coralogix-aws-shipper to **1.4.23 or later**: update your CloudFormation/SAR stack, or set `source_code_version = "1.4.23"` in the Terraform module. 1.4.20 carries the certificate fix but predates 1.4.21, which removed a vulnerable dependency (RUSTSEC-2026-0387) reachable when using S3 multi-region access points. Coralogix endpoints and internal services do not use eMudhra or emSign certificates, and we have not identified any impact to customer data.
>
> **FedRAMP/GovCloud customers**: update to **1.4.23 or later**. Every release from 1.4.23 carries the certificate fix on a NIST-validated AWS-LC FIPS module (see [GovCloud builds](#govcloud-builds-and-the-emudhra-ca-compromise)). Releases 1.4.20 through 1.4.22 used the v4 module before NIST validated it; if you opted into one of those by setting `LambdaCodeKey` or `source_code_version`, move to 1.4.23 or later. Questions: [support.fedramp@coralogix.com](mailto:support.fedramp@coralogix.com).
>
> See the [eMudhra security advisory](https://coralogix.com/blog/coralogix-security-advisory-emudhra-certificate-update/) for full upgrade guidance and breaking-change details.
>
> If you have any questions or need help upgrading, our Support team is here to help. Reach out through in-app chat and mention "Security advisory eMudhra" and the required component.

<!-- delete -->

1. [Overview](#overview)
2. [Supported Services](#supported-services)
   - [Amazon S3, CloudTrail, VPC Flow Logs and more](#amazon-s3-cloudtrail-vpc-flow-logs-and-more)
   - [Amazon SNS/SQS](#amazon-snssqs)
   - [Amazon CloudWatch](#amazon-cloudwatch)
   - [Amazon Kinesis](#amazon-kinesis)
   - [Amazon MSK & Kafka](#amazon-msk--kafka)
   - [Amazon ECR Image Security Scan](#amazon-ecr-image-security-scan)
3. [Deployment Options](#deployment-options)
   - [Integrate using the Coralogix Platform (Recommended)](#integrate-using-the-coralogix-platform-recommended)
   - [Quick Create a CloudFormation Stack](#quick-create-a-cloudformation-stack)
   - [Deploy the AWS Serverless Application](#deploy-the-aws-serverless-application)
   - [Terraform Module](#terraform-module)
4. [Configuration Parameters](#configuration-parameters)
   - [Universal Configuration](#universal-configuration)
   - [S3, CloudTrail, VpcFlow, S3Csv and CloudFront Configuration](#s3-cloudtrail-vpcflow-s3csv-cloudfront-configuration)
   - [CloudWatch Configuration](#cloudwatch-configuration)
   - [SNS Configuration](#sns-configuration)
   - [SQS Configuration](#sqs-configuration)
   - [Kinesis Configuration](#kinesis-configuration)
   - [Kafka Configuration](#kafka-configuration)
   - [MSK Configuration](#msk-configuration)
   - [Generic Configuration (Optional)](#generic-configuration-optional)
   - [Lambda Configuration (Optional)](#lambda-configuration-optional)
   - [VPC Configuration (Optional)](#vpc-configuration-optional)
   - [Metadata](#metadata)
   - [Advanced Configuration](#advanced-configuration)
   - [DLQ](#dlq)
   - [Log Transformation (Starlark)](#log-transformation-starlark)
5. [Troubleshooting](#troubleshooting)
6. [Cloudwatch Metrics Stream via Firehose for PrivateLink (beta)](#cloudwatch-metrics-streaming-via-privatelink-beta)
7. [AWS Transaction Search Traces (beta)](#aws-transaction-search-traces-beta)
8. [Support](#support)

<!-- /delete -->

## Overview

This integration guide focuses on connecting your AWS environment to Coralogix using AWS Lambda functions. To complete this integration, you may either use the Coralogix platform UI, CloudFormation templates from AWS, AWS SAM applications, or a dedicated Terraform module from our [GitHub repository](https://github.com/coralogix/terraform-coralogix-aws/tree/master/modules/coralogix-aws-shipper).

This document details how to complete our predefined Lambda function template to simplify the integration. Your task will be to provide specific configuration parameters, based on the service that you intend to connect to. The reference list for these parameters is provided below.

> [!NOTE]
> As we improve `coralogix-aws-shipper`, we invite you to contribute, ask questions, and report issues in the repository.

## Supported services

While `coralogix-aws-shipper` manages integrations for all listed AWS products, some parameters are specific to individual products. Please refer to the [Configuration parameters](#configuration-parameters) for product-specific requirements.

### Amazon S3, CloudTrail, VPC Flow Logs and more

This integration is based on S3. Your Amazon S3 bucket can receive log files from all kinds of services, such as [CloudTrail](https://docs.aws.amazon.com/awscloudtrail/latest/userguide/cloudtrail-log-file-examples.html), [VPC Flow Logs](https://docs.aws.amazon.com/vpc/latest/userguide/flow-logs-s3.html), [Redshift](https://docs.aws.amazon.com/redshift/latest/mgmt/db-auditing.html#db-auditing-manage-log-files), [Network Firewall](https://docs.aws.amazon.com/network-firewall/latest/developerguide/logging-s3.html) or different types of load balancers ([ALB](https://docs.aws.amazon.com/elasticloadbalancing/latest/application/load-balancer-access-logs.html)/[NLB](https://docs.aws.amazon.com/elasticloadbalancing/latest/network/load-balancer-access-logs.html)/[ELB](https://docs.aws.amazon.com/elasticloadbalancing/latest/classic/access-log-collection.html)). The data is then sent to Coralogix for analysis.

You can also incorporate SNS/SQS into the pipeline to trigger the integration upon notification.

### Amazon SNS/SQS

A separate integration for SNS or SQS is available. You can receive messages directly from both services to your Coralogix subscription. You will need the ARN of the individual SNS/SQS topic.

### Amazon CloudWatch

Coralogix can be configured to receive data directly from your [CloudWatch](https://docs.aws.amazon.com/cloudwatch/) log group.

### Amazon Kinesis

Coralogix can be configured to receive data directly from your [Kinesis Stream](https://docs.aws.amazon.com/cloudwatch/).

### Amazon MSK & Kafka

Coralogix can be configured to receive data directly from your [MSK](https://docs.aws.amazon.com/msk/) or [Kafka](https://docs.aws.amazon.com/lambda/latest/dg/with-kafka.html) cluster.

### Amazon ECR image security scan

Coralogix can be configured to receive ECR [Image Scanning](https://docs.aws.amazon.com/AmazonECR/latest/userguide/image-scanning.html).

## Deployment options

**Important:** Before you begin, make sure your AWS user has the necessary permissions to create Lambda functions and IAM roles.

### Integrate using the Coralogix platform (recommended)

The fastest way to deploy your predefined Lambda function is from within the Coralogix platform. Fill out an integration form and confirm the integration from your AWS account. Product integrations can be done by navigating to **Data Flow** > **Integrations** in your Coralogix toolbar. For detailed UI instructions, please read the [Integration Packages](https://coralogix.com/docs/integration-packages/) tutorial.

### Quick Create a CloudFormation stack

You can always launch the CloudFormation stack by filling out a Quick Create template. This is done from within your AWS Management Console. Log into your AWS account and click the button below to deploy the CloudFormation stack.

[![Launch Stack](https://s3.amazonaws.com/cloudformation-examples/cloudformation-launch-stack.png)](https://console.aws.amazon.com/cloudformation/home#/stacks/create/review?stackName=coralogix-aws-shipper&templateURL=https://cgx-cloudformation-templates.s3.amazonaws.com/aws-integrations/aws-shipper-lambda/template.yaml)

If you are using AWS CLI, you can use a [CloudFormation template](https://github.com/coralogix/cloudformation-coralogix-aws/tree/master/aws-integrations/aws-shipper-lambda) from our repository.

### Deploy the AWS serverless application

Alternatively, you can use the [SAM deployment link](https://serverlessrepo.aws.amazon.com/applications/eu-central-1/597078901540/coralogix-aws-shipper). The procedure is very similar to filling out the Quick Create template.

### Terraform module

If you are using Terraform to launch your infrastructure, you can access `coralogix-aws-shipper` it via our [Terraform Module](https://github.com/coralogix/terraform-coralogix-aws/tree/master/modules/coralogix-aws-shipper). Use the parameters defined in the repository README, as they more accurately reflect the configuration process.

## Configuration parameters

This document explains the basic config options for your template. You will need these values to launch your integration. For additional optional parameters, view the [Advanced configuration](#advanced-configuration) options.

Use the tables below as a guide to configure your deployment. The configuration variables provided apply to Serverless or CloudFormation deployments. If you plan to use Terraform, the variable requirements differ slightly. Please refer to the [Terraform Module](https://github.com/coralogix/terraform-coralogix-aws/tree/master/modules/coralogix-aws-shipper) for further details.

### Universal configuration

Metrics delivery, REST log delivery, and direct Coralogix OTLP log delivery
require an existing Coralogix
[Send-Your-Data API key](https://coralogix.com/docs/send-your-data-management-api/)
and the appropriate [region](https://coralogix.com/docs/coralogix-domain/).
Collector OTLP log delivery does not use Coralogix authentication: leave
`ApiKey` empty and provide `OTLPEndpoint`.

> [!NOTE]
> Always deploy the AWS Lambda function in the same AWS region as your resource, such as the S3 bucket.

#### Log export routes

The shipper supports two `LogExportProtocol` values and three effective log
routes:

1. **Coralogix REST (default):** `coralogix_rest` preserves the existing
   direct-delivery behavior and credentials. Existing deployments remain
   backward compatible because this is the default.
1. **Direct Coralogix OTLP/gRPC:** set `otlp_grpc` and leave `OTLPEndpoint`
   empty. The shipper derives `https://ingress.<domain>:443` from the bare
   domain selected by `CoralogixRegion` or `CustomDomain` and authenticates
   with the existing Send-Your-Data API key as Bearer authorization.

`CustomDomain` must be an ASCII DNS hostname. Each label may contain letters,
digits, and internal hyphens only; schemes, ports, paths, URI userinfo, and
leading or trailing hyphens are rejected.

1. **Collector OTLP/gRPC:** set `otlp_grpc` and provide a non-empty
   `OTLPEndpoint`. The Collector endpoint takes precedence over
   `CORALOGIX_DOMAIN`; the shipper sends no Coralogix API key or authorization
   metadata on this route. This is the only route without application-layer
   authentication.

> [!IMPORTANT]
> Direct Coralogix OTLP always uses the public
> `ingress.<domain>:443` endpoint. It does not inherit `UsePrivateLink`.
> A Lambda in private-only subnets therefore needs public egress (for example,
> through NAT) or must use `OTLPEndpoint` to send through a reachable
> Collector. The templates reject direct OTLP + PrivateLink unless a Collector
> `OTLPEndpoint` is supplied.

`OTLPEndpoint` must be an `http://` or `https://` origin without a path or
query or URI userinfo. Plaintext `http://` is intended only for a private network.
`https://` validates the listener certificate against bundled WebPKI roots.
An unauthenticated Collector must remain private; attach the
Lambda to appropriate VPC subnets and security groups. See the
[Collector enrichment example](examples/otlp-grpc-collector/) for a generic
transform processor that adds `gateway.enriched=true`.

`OtlpHeaders` adds custom gRPC metadata (HTTP/2 headers) to every export on the
Collector route, for gateways that authenticate with their own header — for
example `x-api-key=value;tenant=name`. The value is semicolon-separated
`key=value` pairs: keys are lowercased and may contain `a-z`, `0-9`, `_`, `.`,
`-` only, values must be non-empty printable ASCII, and duplicates are
rejected. Keys reserved by gRPC (`grpc-*`) and binary keys (`*-bin`) are not
supported. The parameter is `NoEcho` and treated as a secret. Only the
Collector route sends these headers — the direct Coralogix routes keep their
own credentials and ignore `OtlpHeaders`. Transaction Search spans use the
same `OTLPEndpoint` route and send the same `OtlpHeaders`.

OTLP groups records by application, subsystem, and source integration type.
Multiple resources can share one size-limited request.
Structured JSON bodies retain nested arrays and objects. Because OTLP
`AnyValue` has no null variant, JSON `null` maps to the OTLP string `"null"`.
The configured Collector can perform additional gateway enrichment before
forwarding logs.

Direct Coralogix OTLP requests use gzip compression. Collector OTLP requests
are sent without compression so collectors are not required to enable gzip.

OTLP delivery is at-least-once. If any size-split request fails, or if a
successful OTLP response reports one or more rejected log records, the logical
batch fails so existing Lambda retry or DLQ handling can run. A retry may
duplicate records accepted before the failure. A response with zero rejected
records is a full success; any accompanying message is logged as a warning
without exposing its contents.

There is no automatic fallback between Collector OTLP, direct Coralogix OTLP,
and REST. To roll back, set `LogExportProtocol=coralogix_rest`, clear
`OTLPEndpoint`, restore the Coralogix REST API key and region/domain settings,
and verify REST delivery before removing Collector networking.

| Parameter                    | Description                                                                                                                                                                                                                                                                                                                        | Default Value | Required           |
|------------------------------|------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|---------------|--------------------|
| Application name             | This will also be the name of the CloudFormation stack that creates your integration. It can include letters (A–Z and a–z), numbers (0–9) and dashes (-).                                                                                                                                                                          |               | :heavy_check_mark: |
| IntegrationType              | Choose the AWS service that you wish to integrate with Coralogix. Can be one of: S3, CloudTrail, VpcFlow, CloudWatch, S3Csv, SNS, SQS, CloudFront, Kinesis, Kafka, MSK, EcrScan.                                                                                                                                                   | S3            | :heavy_check_mark: |
| LogExportProtocol            | Log delivery protocol: `coralogix_rest` or `otlp_grpc`.                                                                                                                                                                                                                                                                            | coralogix_rest | :heavy_check_mark: |
| DisableLogSeverityDetection  | Disable keyword-based log severity detection for every log integration and both REST and OTLP/gRPC delivery. When `true`, protocol-level severity is always `Info`; the original log body and any `severity` field remain unchanged. This setting does not affect metrics. | false | |
| OTLPEndpoint                 | Collector `http://` or `https://` origin for `otlp_grpc`, reachable from the Lambda VPC. Required for log-mode OTLP/gRPC when `UsePrivateLink=true`. A non-empty value selects unauthenticated Collector delivery; an empty value selects direct Coralogix OTLP.                                                                    |               |                    |
| CoralogixRegion              | Coralogix region used by metrics, REST logs, and direct Coralogix OTLP. Choose from [Custom, EU1, EU2, AP1, AP2, AP3, US1, US2, US3]. If set to Custom, specify `CustomDomain`. Ignored for Collector OTLP.                                                                                                                                | Custom        | Metrics, REST logs, direct OTLP |
| CustomDomain                 | If you choose a custom domain name for your private cluster, Coralogix will send telemetry from the specified address (e.g. custom.coralogix.com).                                                                                                                                                                                 |               |                    |
| ApplicationName              | The name of the application for which the integration is configured. [Advanced configuration](#advanced-configuration) specifies dynamic value retrieval options.                                                                                                                                                                  |               | :heavy_check_mark: |
| SubsystemName                | Specify the [name of your subsystem](https://coralogix.com/docs/application-and-subsystem-names/). For a dynamic value, refer to the Advanced configuration section. For CloudWatch, leave this field empty to use the log group name.                                                                                             |               | :heavy_check_mark: |
| ApiKey                       | Send-Your-Data [API key](https://coralogix.com/docs/send-your-data-api-key/) or AWS Secrets Manager ARN. Required for metrics, REST logs, and direct Coralogix OTLP; leave empty for Collector OTLP because that route sends no Coralogix authentication.                                                                            |               | Metrics, REST logs, direct OTLP |
| StoreAPIKeyInSecretsManager  | When `ApiKey` is used, enable this to store the key securely instead of exposing it as a Lambda environment variable. Not used for Collector OTLP.                                                                                                                                                                                   | True          | When `ApiKey` is used |
| ReservedConcurrentExecutions | The number of concurrent executions that are reserved for the function, leave empty so the Lambda will use unreserved account. concurrency.                                                                                                                                                                                         | n/a           |                    |
| LambdaAssumeRoleARN          | A role that the Lambda will assume, leave empty to use the default permissions.<br> Note that if this parameter is used, all **S3** and **ECR** API calls from the Lambda will be made with the permissions of the assumed role.                                                                                                   |               |                    |
| ExecutionRoleARN             | The ARN of a user defined role that will be used as the execution role for the Lambda function.                                                                                                                                                                                                                                     |               |                    |

> [!NOTE]
> `EcrScan` doesn't require any additional configuration.

#### Working with roles

In some cases, specialized or more refined IAM permissions are required. The AWS Shipper supports granular IAM control through two parameters:

- **LambdaAssumeRoleARN**: Specifies a role ARN, enabling the Lambda function to assume the role. The assumed role will only affect S3 and ECR API calls, as these are the only services invoked by the Lambda function at the code level.

- **ExecutionRoleARN**: Specifies the execution role for the AWS Shipper Lambda. The provided role must have basic Lambda execution permissions. Any additional permissions required for the Lambda’s operation will be automatically added during deployment.

Basic Lambda execution role permission:

```yaml
        Statement:
          - Effect: "Allow"
            Principal:
              Service: "lambda.amazonaws.com"
            Action: "sts:AssumeRole"
```

### S3, CloudTrail, VpcFlow, S3Csv, CloudFront configuration

This is the most flexible type of integration, as it is based on receiving log files to Amazon S3. First, your bucket can receive log files from all kinds of other services, such as CloudTrail, VPC Flow Logs, Redshift, Network Firewall or different types of load balancers (ALB/NLB/ELB). Once the data is in the bucket, a pre-made Lambda function will then transmit it to your Coralogix account.

> [!NOTE]
> The S3 integration supports generic data. You can ingest any generic text, JSON, and CSV data stored in your S3 bucket.

#### Maintain S3 notifications via SNS or SQS

If you don’t want to send data directly as it enters S3, you can also use SNS/SQS to maintain notifications before any data is sent from your bucket to Coralogix. For this, you need to set the `SNSTopicArn` or `SQSTopicArn` parameters.

> [!NOTE]
> All resources, such as S3 or SNS/SQS, should be provisioned already. If you are using an S3 bucket as a resource, please make sure it is clear of any Lambda triggers located in the same AWS region as your new function.
    All resources, such as S3 or SNS/SQS, should be provisioned already. If you are using an S3 bucket as a resource, please make sure it is clear of any Lambda triggers located in the same AWS region as your new function.

| Parameter      | Description                                                                                                                                                                                       | Default Value                            | Required           |
|----------------|---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|------------------------------------------|--------------------|
| S3BucketName   | Comma-separated list of names for the AWS S3 buckets that you want to monitor.                                                                                                                                   |                                          | :heavy_check_mark: |
| S3BucketKMSKeyARN | The ARN of the KMS key used to encrypt/decrypt objects in the specified S3 bucket. If provided, the Lambda policy will include permissions to decrypt using this key.  |                                          |                    |
| S3KeyPrefix    | Specify the prefix of the log path within your S3 bucket. This value is ignored if you use the `SNSTopicArn/SQSTopicArn` parameter.                                                                 | CloudTrail/VpcFlow 'AWSLogs/'            |                    |
| S3KeySuffix    | Filter for the suffix of the file path in your S3 bucket. This value is ignored if you use the `SNSTopicArn/SQSTopicArn` parameter.                                                                 | CloudTrail '.json.gz', VpcFlow '.log.gz' |                    |
| NewlinePattern | Enter a regular expression to detect a new log line for multiline logs. For example, \n(?=\d{2}-\d{2}\s\d{2}:\d{2}:\d{2}.\d{3}).                                                                         |                                          |                    |
| SNSTopicArn    | The ARN for the SNS topic that contains the SNS subscription responsible for retrieving logs from Amazon S3.                                                                                      |                                          |                    |
| SQSTopicArn    | The ARN for the SQS queue that contains the SQS subscription responsible for retrieving logs from Amazon S3.                                                                                      |                                          |                    |
| CSVDelimiter   | Specify a single character to be used as a delimiter when ingesting a CSV file with a header line. This value is applicable when the S3Csv integration type is selected, such as, "," or " ". | ,                                        |                    |

### CloudWatch configuration

Coralogix can be configured to receive data directly from your CloudWatch log group. CloudWatch logs are streamed directly to Coralogix via Lambda. This option does not use S3. You must provide the log group name as a parameter during setup.

| Parameter                      | Description                                                                                                                                                                                                                                                                                                                                           | Default Value | Required           |
|--------------------------------|-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|---------------|--------------------|
| CloudWatchLogGroupName         | Provide a comma-separated list of CloudWatch log group names to monitor. For example, (`log-group1`, `log-group2`, `log-group3`).                                                                                                                                                                                                                     |               | :heavy_check_mark: |
| CloudWatchLogGroupPrefix       | This parameter expects a string of comma-separated list, of log group prefixes. The code will use these prefixes to create permissions for the Lambda instead of creating for each log group permission it will use the prefix with a wild card to give the Lambda access for all of the log groups that start with these prefix. This parameter doesn't replace the `CloudWatchLogGroupName` parameter. For more information, refer to the Note below.  |               |                    |
| EnableLogGroupTags             | Enable fetching and including CloudWatch log group tags in log metadata. When enabled, tags are automatically fetched and stored as `cw.tags` metadata. Tags are cached with a configurable TTL to optimize API calls.                                                                                                                               | false          |                    |
| LogGroupTagsCacheTTLSeconds    | Time-to-live (in seconds) for the log group tags cache. Tags are cached to reduce API calls. Set to 0 to disable caching. Transient errors are not cached, allowing immediate retry on the next invocation.                                                                                                                                          | 300            |                    |

If your log group name is longer than 70, the Lambda function you will see the permission for that log group as: `allow-trigger-from-<the log group first 65 characters and the last 5 characters>`. This is because of length limit in AWS for permission name.

> [!NOTE]
> The `CloudWatchLogGroupName` parameter will get a list of log groups and then add them to the Lambda as triggers, each log group will also add permission to the Lambda, in some cases when there are a lot of log groups this will cause an error because the code
> tries to create too many permissions for the Lambda (AWS have a limitation for the number of permission that you can have for a Lambda), and this is why we have the CloudWatchLogGroupPrefix parameter, this parameter will add only permission to the Lambda
> using a wildcard( * ).for example, in case I have the log groups: log1,log2,log3 instead that the code will create for each of the log group permission to trigger the shipper Lambda then you can set `CloudWatchLogGroupPrefix = log`, and then it will create
> only 1 permission for all of the log groups to trigger the shipper Lambda, but you will still need to set `CloudWatchLogGroupName = log1,log2,log3`. When using this parameter, you will not be able to see the log groups as triggers for the Lambda.

If you need to add multiple log groups to the Lambda function using regex, refer to our [Lambda manager](https://github.com/coralogix/coralogix-aws-serverless/tree/master/src/lambda-manager#coralogix-lambda-manager).

### SNS configuration

To receive SNS messages directly to Coralogix, use the `SNSIntegrationTopicARN` parameter. This differs from the previous use of `SNSTopicArn`, which triggers notifications based on S3 events.

| Parameter              | Description                                                                              | Default Value | Required           |
|------------------------|------------------------------------------------------------------------------------------|---------------|--------------------|
| SNSIntegrationTopicArn | Provide the ARN of the SNS topic to which you want to subscribe for retrieving messages. |               | :heavy_check_mark: |

### SQS configuration

To receive SQS messages directly to Coralogix, use the `SQSIntegrationTopicARN` parameter. This differs from the previous use of `SQSTopicArn`, which triggers notifications based on S3 events.

| Parameter              | Description                                                                              | Default Value | Required           |
|------------------------|------------------------------------------------------------------------------------------|---------------|--------------------|
| SQSIntegrationTopicArn | Provide the ARN of the SQS queue to which you want to subscribe for retrieving messages. |               | :heavy_check_mark: |

### Kinesis configuration

We can receive direct [Kinesis](https://aws.amazon.com/kinesis/) stream data from your AWS account to Coralogix. Your Kinesis stream ARN is a required parameter in this case.

| Parameter        | Description                                                                                   | Default Value | Required           |
|------------------|-----------------------------------------------------------------------------------------------|---------------|--------------------|
| KinesisStreamArn | Provide the ARN of the Kinesis stream to which you want to subscribe for retrieving messages. |               | :heavy_check_mark: |

### Kafka configuration

| Parameter           | Description                                                                   | Default Value | Required           |
|---------------------|-------------------------------------------------------------------------------|---------------|--------------------|
| KafkaBrokers        | Comma-delimited list of Kafka brokers to establish a connection with.         |               | :heavy_check_mark: |
| KafkaTopic          | Subscribe to this Kafka topic for data consumption.                           |               | :heavy_check_mark: |
| KafkaBatchSize      | Specify the size of data batches to be read from Kafka during each retrieval. | 100           |                    |
| KafkaSecurityGroups | Comma-delimited list of Kafka security groups for secure connection setup.    |               | :heavy_check_mark: |
| KafkaSubnets        | Comma-delimited list of Kafka subnets to use when connecting to Kafka.        |               | :heavy_check_mark: |

### MSK configuration

Your Lambda function must be in a VPC that has access to the MSK cluster. You can configure your VPC via the provided [VPC configuration parameters](#vpc-configuration-optional).

| Parameter  | Description                                           | Default Value | Required           |
|------------|-------------------------------------------------------|---------------|--------------------|
| MSKBrokers | Comma-delimited list of MSK brokers to connect to.    |               | :heavy_check_mark: |
| KafkaTopic | Comma separated list of Kafka topics to Subscribe to. |               | :heavy_check_mark: |

### Generic configuration (optional)

These parameters are optional and allow you to receive notification emails, exclude specific logs, or control the message sending rate

| Parameter         | Description                                                                                                                                                                                                | Default Value | Required           |
|-------------------|------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|---------------|--------------------|
| NotificationEmail | A failure notification will be sent to this email. address.                                                                                                                                                 |               |                    |
| SnsKmsKeyArn      | Optional KMS key ARN (not an alias) to encrypt the Lambda failure-notification SNS topic. Leave empty for no encryption. The key policy must allow `sns.amazonaws.com` and the Lambda execution role to use `kms:Decrypt` and `kms:GenerateDataKey*`. |               |                    |
| BlockingPattern   | Enter a regular expression to identify lines excluded from being sent to Coralogix. For example, use `MainActivity.java:\d{3}` to match log lines with `MainActivity` followed by exactly three digits.    |               |                    |
| LogStreamFilter   | Regular expression to filter CloudWatch log events by log stream name. Only events from matching streams are shipped to Coralogix. Example: `^develop/` to ship only develop branch logs from Amplify. |               |                    |
| SamplingRate      | Send messages at a specific rate, such as 1 out of every N logs. For example, if your value is 10, a message will be sent for every 10th log.                                                              | 1             | :heavy_check_mark: |
| AddMetadata       | Add AWS event metadata to the log message. Comma-separated values are expected. Options for S3 are `bucket_name`,`key_name`. For CloudWatch, use `cw.log.group`, `cw.log.stream`, `cw.owner`, or `cw.region`. For Kafka/MSK, use `topic_name` |               |                    |
| CustomMetadata    | Add custom metadata to the log message. Comma-separated values are expected. Options are key1=value1,key2=value2                                                                                                |               |                    |

#### Log Stream Filtering Example

AWS Amplify Hosting (SSR/WEB_COMPUTE) writes all branch logs to a **single CloudWatch log group** (`/aws/amplify/<app-id>`), with each branch writing to its own log stream using the naming pattern `<branch-name>/<instance-id>`.

To ship `develop` branch logs to your **Stage** Coralogix environment and `main` branch logs to your **Prod** environment, deploy two shipper stacks pointing to the same log group but with different filters:

| Stack | LogStreamFilter | Coralogix Environment |
|-------|-----------------|------------------------|
| Stage | `^develop/`     | Stage                  |
| Prod  | `^main/`        | Prod                   |

This avoids duplicated ingestion - each shipper only processes events from matching streams before sending to Coralogix.

### Lambda configuration (optional)

These are the default presets for Lambda. Read [Troubleshooting](#troubleshooting) for more information on changing these defaults.

| Parameter             | Description                                                                                                   | Default Value   | Required           |
|-----------------------|---------------------------------------------------------------------------------------------------------------|-----------------|--------------------|
| FunctionMemorySize    | Specify the memory size for the Lambda function in megabytes.                                                 | 1024            | :heavy_check_mark: |
| FunctionTimeout       | Set a timeout for the Lambda function in seconds.                                                             | 300             | :heavy_check_mark: |
| LogLevel              | Specify the log level for the Lambda function, choosing from the following options: INFO, WARN, ERROR, DEBUG. | WARN            | :heavy_check_mark: |
| LambdaLogRetention    | Set the CloudWatch log retention period (in days) for logs generated by the Lambda function.                  | 5               | :heavy_check_mark: |
| FunctionRunTime       | Select the runtime type for the Lambda. Only `provided.al2023` is supported.                                              | provided.al2023 | :heavy_check_mark: |
| FunctionArchitectures | Define the Lambda function architectures. Allowed values are `arm64` or `x86_64`.                                    | arm64           | :heavy_check_mark: |

> [!IMPORTANT]
> Starting with v1.4.12, `provided.al2` is no longer supported. Existing stacks
> configured with `FunctionRunTime=provided.al2` must change the parameter to
> `provided.al2023` when upgrading. Release artifacts are built for Amazon
> Linux 2023 and are not compatible with the Amazon Linux 2 runtime.

### VPC configuration (optional)

Use the following options if you need to configure a private link with Coralogix.

| Parameter             | Description                                                                    | Default Value | Required           |
|-----------------------|--------------------------------------------------------------------------------|---------------|--------------------|
| LambdaSubnetID        | Specify the ID of the subnet where the integration is to be deployed.         |               | :heavy_check_mark: |
| LambdaSecurityGroupID | Specify the ID of the Security Group where the integration is to be deployed. |               | :heavy_check_mark: |
| UsePrivateLink        | Set this to `true` to use AWS PrivateLink.                         | false         | :heavy_check_mark: |

### Metadata

The metadata features described below are only available in `coralogix-aws-shipper v1.1.0` and later.

The `AddMetadata` parameter allows you to add metadata to the log message. The metadata is added to the log message as a JSON object. The metadata is specific to the integration type. For example, for S3, the metadata is `s3.object.key` and `s3.bucket`. For CloudWatch, the metadata is `cw.log.group` and `cw.log.stream`. See table below for full list.

| Integration Type | Metadata Key             | Description                           |
|------------------|--------------------------|---------------------------------------|
| S3               | s3.bucket                | The name of the S3 bucket             |
| S3               | s3.object.key            | The key/path of the S3 object         |
| CloudWatch       | cw.log.group             | The name of the CloudWatch log group  |
| CloudWatch       | cw.log.stream            | The name of the CloudWatch log stream |
| CloudWatch       | cw.owner                 | The AWS account ID that owns the log group |
| CloudWatch       | cw.region                | The region of the log source, or the Lambda region when the source region is unavailable |
| Kafka            | kafka.topic              | The name of the Kafka topic           |
| MSK              | kafka.topic              | The name of the Kafka topic           |
| Kinesis          | kinesis.event.id         | The Kinesis event ID                  |
| Kinesis          | kinesis.event.name       | The Kinesis event name                |
| kinesis          | kinesis.event.source     | The Kinesis event source              |
| kinesis          | kinesis.event.source_arn | The Kinesis event source ARN          |
| Sqs              | sqs.event.source         | The SQS event source/queue            |
| Sqs              | sqs.event.id             | The SQS event ID                      |
| Ecr              | ecr.scan.id              | The ECR scan ID                       |
| Ecr              | ecr.scan.source          | The ECR scan source                   |

Except for the automatic RDS and Aurora fields described below, select the fields you need with `AddMetadata`. For example, use `s3.object.key,s3.bucket` for S3. A CloudWatch subscription delivered through Kinesis can include fields from both sources.

#### Automatic metadata for RDS and Aurora (Database Monitoring)

For CloudWatch log groups starting with `/aws/rds/`, the shipper automatically adds `cw.log.group`, `cw.log.stream`, and `cw.owner`. It also adds `cw.region` when available. This also applies to subscriptions delivered through Kinesis.

The shipper tags each matching log as `db-logs`. REST Singles sets the `cxSourceIntegrationType` field on each entry. OTLP sets the `cx.source.integration.type` resource attribute.

> [!WARNING]
> **Upgrading can change the structure of RDS and Aurora logs.** Enrichment is on by default even when `AddMetadata` is empty. A parser that previously read plain text directly from the log body now needs to read the `text` field. Before upgrading, test parsing rules and post-metadata Starlark scripts that depend on the previous structure.

| Log body | Before upgrading | After upgrading |
| --- | --- | --- |
| JSON object | Fields at the root | The same fields plus metadata at the root |
| Plain text or JSON string | The string itself | The string under `text`, with metadata at the root |
| Other JSON (array, number, boolean, `null`) | The value itself | The value under `message`, with metadata at the root |
| Any log already wrapped by `AddMetadata` or `CustomMetadata` | The original log under `message`, with metadata at the root | The same structure, with the automatic fields added at the root |

If the log already contains a root field with the same name as an automatic field, the shipper keeps the log's value. A field you also request through `AddMetadata` appears only once. `AddMetadata` still accepts the legacy aliases `loggroup_name` and `stream_name`.

For `cw.region`, the shipper reads `@aws.region` from each CloudWatch log event's `extractedFields` and falls back to the Lambda function's `AWS_REGION`. If neither is available, it omits `cw.region`.

In centralized cross-region delivery, the Lambda region can differ from the source region. Enable [system field emission](https://docs.aws.amazon.com/AmazonCloudWatchLogs/latest/APIReference/API_PutSubscriptionFilter.html#CWL-PutSubscriptionFilter-request-emitSystemFields) for `@aws.region` on the subscription.

#### Dynamic subsystem or application name

As of `v1.1.0`, you can use dynamic values for the application and subsystem name parameters based on the internal metadata defined above.

To do this, use the following syntax:

```text
{{ metadata.key | r'regex' }}
```

For example, if you want to use the bucket name as the subsystem name, set the `SubsystemName` parameter to:

```text
{{ s3.bucket }}
```

If you want to use the log group name as the application name, set the `ApplicationName` parameter to:

```text
{{ cw.log.group }}
```

To extract only a specific portion of the metadata value, you can utilize a regular expression. For example, if there is `s3.object.key` value in the `AWSLogs/112322232/ELB1/elb.log` and we want to extract the last part as the subsystem name, we would set the `SubsystemName` parameter to:

```text
{{ s3.object.key | r'AWSLogs\/.+\/(.*)$' }}
```

This would result in a SubsystemName value of `elb.log` as this is the part of the regex that is captured by the group `(.*)`.

If you want to use a json key value as the application name, you would set the `ApplicationName` parameter to:

```text
{{ $.eventSource }}
```

Assume the log is a CloudTrail log and the eventSource is `s3.amazonaws.com` then the application name will be `s3.amazonaws.com`.

> [!IMPORTANT]
> The regex must be a valid regex pattern.
> The regex must define a capture group for part of the string that you want to use as the value.
> The metadata key must exist in the list defined above and be a part of the integration type that is deployed.
> Dynamic values are only supported for the `ApplicationName` and `SubsystemName` parameters, the `CustomMetadata` parameter is not supported.

#### Fallback Behavior

The dynamic metadata system follows predictable fallback rules:

**Template Values (e.g., `{{ cw.log.group | r'...' }}`):**

- If the metadata key exists and regex matches → uses the captured group
- If the metadata key exists but regex fails → uses the raw metadata value
- If the metadata key doesn't exist → uses defaults (`unknown-application`/`unknown-subsystem`)

**Non-Template Values (e.g., `"MyStaticApp"`):**

- Always uses the exact configured value, regardless of available metadata

### Advanced configuration

#### AWS PrivateLink

If you want to bypass using the public internet, you can use AWS PrivateLink to facilitate secure connections between your VPCs and AWS. This option is available under the [VPC Configuration](#vpc-configuration-optional) tab. To turn it on, either unselect the **Use Private Link** checkbox in the Coralogix UI or set the parameter to `true`. For additional instructions on AWS PrivateLink, please [follow our dedicated tutorial](https://coralogix.com/docs/coralogix-amazon-web-services-aws-privatelink-endpoints/).

#### Dynamic values

> [!NOTE]
> The following method for using dynamic values will change to the method defined above in `coralogix-aws-shipper v1.1.0` and later. This approach will no longer be supported. Please check the new method in the [Metadata](#metadata) section.

If you wish to use dynamic values for the Application and Subsystem Name parameters, consider the following:

- **JSON support**. To reference dynamic values from the log, use `$.my_log.field`. For the CloudTrail source, use `$.eventSource`.

- **S3 folder**. Use the following tag: `{{s3_key.value}}` where the value is the folder level. For example, if the file path that triggers the event is `AWSLogs/112322232/ELB1/elb.log` or `AWSLogs/112322232/ELB2/elb.log` and you want ELB1 and ELB2 to be the subsystem, your `subsystemName` should be `{{s3_key.3}}`.

- **S3Csv Custom Headers**. Add Environment Variable `CUSTOM_CSV_HEADER` with the key names. This must be with the same delimiter as the CSV archive. For example, if the CSV file delimiter is ";", then your environment varialble should be `CUSTOM_CSV_HEADER = name;country;age`.

### DLQ

A Dead Letter Queue (DLQ) is a queue where messages are sent if they cannot be processed by the Lambda function. This is useful for debugging and monitoring.

The DLQ workflow for the Coralogix AWS Shipper is as follows:

![DLQ Workflow](./static/dlq-workflow.png)

To enable the DLQ, provide the following parameters.

| Parameter     | Description                                                                   | Default Value | Required           |
|---------------|-------------------------------------------------------------------------------|---------------|--------------------|
| EnableDLQ     | Enable the Dead Letter Queue for the Lambda function.                         | false         | :heavy_check_mark: |
| DLQS3Bucket   | An S3 bucket used to store all failure events that have exhausted retries.    |               | :heavy_check_mark: |
| DLQRetryLimit | The number of times a failed event should be retried before being saved in S3. | 3             | :heavy_check_mark: |
| DLQRetryDelay | The delay in seconds between retries of failed events.                         | 900           | :heavy_check_mark: |

> [!NOTE]
> In the template we use `arn:aws:s3:::*` for the S3 integration because of CF limitation. It is not an option to loop through the s3 bucket and specify permissions to each one. After the Lambda is created you can manually change the permissions to only allow
> access to your S3 buckets.

## Log Transformation (Starlark)

The Coralogix AWS Shipper supports custom log transformation using [Starlark](https://github.com/bazelbuild/starlark) scripts. Starlark is a Python-like configuration language that allows you to:

- **Unnest** JSON arrays into individual log entries
- **Filter** logs based on custom conditions  
- **Transform** log structure before sending to Coralogix
- **Enrich** logs with additional fields

### Starlark Language Reference

Starlark is a Python-like configuration language. For the complete language specification including all data types, operators, built-in functions, and methods, see the official documentation:

- [Starlark Language Specification](https://github.com/bazelbuild/starlark/blob/master/spec.md)

**Quick reference for log transformation scripts:**

- **Data types:** `None`, `bool`, `int`, `float`, `string`, `list`, `dict`, `tuple`
- **String methods:** `split()`, `strip()`, `lower()`, `upper()`, `replace()`, `startswith()`, `endswith()`, `find()`, `format()`
- **List methods:** `append()`, `extend()`, `insert()`, `pop()`, `remove()`, `clear()`
- **Dict methods:** `get()`, `keys()`, `values()`, `items()`, `pop()`, `update()`, `clear()`
- **Built-in functions:** `len()`, `str()`, `int()`, `float()`, `bool()`, `list()`, `dict()`, `type()`, `range()`, `enumerate()`, `zip()`, `sorted()`, `reversed()`, `min()`, `max()`, `any()`, `all()`, `hasattr()`, `getattr()`

### Configuration

The `StarlarkScript` parameter automatically detects the source type based on the value provided:

| Value Format | Detection | Example |
|--------------|-----------|---------|
| Starts with `s3://` | S3 bucket path | `s3://my-bucket/scripts/transform.star` |
| Starts with `http://` or `https://` | HTTP/HTTPS URL | `https://raw.githubusercontent.com/user/repo/transform.star` |
| Single line, base64 characters | Base64-encoded script | `ZGVmIHRyYW5zZm9ybShldmVudCk6CiAgICByZXR1cm4gW2V2ZW50XQ==` |
| Multi-line with code keywords | Raw Starlark script | `def transform(event):\n    return [event]` |

The system automatically detects which type you're using, so you only need to set the `StarlarkScript` parameter.

### Writing a Transform Script

Your script must define a `transform(event)` function that:

- Takes a single `event` argument (a parsed JSON object or string)
- Returns a **list** of events (can be empty, single, or multiple)

### Understanding the Event Format

By default, the `event` passed to `transform(event)` is the **raw log content** — there is no wrapper or envelope added by the shipper. If the log string is valid JSON, `event` is a Starlark dict (object); otherwise it is a plain string.

The `StarlarkTransformAfterMetadata` parameter controls the transformation stage:

| Value | Processing order |
|-------|------------------|
| `false` (default) | Raw log → Starlark transform → metadata attachment → export |
| `true` | Raw log → metadata attachment → Starlark transform → export |

The default is backward compatible with existing deployments and scripts.

When `StarlarkTransformAfterMetadata` is `true`, the script receives the body that would otherwise be exported. It includes the automatic RDS and Aurora fields, plus any metadata configured through `AddMetadata`, `CustomMetadata`, or enabled CloudWatch log group tags. Internal metadata that was not selected is not exposed.

When metadata is attached through `AddMetadata` or `CustomMetadata`, the existing output envelope places the original log under `event["message"]` and metadata at the root:

```json
{
  "message": {"level": "INFO", "msg": "hello"},
  "kinesis.event.source_arn": "arn:aws:kinesis:us-east-1:123456789012:stream/example"
}
```

The post-metadata script may modify or remove any of these fields; metadata is not attached again afterward. Automatic severity and the timestamp are determined before this final body transformation, and every result a script returns inherits them from its source log. Application and subsystem names are also resolved first, from the raw log. A name that reads a body field (a `{{ $.path }}` template or a plain path such as `app`) is then read again from each result, and the new value is used only where the field's value changed: it differs from the same path in the enriched body the script received. Missing, unchanged or non-scalar values keep the earlier name, a literal name stays as it is, and a script can set a field such as `cx_application_name` for routing without affecting configurations that do not.

Example:

```python
def transform(event):
    # When no metadata is configured (no AddMetadata/CustomMetadata/log-group
    # tags), the script receives the raw log itself — a plain string for
    # non-JSON logs, which has no dict methods — so guard on the type first.
    if type(event) == "dict":
        # The "kinesis.event.source_arn" key exists only when the trigger is
        # Kinesis and that field is selected in AddMetadata, so pop with a
        # default.
        source_arn = event.pop("kinesis.event.source_arn", None)
        if source_arn != None:
            event["source_arn"] = source_arn
        if "message" in event and type(event["message"]) == "dict":
            event["message"]["metadata_was_available"] = True
    return [event]
```

Note: when enabled CloudWatch log-group tags are the **only** metadata, the body follows the pre-existing tags-only shape instead of the envelope above: a JSON-object log gets `cw.tags` merged at its root, a plain-text log is wrapped as `{"text": <log>, "cw.tags": {...}}`, and other JSON values are wrapped as `{"message": <log>, "cw.tags": {...}}`. With no metadata at all, the script simply receives the raw log itself (string or dict).

The structure of `event` depends on the source that triggered the Lambda:

| Source | What `event` Contains | Typical Type |
|--------|----------------------|--------------|
| **CloudWatch Logs** | The `message` field from each log event | String or dict (depends on what your application logged) |
| **Kinesis (CloudWatch subscription)** | Same as CloudWatch — the `message` field per log event | String or dict |
| **Kinesis (raw)** | The decoded (and decompressed, if gzip) payload | String or dict |
| **S3 (default)** | Each line of the file, split by the `NewlinePattern` | String or dict |
| **S3 (CloudTrail)** | Each individual record from the CloudTrail `Records` array | Dict (CloudTrail event object) |
| **S3 (VPC Flow Logs)** | Each flow log row, parsed into JSON using the flow log header as keys | Dict (e.g., `{"srcaddr": "10.0.0.1", "dstaddr": "10.0.0.2", "action": "ACCEPT", ...}`) |
| **S3 (CSV / CloudFront)** | Each CSV row, parsed into JSON using the header row (or `CUSTOM_CSV_HEADER`) as keys | Dict |
| **SQS** | The raw SQS message body | String or dict |
| **SNS** | The raw SNS message body | String or dict |
| **Kafka** | The message value (base64-decoded if needed) | String or dict |

**If your logs are JSON**, `event` is a dict and you can access fields directly:

```python
def transform(event):
    # event is {"level": "INFO", "msg": "hello"}
    if event["level"] == "DEBUG":
        return []
    return [event]
```

**If your logs are plain text** (e.g., syslog, unstructured output), `event` is a string:

```python
def transform(event):
    # event is "Feb 11 12:00:00 myhost sshd[1234]: Accepted publickey"
    if "sshd" in event:
        return [{"original": event, "service": "sshd"}]
    return [event]
```

**If your logs contain embedded JSON** inside a string field, use `parse_json`:

```python
def transform(event):
    # event is {"message": "{\"user\": \"alice\", \"action\": \"login\"}"}
    inner = parse_json(event["message"])
    return [inner]
```

> [!TIP]
> To inspect the exact shape of your events, use `print(event)` in your script and set the `LogLevel` parameter to `DEBUG`. The event will appear in CloudWatch Logs for the Lambda function.

#### Example: Simple passthrough

```python
def transform(event):
    return [event]
```

#### Example: Unnest a JSON array

If your logs arrive as batched JSON with a nested array:

```json
{"logs": [{"msg": "log1"}, {"msg": "log2"}, {"msg": "log3"}]}
```

Use this script to unnest them into individual log entries:

```python
def transform(event):
    if "logs" in event and type(event["logs"]) == "list":
        return event["logs"]
    return [event]
```

#### Example: Filter out debug logs

```python
def transform(event):
    if event.get("level") == "DEBUG":
        return []  # Filter out debug logs
    return [event]
```

#### Example: Enrich logs with metadata

```python
def transform(event):
    event["processed"] = True
    event["source"] = "aws-shipper"
    return [event]
```

### Built-in Functions

The following helper functions are available in your Starlark scripts:

| Function                             | Description                                                  |
|--------------------------------------|--------------------------------------------------------------|
| `parse_json(str)`                    | Parse a JSON string into a Starlark value                    |
| `to_json(value)`                     | Convert a Starlark value to a JSON string                    |
| `re_match(pattern, str)`             | Return `True` if `str` matches the regex `pattern`           |
| `re_sub(pattern, replacement, str)`  | Replace all matches of `pattern` in `str` with `replacement` |

`re_match` and `re_sub` use the Rust [`regex`](https://docs.rs/regex/latest/regex/) crate (not PCRE). Lookahead, lookbehind, and backreferences are not supported. In `re_sub`, capture groups can be referenced in the replacement string with `$1`, `$2`, and so on (`$$` for a literal `$`).

#### Example: Redact sensitive values with regex

```python
def transform(event):
    msg = event.get("message", "")
    if re_match(r"password=\S+", msg):
        event["message"] = re_sub(r"password=\S+", "password=***", msg)
    return [event]
```

### Using S3 for Script Storage

When the `StarlarkScript` value starts with `s3://`, the Lambda function automatically fetches the script from S3. The CloudFormation template automatically adds the necessary permissions when `StarlarkScript` is set.

```yaml
StarlarkScript: s3://my-config-bucket/starlark/transform.star
```

### Using HTTP/HTTPS URLs

You can host your script on any HTTP/HTTPS endpoint:

```yaml
StarlarkScript: https://raw.githubusercontent.com/myorg/scripts/main/transform.star
```

### Using Base64 Encoding

For complex multi-line scripts that are difficult to embed as parameters, use Base64 encoding. The system automatically detects base64-encoded strings:

```bash
# Encode your script (works on macOS and Linux)
cat transform.star | base64

# The shipper handles both wrapped and unwrapped base64 output
# Use the output as the StarlarkScript parameter
StarlarkScript: ZGVmIHRyYW5zZm9ybShldmVudCk6CiAgICByZXR1cm4gW2V2ZW50XQ==
```

> [!NOTE]
> If no Starlark script is configured, logs pass through unchanged.

## Cloudwatch metrics streaming via PrivateLink (beta)

As of version `v1.3.0`, the Coralogix AWS Shipper supports streaming **Cloudwatch metrics to Coralogix via Firehose over a PrivateLink**.

This workflow is designed for scenarios where you need to stream metrics from a CloudWatch metrics stream to Coralogix via a PrivateLink endpoint.

### Why to use this workflow?

AWS Firehose does not support PrivateLink endpoints as a destination because Firehose cannot be connected to a VPC, which is required to reach a PrivateLink endpoint. To overcome this limitation, the Coralogix AWS Shipper acts as a transform function. It is attached to a Firehose instance that receives metrics from the CloudWatch metrics stream and forwards them to Coralogix over a PrivateLink.

### When to use this workflow

This workflow is designed to bypass the limitations of using Firehose with the Coralogix PrivateLink endpoint. If PrivateLink is not required, we recommend using the default [Firehose CloudWatch metrics stream integration](https://coralogix.com/docs/integrations/aws/amazon-data-firehose/aws-cloudwatch-metric-streams-with-amazon-data-firehose/).

### How does it work?

![Cloudwatch stream via PrivateLink Workflow](./static/cloudwatch-metrics-pl-workflow.png)

To enable CloudWatch metrics streaming via Firehose (PrivateLink), you must provide the necessary parameters listed below.

| Parameter                   | Description                                                                                                                                                                                                                                                                                                                        | Default Value | Required           |
|-----------------------------|------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|---------------|--------------------|
| TelemetryMode               | Specify the telemetry collection modes, supported values (`metrics`, `logs`). Note that this value must be set to `metrics` for the Cloudwatch metric stream workflow.                                                                                                                                                              | logs          | :heavy_check_mark: |
| ApiKey                      | The Send-Your-Data [API key](https://coralogix.com/docs/send-your-data-api-key/) validates your authenticity. This value can be a direct Coralogix API Key or an AWS Secret Manager ARN containing the API key.<br>*Note that the parameter expects the API key in plain text or stored in secret manager.*                          |               | :heavy_check_mark: |
| ApplicationName             | The name of the application for which the integration is configured. [Advanced configuration](#advanced-configuration) specifies dynamic value retrieval options.                                                                                                                                                                  |               | :heavy_check_mark: |
| SubsystemName               | Specify the [name of your subsystem](https://coralogix.com/docs/application-and-subsystem-names/). For a dynamic value, refer to the Advanced Configuration section. For CloudWatch, leave this field empty to use the log group name.                                                                                             |               | :heavy_check_mark: |
| CoralogixRegion             | Your data source should be in the same region as the integration stack. You may choose from one of [the default Coralogix regions](https://coralogix.com/docs/coralogix-domain/): [Custom, EU1, EU2, AP1, AP2, AP3, US1, US2, US3]. If this value is set to Custom, specify the custom domain to use via the `CustomDomain` parameter. | Custom        | :heavy_check_mark: |
| S3BucketName                | The S3 bucket that will be used to store records that have failed processing                                                                                                                                                                                                                                                        |               | :heavy_check_mark: |
| LambdaSubnetID              | Specify the ID of the subnet for the integration deployment.                                                                                                                                                                                                                                                             |               | :heavy_check_mark: |
| LambdaSecurityGroupID       | Specify the ID of the Security Group wfor the integration deployment.                                                                                                                                                                                                                                                     |               | :heavy_check_mark: |
| StoreAPIKeyInSecretsManager | Enable this to store your API Key securely. Otherwise, it will remain exposed in plain text as an environment variable in the Lambda function console.                                                                                                                                                                             | True          |                    |
| MetricsFilter               | The filter for the metrics to include in the stream that will get created, should be valid json that contains the keys `Namespace` and `MetricNames`, for example: `[{"Namespace": "AWS/EC2", "MetricNames": ["CPUUtilization", "NetworkOut"]},{"Namespace": "AWS/S3", "MetricNames": ["BucketSizeBytes"]}]`. Can't use this parameter with `ExcludeMetricsFilters` parameter.   |        n/a       |                    |
| ExcludeMetricsFilters     | The filter for the metrics to exclude from the stream that will get created, should be valid json that contains the keys `Namespace` and `MetricNames`, for example: `[{"Namespace": "AWS/EC2", "MetricNames": ["CPUUtilization", "NetworkOut"]}]`. Can't use this parameter with `MetricsFilter` parameter.   |        n/a       |                    |
| MetricsTagEnrichmentEnabled | When `TelemetryMode` is `metrics`, resolve AWS resource tags via the **Resource Groups Tagging API** and attach them to streamed metric datapoints (YACE-compatible namespace map and associator). When `true`, the stack adds the required IAM statements. Set `false` to disable lookups (for example if the Lambda cannot reach the tagging API from its VPC). | `true` |                    |
| MetricsContinueOnResourceFailure | When `TelemetryMode` is `metrics`, if `true`, tagging or resource-discovery errors cause the function to **skip AWS tags** for affected namespaces and still ship metrics. If `false`, the invocation **fails** instead (no Coralogix delivery for that batch). | `true` |                    |
| MetricsFileCacheEnabled | When `TelemetryMode` is `metrics`, persist a per-namespace cache of discovered resources under `MetricsFileCachePath` on the Lambda filesystem between invocations to reduce `GetResources` traffic. | `true` |                    |
| MetricsFileCachePath | Directory used for the metrics resource cache files (typically Lambda ephemeral storage, e.g. `/tmp`). | `/tmp` |                    |
| MetricsFileCacheExpiration | Maximum age of cache files before they are refreshed. Human-readable duration (e.g. `1h`, `30m`); same style as Go `ParseDuration` for familiarity. | `1h` |                    |
| BatchMetrics | When `TelemetryMode` is `metrics`, set to `true` to batch OpenTelemetry metric messages from a single Firehose payload into one aggregated request to Coralogix (`BATCH_METRICS` env). When `false`, behavior matches the previous per-message pattern. | `false` |                    |
| MetricsBatchMaxSize | Maximum size in **MB** of the aggregated encoded protobuf batch when `BatchMetrics` is `true` (maps to `METRICS_BATCH_MAX_SIZE`). | `4` |                    |

**Static labels on metrics:** The **`CustomMetadata`** parameter applies when `TelemetryMode=metrics` as well as for logs: comma-separated `key=value` pairs are added as labels on transformed metric datapoints. Only the **first** `=` in each pair separates key from value, so values may contain `=`.

**VPC / PrivateLink:** With tag enrichment enabled, the Lambda must reach `tagging.amazonaws.com` (NAT gateway, interface VPC endpoint, or equivalent). See [AWS PrivateLink](https://coralogix.com/docs/integrations/aws/aws-privatelink/aws-privatelink/) and the [firehose-metrics-private-link example](examples/firehose-metrics-private-link/).

#### Batching (optional)

- **`BatchMetrics`** stack parameter (sets **`BATCH_METRICS`** env): When enabled (`true`), the Lambda batches all OpenTelemetry metric messages contained in a single Firehose event into one aggregated `ExportMetricsServiceRequest` and sends a single POST request to `POST /v1/metrics`. This reduces network overhead versus sending one request per message. Default: disabled.
  - Works only with `TELEMETRY_MODE=metrics`.
  - Note: Larger events can produce larger single requests; ensure they fit within your network and service limits.
- **`METRICS_BATCH_MAX_SIZE`** (from **`MetricsBatchMaxSize`** parameter): Maximum size in megabytes for the aggregated encoded protobuf payload before it is flushed and sent. Default: `4`. Applies only when batching is enabled. If a single transformed message exceeds this size, it is sent by itself.

#### Failing on rejected requests (optional)

- **`METRICS_FAIL_ON_SEND_ERROR`** env (no stack parameter): When `true`, a non-2xx response from `POST /v1/metrics` fails the invocation, so Firehose retries the batch and, once its retry duration is exhausted, writes it to the S3 `processing-failed` prefix. Default: `false`, the response status is only logged.

## AWS Transaction Search traces (beta)

As of version `v1.4.15`, the shipper can forward **AWS CloudWatch Transaction Search
spans as traces**. This gives trace coverage for AWS-managed services that cannot be
instrumented directly — Step Functions, API Gateway, AppSync — with no application
code changes.

### How does it work?

When [Transaction Search](https://docs.aws.amazon.com/xray/latest/devguide/transaction-search.html)
is enabled, X-Ray writes every span to the `aws/spans` CloudWatch log group. The
shipper subscribes to that log group like any other CloudWatch integration, converts
the records to OTLP spans, and sends them to Coralogix over OTLP/gRPC.

Delivery uses the existing CloudWatch Logs subscription trigger, so no extra plumbing
is needed: set `TelemetryMode=traces`, `IntegrationType=CloudWatch` and
`CloudWatchLogGroupName=aws/spans`.

### Prerequisites

1. **Enable Transaction Search** in the X-Ray console (*Traces → Transaction Search*),
   or via `aws xray update-trace-segment-destination --destination CloudWatchLogs`.
   This creates the `aws/spans` log group.
2. **Enable X-Ray tracing on the services you want traced** (for example
   `tracingConfiguration.enabled = true` on a Step Functions state machine). Spans only
   appear for services that are actively traced.
3. Deploy the shipper in the **same region** as the `aws/spans` log group.

### Configuration

| Parameter              | Description                                                                                                                                  | Default Value | Required           |
|------------------------|----------------------------------------------------------------------------------------------------------------------------------------------|---------------|--------------------|
| TelemetryMode          | Set to `traces` to forward Transaction Search spans. Supported values: `logs`, `metrics`, `traces`.                                          | logs          | :heavy_check_mark: |
| IntegrationType        | Must be `CloudWatch`.                                                                                                                        | S3            | :heavy_check_mark: |
| CloudWatchLogGroupName | Must be exactly `aws/spans`. The template rejects any other value in this mode.                                                              |               | :heavy_check_mark: |
| ApiKey                 | Send-Your-Data [API key](https://coralogix.com/docs/send-your-data-api-key/) or AWS Secrets Manager ARN. Not used on the Collector route.     |               | Direct delivery    |
| CoralogixRegion        | Coralogix region, or `Custom` with `CustomDomain`. Used to resolve `ingress.<domain>` for direct delivery; ignored when `OTLPEndpoint` is set. | Custom        | Direct delivery    |
| OTLPEndpoint           | Collector `http://` or `https://` origin, reachable from the Lambda VPC. Set this to route traces through a Collector instead of directly to Coralogix. Required when `UsePrivateLink=true`. Must be an absolute origin with no userinfo, path or query — validated at startup. |               | PrivateLink        |
| ApplicationName        | Application name applied to the spans.                                                                                                       |               | :heavy_check_mark: |
| SubsystemName          | Subsystem name applied to the spans. Leave empty to use the log group name the spans arrived from (`aws/spans`).                              |               |                    |

Traces always travel over OTLP/gRPC, so `LogExportProtocol` does not apply. There are
two routes, selected by `OTLPEndpoint`, mirroring the OTLP log path:

- **Direct to Coralogix** (`OTLPEndpoint` empty) — the endpoint is resolved as
  `https://ingress.<domain>:443` from `CoralogixRegion`/`CustomDomain`.
- **Via a Collector** (`OTLPEndpoint` set) — spans go to that origin instead, which is
  what makes traces work from a Lambda in a private subnet. This route is
  **unauthenticated**: no Coralogix API key is sent, so a shared or third-party
  Collector never receives your credentials. Configure Coralogix authentication on the
  Collector itself.

> [!IMPORTANT]
> `TelemetryMode=traces` handles **only** the `aws/spans` log group. To ship regular
> CloudWatch logs as well, deploy a second stack with `TelemetryMode=logs`.
>
> `UsePrivateLink=true` requires an `OTLPEndpoint`. Direct delivery resolves the public
> `ingress.<domain>`, which a Lambda confined to a private subnet cannot reach, so the
> template rejects that combination — the same rule the OTLP log path uses.
>
> An `ApiKey` is required for direct delivery only.
>
> Only the `aws/spans` CloudWatch trigger is supported. The SQS and SNS ARN parameters
> must be left at their defaults — those triggers would otherwise deliver events the
> traces handler cannot read.
>
> `EnableDLQ=true` is **not supported** in traces mode and the template rejects it. The
> dead-letter queue is mapped back to the Lambda as an event source, so replays arrive
> as SQS events, which the traces handler does not read. Export failures instead rely on
> the CloudWatch Logs subscription's own asynchronous retries.

### Known limitation: `service.name` on child spans

AWS records `service.name` only on the **root** span of a trace. Child spans arrive
with no service name and no resource identifier of any kind — their
`aws.local.service` attribute is the constant `"UnknownService"`.

Those spans are forwarded **unnamed** rather than given a substituted value, because a
placeholder would be indistinguishable from a real service and would corrupt the
service map.

The practical effect: traces render correctly — parent/child structure, timings, errors
and stacktraces are all intact — but service-level views (service map, per-service APM
metrics) are incomplete.

This cannot be resolved in the Lambda. Borrowing the name from the root of the same
trace was tried and measured on live traffic: CloudWatch batches a root with its first
child and not the rest, so it named a minority of children and left **every** trace
split across two services, making per-service metrics cover an arbitrary subset and
identical executions disagree. Naming therefore depends only on the record in hand,
which is reproducible. Resolving a child's owner needs the whole trace, which a Lambda
never has. The issue has been raised with AWS, who track it as an internal feature
request.

## AWS GovCloud (US)

The Coralogix AWS Shipper runs in **AWS GovCloud (US)** partitions (`us-gov-east-1`, `us-gov-west-1`) using the dedicated `template-govcloud.yaml`. GovCloud deployments enable **FIPS mode** by default: the Lambda is configured with `AWS_USE_FIPS_ENDPOINT=true` (routing all SDK calls to FIPS service endpoints) and `ENABLE_AWS_FIPS=true` (switching the AWS SDK HTTP client to the AWS-LC FIPS TLS provider).

> [!NOTE]
> FIPS is enabled at runtime via environment variables. To opt out, remove `AWS_USE_FIPS_ENDPOINT` and `ENABLE_AWS_FIPS` from `template-govcloud.yaml` before deployment. Releases after 1.5.2 use the AWS-LC FIPS **v4** module, validated as NIST certificate #5596, in the same build as commercial. 1.4.23 through 1.5.2 use a GovCloud-only build on the v3 module (certificates #5314 and #5298).

### GovCloud builds and the eMudhra CA compromise

`template-govcloud.yaml` deploys the release set in its `Release` mapping (`Release.Shipper.Version`). Every release from 1.4.23 fixes the eMudhra CA compromise (CVE-2026-111943) on a NIST-validated AWS-LC FIPS module:

| Version | Certificate fix | FIPS module |
| --- | --- | --- |
| after 1.5.2 | yes | v4, validated (#5596), same build as commercial |
| 1.4.23 to 1.5.2 | yes | v3, validated (#5314, #5298), GovCloud-only build |
| 1.4.20 to 1.4.22 | yes | v4, not yet validated when released |
| 1.4.19 and earlier | no | v3, validated (#5314, #5298) |

NIST certificate #5596 covers AWS-LC FIPS 4.0.0; later 4.x releases are accepted as its update stream under FedRAMP. If you pinned 1.4.20, 1.4.21 or 1.4.22 to take the certificate fix, move to 1.4.23 or later. Clear `LambdaCodeKey` (CloudFormation) or `source_code_version` (Terraform) to follow the template's default again.

### Deployment artifacts

The shipper Lambda and the GovCloud custom resource load their code from S3 in the
same GovCloud region. By default, `template-govcloud.yaml` uses the Coralogix
distribution bucket `coralogix-public-artifacts-<region>` and the versioned artifacts of
the release set in its `Release` mapping:

| Artifact | Key |
| --- | --- |
| Shipper Lambda (arm64) | `coralogix-aws-shipper-arm64-<version>.zip` |
| Shipper Lambda (x86_64) | `coralogix-aws-shipper-x86-64-<version>.zip` |
| GovCloud custom resource | `coralogix-aws-shipper-custom-resource-govcloud-<version>.zip` |

The distribution buckets hold every release from 1.4.23 on. Artifacts are written once
and never change. Each one has a `<key>.sha256` checksum file next to it, so a download
can be verified with `sha256sum -c`. Downloads need no AWS credentials; the buckets don't
allow listing, so you need the exact key.

```bash
REGION="us-gov-west-1"   # or us-gov-east-1
VERSION="<release>"     # Release.Shipper.Version in template-govcloud.yaml
KEY="coralogix-aws-shipper-arm64-${VERSION}.zip"
URL="https://coralogix-public-artifacts-${REGION}.s3.${REGION}.amazonaws.com/${KEY}"

curl -fsSLO "${URL}"
curl -fsSLO "${URL}.sha256"
sha256sum -c "${KEY}.sha256"
```

Releases before 1.4.23 are not in the distribution buckets; see the
[table above](#govcloud-builds-and-the-emudhra-ca-compromise) for why to move off them.

To load the code from your own bucket instead, set `LambdaCodeBucket` and
`CustomResourceCodeBucket` (see [Using your own bucket](#using-your-own-bucket)).

#### Moving to the distribution buckets

Earlier versions of `template-govcloud.yaml` loaded the code from
`coralogix-serverless-repo-<region>` and deployed 1.5.0. When you update a stack with
this template:

- **Default settings:** both functions move to the template's release from the distribution bucket.
  Nothing else to do.
- **Your own bucket** (`LambdaCodeBucket` / `CustomResourceCodeBucket`) **without
  explicit keys:** the template now selects the keys of its release, so your bucket must contain
  them. Copy them there first (see [Using your own bucket](#using-your-own-bucket)), or
  set `LambdaCodeKey` and `CustomResourceCodeKey` to the version you already have.
- **Explicit keys for a release before 1.4.23, without your own bucket:** those keys
  aren't in the distribution bucket, so the update fails. Upgrade to 1.4.23 or later
  (clear the keys to follow the template's default), or set `LambdaCodeBucket` and
  `CustomResourceCodeBucket` to `coralogix-serverless-repo-<region>`, which still holds
  the older releases.
- **Explicit keys for 1.4.23 or later:** they're in the distribution bucket; nothing to do.

### Terraform deployment

The Coralogix Terraform module used in commercial regions,
[`terraform-coralogix-aws`](https://github.com/coralogix/terraform-coralogix-aws/tree/master/modules/coralogix-aws-shipper),
also deploys in GovCloud. Set `govcloud_deployment = true` to enable FIPS on the Lambda
(`ENABLE_AWS_FIPS` and `AWS_USE_FIPS_ENDPOINT`). From module v4.18.0, the Lambda code is
loaded from the distribution bucket `coralogix-public-artifacts-<region>` unless
`custom_s3_bucket` is set, in which case the module copies it there from the
distribution bucket. Leave `source_code_version` empty to deploy the release this
template deploys, or pin 1.4.23 or later; an older pin fails at plan.

### CloudFormation deployment

Minimal example using the Coralogix-hosted artifacts (adjust parameters for your
integration):

```bash
# Release to deploy — https://github.com/coralogix/coralogix-aws-shipper/tags
VERSION="<release>"
GOVCLOUD_REGION="us-gov-west-1"

git clone --depth 1 --branch "${VERSION}" https://github.com/coralogix/coralogix-aws-shipper.git
cd coralogix-aws-shipper

aws cloudformation deploy \
  --template-file template-govcloud.yaml \
  --stack-name coralogix-shipper \
  --region "${GOVCLOUD_REGION}" \
  --capabilities CAPABILITY_IAM CAPABILITY_NAMED_IAM \
  --parameter-overrides \
    CustomDomain="YOUR_CORALOGIX_DOMAIN" \
    ApiKey="YOUR_API_KEY_OR_SECRET_ARN" \
    ApplicationName="your-app" \
    IntegrationType="S3" \
    S3BucketName="your-log-bucket"
```

Use the template from the release tag you deploy: it selects that release's artifacts.
Change `IntegrationType` and add the parameters required for that integration (refer to
[Configuration parameters](#configuration-parameters)).

#### Prerequisites

- AWS CLI configured for **GovCloud** (`aws-us-gov`) with the correct region (e.g. `us-gov-west-1` or `us-gov-east-1`).
- For metrics, REST logs, or direct Coralogix OTLP: Coralogix ingress domain
  (`CustomDomain`, e.g. `cx….coralogix.com`) and **API key** (or Secrets
  Manager ARN). For Collector OTLP, use `OTLPEndpoint` and leave `ApiKey`
  empty.
- Integration parameters ready (e.g. `IntegrationType`, `S3BucketName`, SNS/SQS ARNs, CloudWatch log groups) for your use case.

### Using your own bucket

To keep the artifacts in an S3 bucket you own (in the same GovCloud region as the
stack), copy them there under the same keys and point the template at the bucket.

1. Download the shipper Lambda and the GovCloud custom resource for your release and
   architecture, and verify them. Take them from a GovCloud bucket, not a commercial one: 1.4.23 through 1.5.2 have
   a GovCloud-only build on the NIST-validated AWS-LC FIPS v3 module.

   ```bash
   # Release to download — https://github.com/coralogix/coralogix-aws-shipper/tags
   VERSION="<release>"
   ARCH="arm64"   # or x86-64
   SOURCE_REGION="us-gov-west-1"   # or us-gov-east-1
   SRC="https://coralogix-public-artifacts-${SOURCE_REGION}.s3.${SOURCE_REGION}.amazonaws.com"
   KEY="coralogix-aws-shipper-${ARCH}-${VERSION}.zip"
   CR_KEY="coralogix-aws-shipper-custom-resource-govcloud-${VERSION}.zip"

   for k in "${KEY}" "${CR_KEY}"; do
     curl -fsSLO "${SRC}/${k}"
     curl -fsSLO "${SRC}/${k}.sha256"
     sha256sum -c "${k}.sha256"
   done
   ```

   The distribution buckets hold 1.4.23 onward.

2. Upload both to your GovCloud bucket:

   ```bash
   GOVCLOUD_BUCKET="your-govcloud-artifacts-bucket"
   GOVCLOUD_REGION="us-gov-west-1"

   aws s3 cp "${KEY}" "s3://${GOVCLOUD_BUCKET}/${KEY}" --region "${GOVCLOUD_REGION}"
   aws s3 cp "${CR_KEY}" "s3://${GOVCLOUD_BUCKET}/${CR_KEY}" --region "${GOVCLOUD_REGION}"
   ```

3. Deploy as in [CloudFormation deployment](#cloudformation-deployment), adding:

   ```bash
       LambdaCodeBucket="${GOVCLOUD_BUCKET}" \
       CustomResourceCodeBucket="${GOVCLOUD_BUCKET}" \
       FunctionArchitectures="arm64" \
   ```

   Set `FunctionArchitectures="x86_64"` if you downloaded the x86-64 package. To use
   different object keys, also set `LambdaCodeKey` and `CustomResourceCodeKey`.

### Permissions boundary

If your account requires a permissions boundary on new IAM roles, set
`PermissionsBoundaryArn` to the ARN of that managed policy. `template-govcloud.yaml`
then sets it on every role the stack creates. Leave it empty (the default) for no
boundary. The boundary must still allow what the shipper and its custom resource
need, such as reading the API key secret and creating the CloudWatch subscription.

### Verify the deployment

- The CloudFormation stack reaches **CREATE_COMPLETE** or **UPDATE_COMPLETE**.
- Confirm the shipper Lambda and `{stack-name}-custom-resource` use the expected S3 bucket and keys.
- Confirm the shipper Lambda has `AWS_USE_FIPS_ENDPOINT=true` and `ENABLE_AWS_FIPS=true` set.
- On cold start the Lambda log group `/aws/lambda/<stack-name>` should contain `AWS FIPS mode enabled for SDK HTTP client`.
- If something fails, check the custom resource log group `/aws/lambda/<stack-name>-custom-resource` and the main shipper Lambda’s log group.

## Troubleshooting

### Parameter max value

If you tried to deploy the integration and received the `length is greater than 4094` error, you can upload the value of the parameter to an S3 bucket as txt. Then, pass the file URL as the parameter value (this option is available for `KafkaTopic` and `CloudWatchLogGroupName` parameters).

### Timeout errors

If you receive the `Task timed out after` message, increase the Lambda timeout value. You can do this from the AWS Lambda function settings under **Configuration** > **General Configuration**.

### Not enough memory

If you receive the `Task out of memory` message, increase the Lambda maximum צemory value. You can do this from the AWS Lambda function settings under **Configuration** > **General Configuration**.

### Verbose logs

To add more verbosity to your function logs, set the `RUST_LOG` parameter to `DEBUG`.

### Trigger failed on deployment

If the deployment fails while assigning the trigger, ensure that no notifications are enabled for the S3 bucket. For CloudWatch, note that the maximum number of notifications per Log Group is 2.

> [!WARNING]
> Don't forget to revert it to `WARN` after troubleshooting.

### Changing defaults

Set the `MAX_ELAPSED_TIME` variable for the default change (default = 250). The `BATCHES_MAX_SIZE` (in MB) defines the maximum batch size before sending data to Coralogix. This value is limited by the maximum payload accepted by the Coralogix endpoint (default = 4). The `BATCHES_MAX_CONCURRENCY` sets the maximum number of concurrent batches that can be sent.

## Support

**Need help?**

Our world-class customer success team is available 24/7 to walk you through your setup and answer any questions that may come up.

Contact us **via our in-app chat** or by emailing [support@coralogix.com](mailto:support@coralogix.com).
