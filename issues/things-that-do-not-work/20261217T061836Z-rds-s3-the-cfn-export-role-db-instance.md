Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 2a950cab0060a1eea6fbc7aea4eb7c6fe24ae9a7

# rds__s3: the CFN export-role + DB-instance + snapshot chain never settles, so StartExportTask's InvalidS3BucketFault refusal for a missing bucket is never graded

> _Note: this issue was identified against the code base at commit `2a950cab0060a1eea6fbc7aea4eb7c6fe24ae9a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
One net-new root cause (re-observed): the CloudFormation-provisioned RDS snapshot-export stack never settles, so the missing-bucket refusal of StartExportTask is killed at the harness's 60 s process cap with nothing graded.

Cause 1 of 1: the stack + DB instance + snapshot provisioning chain produces no observable terminal state.

AWS: a stack holding an S3 bucket, an export role trusting export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket, a KMS key and a DB instance reaches CREATE_COMPLETE; a snapshot of the instance becomes available; StartExportTask naming a bucket that does not exist is refused synchronously with InvalidS3BucketFault and the fixed sentence 'The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist.' — fixed text apart from the bucket name taken from the request — and no export task record is created; the same call against the stack's real bucket starts a task that leaves STARTING without reaching FAILED. Recorded behavior only for the settling latency; the Smithy model states no timing.

Emulator: none of the chain becomes observable. The check's own waits run to hundreds of seconds, but the runner kills the process at its 60 s cap before the stack, the instance or the snapshot reaches a readable terminal state, so the InvalidS3BucketFault code, its message, the 'no task was created' effect-absent assertion and the positive control are all left ungraded.

Why: a client that deploys an export role and instance through CloudFormation and then exports a snapshot never converges here, so neither the refusal contract for a nonexistent destination bucket nor the success path of snapshot export can be relied on.

Fix: the provisioning progression behind this chain — the CloudFormation stack state machine for AWS::RDS::DBInstance/AWS::IAM::Role/AWS::KMS::Key resources and the RDS DB-instance and snapshot lifecycles that DescribeDBInstances/DescribeDBSnapshots report — plus the StartExportTask handler's destination-bucket existence check and its InvalidS3BucketFault message.

Already-open issues naming the same scenario but not bound to this check's replay key: 20261217T035410Z-rds-s3-rds-the-cloudformation-rds-export-stack-with-a.md, 20261217T020504Z-rds-s3-the-cfn-deployed-export-role-db.md, 20261216T180822Z-rds-s3-the-cfn-deployed-db-instance-snapshot.md and 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md. None carried this replay key, so the failure resurfaced unowned in this sweep; a fixer should close it together with those.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Check rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative (service heading `rds__s3`).

Actual: 'the check timed out: its process outlived its 60s budget and was killed'. No stack, DB-instance or snapshot terminal state was served before the kill, so StartExportTask was never reached.

Expected (recording):
- StartExportTask against a nonexistent bucket raises code 'InvalidS3BucketFault' with message "The S3 bucket <nonexistent-bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." (fixed text apart from the bucket name echoed from the request);
- DescribeExportTasks finds no task for the rejected ExportTaskIdentifier (the refusal creates nothing);
- the same export against the stack's real bucket leaves STARTING with Status != 'FAILED'.

The check's own waits (stack create, instance available, snapshot available, 15 s poll interval) are budgeted far above 60 s, so the kill means the provisioning chain served no terminal state, not that one assertion disagreed.

## Steps to Reproduce
1. CreateStack from a template containing an S3 bucket, an IAM role trusting export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/DeleteObject*/GetBucketLocation on that bucket and its /*, a KMS key whose policy admits that role, and a DB instance.
2. Poll DescribeStacks for CREATE_COMPLETE, then DescribeDBInstances for 'available'. Observe that neither arrives.
3. CreateDBSnapshot for the instance and wait for 'available'.
4. StartExportTask with S3BucketName set to a bucket name that does not exist, the stack's IamRoleArn and KmsKeyId.
5. Expected: synchronous InvalidS3BucketFault "The S3 bucket <bucket> isn't valid. Either it isn't located in the current AWS Region or it doesn't exist." and DescribeExportTasks showing no task with that identifier.
6. Repeat with the stack's real bucket: the task must leave STARTING without reaching FAILED.
