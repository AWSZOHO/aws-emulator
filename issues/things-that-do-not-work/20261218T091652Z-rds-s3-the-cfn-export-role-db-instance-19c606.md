Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 9247e7ce8dec90ba88ddb777007659c9dd14b74e

# rds__s3: the CFN export-role + DB-instance + snapshot chain never settles, so StartExportTask's InvalidS3BucketFault for a nonexistent bucket is never reached

> _Note: this issue was identified against the code base at commit `9247e7ce8dec90ba88ddb777007659c9dd14b74e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
ONE net-new root cause, grounded in one failing behavioral check of simparity-behavioral-aws-v1 reported under the `### rds__s3` heading. The check is blocked by no unimplemented scaffold stub and the replay reports it OWNED by no open issue.

Cause 1 of 1: the provisioning chain this negative check needs — a CloudFormation stack carrying an S3 bucket, an export IAM role and an RDS DB instance, then a manual snapshot, then StartExportTask — never settles, so the synchronous refusal of an export to a nonexistent bucket and its positive control are never graded. The check's process is killed at its 60 s budget while polling.

AWS: Smithy (com.amazonaws.rds#AmazonRDSv19, awsQuery). StartExportTask requires ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId, returns the ExportTask shape (Status, PercentProgress, FailureCause, TaskStartTime, ...) and models DBSnapshotNotFoundFault (404), DBClusterSnapshotNotFoundFault (404), DBClusterNotFoundFault (404), ExportTaskAlreadyExistsFault (400), IamRoleMissingPermissionsFault (400), IamRoleNotFoundFault (404), InvalidExportOnlyFault (400), InvalidExportSourceStateFault (400), InvalidS3BucketFault (client, HTTP 400, awsQueryError InvalidS3BucketFault) and KMSKeyNotAccessibleFault (400). DescribeExportTasks models ExportTaskNotFoundFault (404) and is paginated on Marker/ExportTasks. Recorded behavior for the rest: a stack of bucket + role + DB instance reaches CREATE_COMPLETE; CreateDBSnapshot leaves 'creating' and reaches 'available' with a DBSnapshotArn; StartExportTask against a bucket that does not exist is refused synchronously with HTTP 400, Error.Code `InvalidS3BucketFault` and the message `The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.` — fixed text with <bucket> taken verbatim from the request's S3BucketName — and creates no export task (DescribeExportTasks on that identifier answers ExportTaskNotFound); the identical export aimed at a real bucket is accepted and its task leaves STARTING without reaching FAILED. Each of these settles in bounded time.

Emulator: the replay reports exactly 'the check timed out: its process outlived its 60s budget and was killed'. Every wait in the check is condition-bounded (CFN stack to a terminal status, snapshot out of 'creating', export task out of STARTING) with no fixed sleeps, so the kill means one stage never converged and no assertion was graded — neither the refusal's code, nor its message, nor the effect-absent read, nor the positive control. Hypothesis: the stack never reaches a terminal status, or the manual snapshot never leaves 'creating', or the accepted export task never leaves STARTING.

Why: a client that provisions an export destination by CloudFormation and then exports a snapshot gets no answer at all — it cannot tell a typo'd bucket (which AWS refuses in the same call) from a hang, and the control path that should produce objects in S3 never progresses, so nothing built on RDS snapshot export to S3 can run against this emulator.

Fix: the RDS snapshot-export provisioning and task state machine — the CloudFormation resource handlers for the stack's AWS::S3::Bucket / AWS::IAM::Role / AWS::RDS::DBInstance reaching a terminal stack status, the DB-snapshot lifecycle advancing 'creating'→'available', and the StartExportTask handler's synchronous bucket validation plus the ExportTask status progression read back by DescribeExportTasks.

Related open issues that do NOT cover this check (none carries its replay key): 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md, 20261216T180822Z-rds-s3-the-cfn-deployed-db-instance-snapshot.md, 20261217T020504Z-rds-s3-the-cfn-deployed-export-role-db.md, 20261217T061836Z-rds-s3-the-cfn-export-role-db-instance.md, 20261217T200726Z-rds-s3-the-cfn-export-role-db-instance-464b89.md and 20261216T025920Z-rds-s3-an-rds-snapshot-export-task-is.md (which records the opposite symptom — a task already COMPLETE on its first read — so a fix must produce a real progression, not an instant completion).

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative (killed at its 60 s budget, no assertion reached).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 721/842 passed (85.6%), 100 mismatched, 21 errored, bootstrap_signal false. rds__s3: 125/136 passed, 11 failed (the other ten are reported OWNED by open issues; this one is not).

[mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
  Error: the check timed out: its process outlived its 60s budget and was killed

EXPECTED (AWS): CreateStack(bucket + export role + DB instance) reaches CREATE_COMPLETE within its 300 s poll; CreateDBSnapshot reaches Status 'available' and yields DBSnapshotArn; StartExportTask(ExportTaskIdentifier=<bad>, SourceArn=<snapshot arn>, S3BucketName=<nonexistent bucket>, IamRoleArn=<role>, KmsKeyId=<key>) is refused synchronously with HTTP 400, Error.Code 'InvalidS3BucketFault' and Error.Message 'The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.' (fixed text; <bucket> is the request's S3BucketName); DescribeExportTasks(ExportTaskIdentifier=<bad>) then shows no task; the identical export against the stack's real bucket is accepted and leaves STARTING without FAILED.
ACTUAL (emulator): the process was killed at the 60 s budget while still polling, so none of the above was graded. The check's waits are purely condition-bounded (_poll_until on stack status, snapshot status and task status, with 5-15 s intervals and no fixed sleep), so the kill reflects non-convergence rather than the check's own pacing.

Model grounding — smithy_query query="operation" operation="StartExportTask,DescribeExportTasks" on services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json: StartExportTask's required members and its ten modelled errors including InvalidS3BucketFault (client, httpError 400, awsQueryError code InvalidS3BucketFault); DescribeExportTasks paginated on Marker/ExportTasks with ExportTaskNotFoundFault (404).

## Steps to Reproduce
1. git_clone, build and boot the emulator from this checkout, then replay simparity-behavioral-aws-v1 (or the single check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative).
2. CreateStack with CAPABILITY_NAMED_IAM for a template containing an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket, and an AWS::RDS::DBInstance; poll DescribeStacks until a terminal CREATE_COMPLETE/CREATE_FAILED/ROLLBACK_* status and record whether it ever arrives.
3. CreateDBSnapshot on the stack's instance and poll DescribeDBSnapshots until Status leaves 'creating'; record whether it reaches 'available'.
4. StartExportTask(ExportTaskIdentifier=<bad>, SourceArn=<snapshot arn>, S3BucketName=<a bucket name that does not exist>, IamRoleArn=<role arn>, KmsKeyId=<key arn>). Expect HTTP 400, Error.Code 'InvalidS3BucketFault' and the message above; then DescribeExportTasks(ExportTaskIdentifier=<bad>) must show no task.
5. Repeat step 4 against the stack's real bucket with a fresh identifier: it must be accepted, and DescribeExportTasks must show the task leaving STARTING without FAILED.
6. Re-replay rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative and confirm it completes within its budget and passes.
