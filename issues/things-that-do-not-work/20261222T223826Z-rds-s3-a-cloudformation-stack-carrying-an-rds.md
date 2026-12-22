Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: e51b631050e826e70e07c73082a13e91c3c3e60c

# rds__s3: a CloudFormation stack carrying an RDS DB instance plus its export role, bucket and KMS key never settles, so the StartExportTask missing-bucket refusal is never reached

> _Note: this issue was identified against the code base at commit `e51b631050e826e70e07c73082a13e91c3c3e60c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CreateStack is accepted for a template containing an AWS::RDS::DBInstance alongside an AWS::IAM::Role trusting export.rds.amazonaws.com, an AWS::S3::Bucket and an AWS::KMS::Key, but the stack never reaches a terminal status, so the deploy helper polls DescribeStacks until the replay process is killed and the RDS assertion the check exists for is never evaluated.

NOTE: the open issue 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md describes the same root cause and even lists this check id among its trace ids, but the replay report bound that issue's replay key to the sibling check `rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative` only and left this check unowned. It is filed here so the failure is not lost; a fixer should consolidate it with that issue rather than treat it as a second defect.

AWS: Smithy: StartExportTask requires ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId, and models `InvalidS3BucketFault` (HTTP 400, awsQueryError code `InvalidS3BucketFault`) for a destination bucket that does not exist or cannot be written; the operation creates no export task in that case. Reaching that refusal requires CreateStack to settle: AWS answers CreateStack with a StackId and then drives the stack to a terminal status (CREATE_COMPLETE, or CREATE_FAILED/ROLLBACK_COMPLETE) and publishes its Outputs, from which the check takes the export role ARN, the KMS key ARN, the good bucket name and the DB instance identifier. Recorded behavior shows the stack settling and the subsequent StartExportTask against a non-existent bucket being refused.

Emulator: CreateStack returns, but DescribeStacks never reports a terminal status for a stack containing RDS resources. The replay ends with `Error: the check timed out: its process outlived its 60s budget and was killed` while still polling for stack completion; no stack Outputs are ever available and StartExportTask is never called, so neither the InvalidS3BucketFault refusal nor the "no export task was created" follow-up is observable.

Why: a client cannot provision any RDS resource through CloudFormation. `aws cloudformation deploy`, CDK and every stack-create-complete waiter block indefinitely on a stack that CreateStack accepted, and every dependent value (role ARN, KMS key ARN, bucket name, DB identifier passed to later calls) is unreachable, which in turn hides the whole RDS snapshot-export surface behind an un-settling stack.

Fix: the CloudFormation resource provisioning for RDS resource types (AWS::RDS::DBInstance / AWS::RDS::DBCluster and the IAM/S3/KMS resources these templates create alongside them) — the stack must be driven to a terminal status and publish its Outputs, in the CloudFormation stack-execution state rather than in StartExportTask itself.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: CreateStack returns a StackId and DescribeStacks reaches a terminal status (CREATE_COMPLETE or CREATE_FAILED/ROLLBACK_COMPLETE) publishing the stack Outputs (export role ARN, KMS key ARN, good bucket name, DB instance id); StartExportTask naming a bucket that does not exist is then refused with HTTP 400, error code `InvalidS3BucketFault`, and DescribeExportTasks shows no task created for that ExportTaskIdentifier.

Actual: `Error: the check timed out: its process outlived its 60s budget and was killed`. The stack never reports a terminal status, so no Outputs are read and StartExportTask is never invoked — the modelled InvalidS3BucketFault refusal is never produced.

## Steps to Reproduce
1. CreateStack with a template declaring an AWS::S3::Bucket, an AWS::IAM::Role whose trust policy names export.rds.amazonaws.com, an AWS::KMS::Key granting that role kms:CreateGrant/kms:DescribeKey, and an AWS::RDS::DBInstance.
2. Poll DescribeStacks for a terminal stack status — it never settles, and the caller is still polling when its budget expires.
3. (Unreached) Read the stack Outputs and call StartExportTask with S3BucketName set to a bucket that was never created; AWS refuses it with 400 InvalidS3BucketFault and creates no export task.
