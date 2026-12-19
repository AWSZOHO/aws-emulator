Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.rds-export-task-wrong-bucket-negative
Issue-Key: rds__s3.rds-export-task-wrong-bucket-negative|_start_export_task_expect_error#11|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: cc5d4f46ba22439b606391c5bfd2d0ab79c55121

# rds__s3: StartExportTask against a bucket the export role has no grant on still reaches no verdict — the DB-instance + snapshot + export chain never settles

> _Note: this issue was identified against the code base at commit `cc5d4f46ba22439b606391c5bfd2d0ab79c55121`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the provision-instance, take-snapshot, then-export chain never reaches a terminal state, so StartExportTask's IamRoleMissingPermissions refusal for a destination bucket the export role holds no grant on is never produced and the scenario is killed at its per-check budget with nothing graded. Failing check id for this cause: rds__s3.rds-export-task-wrong-bucket-negative.

This is NOT filed as a reopen: the issues that previously carried this check id (20261130T195843Z-rds-s3-startexporttask-against-a-bucket-the-export.md, 20261205T200624Z-...-r2.md, 20261211T190634Z-...-r3.md) are resolved and therefore own nothing, and the failure here is a convergence failure — no response at all — not a refusal of the call, so the REOPENS wording would misdescribe it. Open issue 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md describes the same provisioning stall but carries eight OTHER export check ids and not this one, so it would close without this scenario ever being replayed.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19) models StartExportTask with required ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn and KmsKeyId, output ExportTask{Status, PercentProgress, TaskStartTime, ...}, and the client errors DBSnapshotNotFoundFault (404, awsQueryError DBSnapshotNotFound), DBClusterSnapshotNotFoundFault (404), DBClusterNotFoundFault (404), IamRoleNotFoundFault (404, IamRoleNotFound), IamRoleMissingPermissionsFault (400, awsQueryError IamRoleMissingPermissions), InvalidS3BucketFault (400), KMSKeyNotAccessibleFault (400), ExportTaskAlreadyExistsFault (400), InvalidExportOnlyFault (400), InvalidExportSourceStateFault (400). Each of these is answered SYNCHRONOUSLY on the StartExportTask call, not after a wait. For a role whose policy grants the S3 export actions only on bucket A while the request names existing bucket B, the refusal is Code `IamRoleMissingPermissions` (HTTP 400) with the message "The IAM role <role arn> isn't authorized to call s3:GetBucketLocation on the S3 bucket <bucket>." — the fixed text is "The IAM role " / " isn't authorized to call s3:GetBucketLocation on the S3 bucket " / ".", and the only variable parts are the IamRoleArn and the S3BucketName taken from the request; nothing is written under <ExportTaskIdentifier>/ in that bucket. The surrounding reads are recorded behavior: DescribeDBInstances reports DBInstanceStatus 'available' and DescribeDBSnapshots reports the snapshot Status 'available' promptly after creation, so a caller's first terminal-state probe succeeds, and the same role targeting the bucket it IS granted on is accepted with Status in STARTING/IN_PROGRESS/COMPLETE on both the call's own answer and an independent DescribeExportTasks read.

Emulator: the replay never reaches StartExportTask at all. The check ends with `Check timed out after 60.0s` and NOT ONE assertion is evaluated; the whole budget is spent in the check's own terminal-state polls over CreateDBInstance -> DescribeDBInstances(DBInstanceStatus=='available') and CreateDBSnapshot -> DescribeDBSnapshots(Status=='available'). Neither the IamRoleMissingPermissions code and sentence, nor the absence of objects under the refused task's prefix, nor the positive control against the granted bucket is exercised. Hypothesis: at least one of those statuses is not already terminal on the first probe, so a single poll interval exhausts the cap.

Why: a client following the documented provision-snapshot-export sequence hangs in a poll instead of receiving either an export or one of the modeled refusals. The one answer that tells it the export role is scoped to the wrong bucket (IamRoleMissingPermissions naming s3:GetBucketLocation and the bucket) never arrives, so a mis-scoped role is indistinguishable from a slow provision, and the whole RDS snapshot-export-to-S3 surface is unusable.

Fix: the RDS crate's resource state machines behind these reads plus StartExportTask's own authorization check — DBInstanceStatus behind DescribeDBInstances and snapshot Status behind DescribeDBSnapshots must be 'available' on the first read after creation so the chain settles, and StartExportTask's handler must evaluate the IamRoleArn's S3 grant on the requested S3BucketName and refuse synchronously with IamRoleMissingPermissionsFault/400 and the quoted sentence before any export task is recorded.

Traces: rds__s3.rds-export-task-wrong-bucket-negative (killed at its 60 s budget, no assertion reached).

## Evidence
Expected (AWS): StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot arn>, S3BucketName=<existing bucket the role has NO grant on>, IamRoleArn=<role scoped to another bucket>, KmsKeyId=<usable key>) raises ClientError with Code 'IamRoleMissingPermissions' (HTTP 400) and Message "The IAM role <that role arn> isn't authorized to call s3:GetBucketLocation on the S3 bucket <that bucket>."; ListObjectsV2(Bucket=<that bucket>, Prefix='<id>/') then returns nothing; and the identical call against the bucket the role IS granted on is accepted with Status in (STARTING, IN_PROGRESS, COMPLETE), confirmed by an independent DescribeExportTasks(ExportTaskIdentifier=<other id>) read.

Actual (emulator): no status, no error code and no message are produced — the replay reports `[mismatch] rds__s3.rds-export-task-wrong-bucket-negative` / `Error: Check timed out after 60.0s` with no assertion evaluated. The check's blocking waits (read from its source) are CreateDBInstance then a poll of DescribeDBInstances for DBInstanceStatus=='available', and CreateDBSnapshot then a poll of DescribeDBSnapshots for Status=='available', both before the export leg. Instance, snapshot, role, key and bucket identifiers are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay rds__s3.rds-export-task-wrong-bucket-negative.
2. Isolate the stall: CreateDBSubnetGroup over the run's subnets, CreateDBInstance(Engine=mysql, DBInstanceClass=db.t3.micro, AllocatedStorage=20, BackupRetentionPeriod=0, StorageType=gp2), then call DescribeDBInstances ONCE and read DBInstanceStatus — AWS's recording has it 'available' on that first read.
3. CreateDBSnapshot on that instance, then call DescribeDBSnapshots ONCE and read Status — it must be 'available' on that first read.
4. CreateKey in KMS; CreateRole trusted by export.rds.amazonaws.com with the S3 export actions (s3:PutObject*, s3:GetObject*, s3:ListBucket, s3:DeleteObject*, s3:GetBucketLocation) scoped by resource ARN to bucket A only, plus kms:CreateGrant/kms:DescribeKey on the key.
5. StartExportTask with S3BucketName=<bucket B, which exists but is outside the role's resource scope> — expect Code 'IamRoleMissingPermissions' (400) with the message "The IAM role <role arn> isn't authorized to call s3:GetBucketLocation on the S3 bucket <bucket B>." synchronously, and no objects under '<ExportTaskIdentifier>/' in bucket B.
6. Repeat the identical call with S3BucketName=<bucket A> — expect acceptance with Status in (STARTING, IN_PROGRESS, COMPLETE) and the same from DescribeExportTasks.
Against the emulator the run is killed at the 60 s per-check cap before step 5 is ever reached.
