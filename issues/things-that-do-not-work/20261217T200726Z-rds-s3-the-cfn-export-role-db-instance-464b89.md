Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: c8aa0afeccbacfb0689e52a807c29fe35abb127d

# rds__s3: the CFN export-role + DB-instance + snapshot chain never settles, so StartExportTask's missing-bucket refusal is never reached

> _Note: this issue was identified against the code base at commit `c8aa0afeccbacfb0689e52a807c29fe35abb127d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the provisioning chain this scenario needs (a CloudFormation stack holding the export bucket, export role and KMS key plus a DB instance, then a manual snapshot) never settles, so the check is killed at its process budget before it ever calls StartExportTask — the InvalidS3BucketFault refusal for a bucket that does not exist, and the accepted control export to the stack's real bucket, are never graded. Failing check id: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

AWS: Smithy (com.amazonaws.rds) — StartExportTask takes required ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId and models InvalidS3BucketFault (client error, HTTP 400, awsQueryError code InvalidS3BucketFault) among its errors; an export to a bucket that does not exist is refused with that fault and creates no task, while an export to an existing, granted bucket is accepted and leaves STARTING. Reaching either requires the prerequisites AWS does settle: Smithy (com.amazonaws.cloudformation) StackStatus converges to a terminal member (CREATE_COMPLETE here), CreateDBInstance's instance becomes available, and CreateDBSnapshot's snapshot leaves "creating" for "available". The convergence timing itself is recorded behavior only.

Emulator: the check's process outlived its 60 s budget and was killed — the replay reports exactly "the check timed out: its process outlived its 60s budget and was killed". The check polls DescribeStacks every 5 s for a terminal StackStatus and then DescribeDBSnapshots every 10 s for Status in {available, failed, error}; it never got past that prerequisite phase, so StartExportTask was never issued and no assertion ran. Hypothesis: one of the chained resources (the stack, the DB instance or the manual snapshot) never leaves its in-progress state, so no amount of polling reaches the point where an export can be started.

Why: a client that deploys an RDS export stack and waits on the documented terminal states — a terminal StackStatus, DBInstanceStatus available, snapshot Status available — never gets one and hangs; every behavior downstream of it, including StartExportTask's 400 InvalidS3BucketFault refusal for a missing bucket and the accepted export to a real bucket, is unreachable.

Fix: the convergence of the chained control-plane resources — the CloudFormation stack-execution state machine behind CreateStack/DescribeStacks and the RDS DB-instance and DB-snapshot lifecycles behind CreateDBInstance/CreateDBSnapshot/DescribeDBSnapshots — and then StartExportTask's bucket-existence validation, which must refuse a nonexistent S3BucketName with InvalidS3BucketFault (HTTP 400) and create no export task.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative (timed out at its 60 s budget, no assertion reached). The open issues 20261217T061836Z-rds-s3-the-cfn-export-role-db-instance.md and 20261217T020504Z-rds-s3-the-cfn-deployed-export-role-db.md describe a similar non-settling chain but do not carry this check's replay key, so this failure is filed here and those issues are named rather than assumed to cover it.

## Evidence
Expected (AWS): DescribeStacks reaches CREATE_COMPLETE for the export stack (bucket, export role trusting export.rds.amazonaws.com, KMS key, DB instance); the manual snapshot leaves "creating" for "available"; StartExportTask naming a bucket that does not exist is refused with InvalidS3BucketFault (HTTP 400) and DescribeExportTasks shows no such task; the same export to the stack's bucket is accepted and leaves STARTING without failing.
Actual (emulator): "Error: the check timed out: its process outlived its 60s budget and was killed" — the check never got past polling for a terminal StackStatus / an available snapshot, so StartExportTask was never called and neither the refusal nor the control export was observed.

## Steps to Reproduce
1. CreateStack with a template holding an AWS::S3::Bucket, an AWS::IAM::Role trusting export.rds.amazonaws.com, an AWS::KMS::Key and an AWS::RDS::DBInstance; poll DescribeStacks for a terminal StackStatus.
2. CreateDBSnapshot for that instance and poll DescribeDBSnapshots until Status is available.
3. Call StartExportTask with S3BucketName set to a bucket that does not exist, the stack's export role and KMS key, and the snapshot ARN as SourceArn.
Observed: step 1/2 never converge — the polling process is killed at the check budget, so step 3 is never reached. Expected: terminal stack status and an available snapshot, then a 400 InvalidS3BucketFault for the missing bucket with no task created, and an accepted export to the stack's real bucket.
