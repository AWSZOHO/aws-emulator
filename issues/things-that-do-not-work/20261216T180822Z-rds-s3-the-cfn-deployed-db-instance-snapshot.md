Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 9b96871596662865eaed576e10decae326292b35

# rds__s3: the CFN-deployed DB-instance + snapshot + StartExportTask chain never settles, so StartExportTask's InvalidS3BucketFault refusal for a nonexistent bucket is never produced

> _Note: this issue was identified against the code base at commit `9b96871596662865eaed576e10decae326292b35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the provisioning chain this negative check needs — a CloudFormation stack holding a bucket, an export IAM role, a KMS key and an AWS::RDS::DBInstance, then a manual DB snapshot driven to `available` — never settles, so the StartExportTask refusal it exists to grade is never reached. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: Smithy (com.amazonaws.rds#AmazonRDSv19) binds StartExportTask with required ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId, and models InvalidS3BucketFault as a client error with HTTP 400 and awsQueryError code `InvalidS3BucketFault`. AWS refuses an export whose S3BucketName names a bucket that does not exist SYNCHRONOUSLY with that code and the message "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." — the two sentences are fixed text and the only variable part is the bucket name taken verbatim from the request's S3BucketName. The refused call creates nothing: DescribeExportTasks for that ExportTaskIdentifier reports no task at all. The identical export (same snapshot ARN, same IamRoleArn, same KmsKeyId) pointed at a bucket that DOES exist is accepted and leaves STARTING without reaching FAILED. Reaching that refusal also requires the chain before it to settle: CreateStack reaches CREATE_COMPLETE, and CreateDBSnapshot's manual snapshot leaves `creating` for `available` and publishes DBSnapshotArn.

Emulator: no verdict at all. The replay records only `Error: the check timed out: its process outlived its 60s budget and was killed` — no HTTP status, no error code and no message was produced for StartExportTask, because the check never got that far. Hypothesis: either the stack never reaches CREATE_COMPLETE or the manual snapshot never leaves `creating`, so one of the two polls ahead of the export spins until the budget expires. The divergence is the absence of any answer on the whole path.

Why: a client that branches on `InvalidS3BucketFault` to report "that destination bucket does not exist in this Region" never reaches that branch. More broadly, provisioning an RDS instance from CloudFormation and taking a manual snapshot — the ordinary setup for any export workflow — never completes, so nothing downstream of it (export, cancel, status poll) is usable at all.

Fix: the cloudformation AWS::RDS::DBInstance provisioning path and the rds crate's CreateDBSnapshot/DescribeDBSnapshots state machine, which must drive a manual snapshot from `creating` to `available` with a DBSnapshotArn; and the StartExportTask handler's destination-bucket validation, which must raise the 400 InvalidS3BucketFault with the fixed sentence above before any export task is recorded.

Relation to open issues: 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md and 20261216T141729Z-rds-s3-startexporttask-against-a-bucket-the-export--r4.md own OTHER export checks in this service and 20261215T210221Z-rds-s3-the-cfn-deployed-aurora-cluster-addroletodbcluster.md covers the Aurora role-association chain; none carries this check's replay key (the report marks it neither ALREADY FILED nor OWNED), so it is filed here.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 3088/3434 passed (89.9%); 290 mismatched, 56 errored. The check appears under the report's `### rds__s3` heading with no ALREADY FILED and no OWNED by marker.

[mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected: (a) CreateStack with GoodBucket (AWS::S3::Bucket), ExportRole (AWS::IAM::Role trusting export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on the bucket), ExportKmsKey (AWS::KMS::Key granting the role kms:CreateGrant/kms:DescribeKey) and DbInstance (AWS::RDS::DBInstance, postgres, db.t3.micro, 20 GiB) reaches CREATE_COMPLETE; (b) CreateDBSnapshot's manual snapshot reaches Status 'available' and publishes DBSnapshotArn; (c) StartExportTask with S3BucketName set to a bucket that was never created is refused synchronously with HTTP 400, code 'InvalidS3BucketFault' and message 'The S3 bucket <nonexistent bucket name from the request> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.'; (d) DescribeExportTasks for that ExportTaskIdentifier returns no task; (e) the same export against the stack's real bucket is accepted and leaves STARTING without reaching FAILED.

Actual: nothing was graded — the process was killed at the 60 s budget before any of (a)-(e) was observed. The bucket, role, snapshot and task identifiers are per-run values; the requirements are the CREATE_COMPLETE stack, the 'available' snapshot, the 400/InvalidS3BucketFault code with the fixed two-sentence message carrying the request's bucket name, the absence of a task after the refusal, and the accepted positive control.

## Steps to Reproduce
1. CreateStack (Capabilities CAPABILITY_IAM, CAPABILITY_NAMED_IAM) with Parameters RoleName, GoodBucketName, DbInstanceId and MasterUserPassword, containing: GoodBucket (AWS::S3::Bucket, BucketName = GoodBucketName), ExportRole (AWS::IAM::Role trusting export.rds.amazonaws.com, inline policy granting s3:PutObject*, s3:GetObject*, s3:ListBucket, s3:DeleteObject*, s3:GetBucketLocation on the bucket and its objects), ExportKmsKey (AWS::KMS::Key whose policy allows the root principal kms:* and the export role kms:CreateGrant/kms:DescribeKey), and DbInstance (AWS::RDS::DBInstance, Engine postgres, db.t3.micro, AllocatedStorage 20, BackupRetentionPeriod 0, PubliclyAccessible false). Poll DescribeStacks to CREATE_COMPLETE and read the Outputs.
2. CreateDBSnapshot a manual snapshot of the instance and poll DescribeDBSnapshots until Status is 'available'; take DBSnapshotArn.
3. StartExportTask with SourceArn = that snapshot ARN, IamRoleArn = the stack's export role, KmsKeyId = the stack's key ARN and S3BucketName = a bucket name that was never created. Expect HTTP 400 with code 'InvalidS3BucketFault' and message 'The S3 bucket <that bucket name> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.' (KMSKeyNotAccessibleFault may be retried briefly while grants propagate, but must not be the final answer).
4. DescribeExportTasks for that ExportTaskIdentifier: expect no task.
5. StartExportTask again with the same snapshot/role/key but S3BucketName = the stack's real bucket: expect acceptance, then poll DescribeExportTasks until the Status leaves STARTING and assert it is not FAILED.
6. Against the emulator the check never reaches step 3 and is killed at its 60 s budget.
7. Re-replay: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
