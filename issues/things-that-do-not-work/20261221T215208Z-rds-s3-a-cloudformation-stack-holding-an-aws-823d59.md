Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 14b8609b99e184d3c52fd653007d61ccd9da1142

# rds__s3: a CloudFormation stack holding an AWS::RDS::DBInstance with its export role/bucket/KMS key never settles, so StartExportTask's InvalidS3BucketFault for a nonexistent bucket is never reached

> _Note: this issue was identified against the code base at commit `14b8609b99e184d3c52fd653007d61ccd9da1142`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the CloudFormation deploy that provisions the snapshot-export fixture (an S3 bucket, an IAM role trusted by export.rds.amazonaws.com, a KMS key and an AWS::RDS::DBInstance) never reaches a terminal stack status, so the check consumes its whole process budget inside the deploy and the StartExportTask refusal it exists to grade is never exercised.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19) models StartExportTask with error InvalidS3BucketFault, errorKind client, httpError 400, awsQueryError code InvalidS3BucketFault. AWS refuses an export to a bucket that does not exist synchronously with that code and the message "The S3 bucket <bucket-name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — the fixed text is everything but <bucket-name>, which is the S3BucketName value taken verbatim from the request — and creates no export task (DescribeExportTasks for that ExportTaskIdentifier returns no row). Reaching that refusal requires only that CloudFormation drive the stack's resources, including AWS::RDS::DBInstance, to a terminal status (CREATE_COMPLETE) in bounded time, as AWS does.

Emulator: the stack does not settle. The check is killed at its budget — "the check timed out: its process outlived its 60s budget and was killed" — while still inside _deploy_cfn (which itself allows 1800 s), before CreateDBSnapshot, before the nonexistent-bucket StartExportTask, and before the positive control that exports the same snapshot to the stack's own bucket. The general defect: a CloudFormation stack that contains an AWS::RDS::DBInstance alongside S3/IAM/KMS resources is left in an in-progress status indefinitely instead of being driven to a terminal one, so every RDS+CFN flow built on such a stack reaches no verdict. Consequently nothing is known about StartExportTask's status, error code or message on this path either.

Why: a client deploying an RDS resource through CloudFormation never sees its stack complete or roll back — CreateStack/DescribeStacks waits run to the client's own timeout, no Outputs become readable, and nothing downstream of the stack (snapshots, exports, rollback assertions) can run. A negative contract AWS enforces synchronously (InvalidS3BucketFault, 400) stays entirely unverified, so a caller cannot distinguish "bucket rejected" from "export accepted".

Fix: the CloudFormation stack-progression machinery for RDS resource types — the AWS::RDS::DBInstance resource provider and the stack reconciler that advances resource and stack status — must drive the resource to CREATE_COMPLETE (or to a failure plus rollback) rather than resting in an in-progress status. Secondarily, once the stack settles, StartExportTask's validation must reject a nonexistent S3BucketName synchronously with 400 InvalidS3BucketFault and AWS's message, creating no task.

This cause has been filed repeatedly for other replay keys and is still open: 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md, 20261221T021835Z-rds-s3-a-cloudformation-stack-holding-an-aws-87ae04.md, 20261221T005927Z-rds-s3-a-cloudformation-stack-declaring-an-rds.md, 20261220T212033Z-rds-s3-a-cloudformation-stack-holding-an-aws.md. None of them carries this check's replay key, so it is filed here against that key.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: the stack (AWS::S3::Bucket + AWS::IAM::Role trusted by export.rds.amazonaws.com + AWS::KMS::Key + AWS::RDS::DBInstance) reaches CREATE_COMPLETE and serves its Outputs; CreateDBSnapshot then reaches Status='available'; StartExportTask with S3BucketName=<a bucket that does not exist> is refused synchronously with HTTP 400, error code InvalidS3BucketFault and the message "The S3 bucket <nonexistent-bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed text as quoted, <nonexistent-bucket> taken from the request's S3BucketName); DescribeExportTasks for that identifier returns no task; the identical export to the stack's own bucket is accepted.
Actual: "the check timed out: its process outlived its 60s budget and was killed" — the run never leaves the CloudFormation deploy, so the stack reports no terminal status, no Outputs are read, and StartExportTask is never called. No status, error code or message was produced for the refusal at all.

## Steps to Reproduce
1. CreateStack with a template declaring AWS::S3::Bucket, AWS::IAM::Role (AssumeRolePolicyDocument trusting Service export.rds.amazonaws.com, with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on the bucket), AWS::KMS::Key, and AWS::RDS::DBInstance (Engine=postgres, DBInstanceClass=db.t3.micro, AllocatedStorage=20, BackupRetentionPeriod=0, PubliclyAccessible=false).
2. Poll DescribeStacks for a terminal StackStatus — it never arrives; the stack rests in an in-progress status.
3. Because of step 2 the remainder never runs: CreateDBSnapshot of the instance, wait for 'available', then StartExportTask(ExportTaskIdentifier=<new>, SourceArn=<snapshot ARN>, S3BucketName=<a bucket name that was never created>, IamRoleArn=<stack role>, KmsKeyId=<stack key>) and assert 400 InvalidS3BucketFault with AWS's message and no created task.
