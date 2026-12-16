Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.rds-export-task-wrong-bucket-negative
Issue-Key: rds__s3.rds-export-task-wrong-bucket-negative|_start_export_task_expect_error#11|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 2d229580427572153301f1546a062c27b6806f94

# rds__s3: StartExportTask against a bucket the export role has no grant on STILL reaches no verdict — the provision-snapshot-then-export chain never settles inside the per-check budget, so the IamRoleMissingPermissions refusal is never observable

> _Note: this issue was identified against the code base at commit `2d229580427572153301f1546a062c27b6806f94`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
One net-new root cause, grounded in the single rds__s3 failing check that the replay reported neither ALREADY FILED nor OWNED by an open issue.

Why this is not already covered: the open issue 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md carries the EIGHT other export checks and explicitly excludes this one (it records it as OWNED by another issue at the time of filing), so closing that issue would never replay this check. The issues that did carry this check's replay key — 20261130T195843Z-rds-s3-startexporttask-against-a-bucket-the-export.md, 20261205T200624Z-rds-s3-startexporttask-against-a-bucket-the-export--r2.md and 20261211T190634Z-rds-s3-startexporttask-against-a-bucket-the-export--r3.md — are all RESOLVED (status fixed) and therefore no longer own it, and a resolved issue never covers a failure. This is a convergence failure (no response at all is graded), not a refusal of an operation a fixed issue claimed to fix, so it is reported as the live defect it is rather than as a reopened refusal.

Cause 1 of 1: the RDS provision-snapshot-then-export sequence that this scenario needs does not settle, so NEITHER StartExportTask's modeled IamRoleMissingPermissions refusal for a destination bucket the export role holds no grant on, NOR the positive control against the granted bucket, is ever evaluated. Failing check: rds__s3.rds-export-task-wrong-bucket-negative.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) models StartExportTask with required members ExportTaskIdentifier, SourceArn, S3BucketName, IamRoleArn, KmsKeyId and output ExportTask{Status, PercentProgress, TaskStartTime, S3Bucket, S3Prefix, IamRoleArn, KmsKeyId, SourceType, FailureCause, ...}; its modeled errors include IamRoleMissingPermissionsFault (awsQueryError code IamRoleMissingPermissions, HTTP 400), InvalidS3BucketFault (400), IamRoleNotFoundFault (404), DBSnapshotNotFoundFault (awsQueryError DBSnapshotNotFound, 404) and KMSKeyNotAccessibleFault (400). DescribeExportTasks returns ExportTasks and models only ExportTaskNotFoundFault (404). Every one of those refusals is answered synchronously on the StartExportTask call itself — no wait is involved. For this scenario the recorded refusal is HTTP 400 with Code `IamRoleMissingPermissions` and Message "The IAM role <role ARN> isn't authorized to call s3:GetBucketLocation on the S3 bucket <bucket name>." — the FIXED text is "The IAM role ", " isn't authorized to call s3:GetBucketLocation on the S3 bucket " and the trailing "."; the VARIABLE parts are the IamRoleArn taken from the request and the S3BucketName taken from the request (s3:GetBucketLocation is the first action RDS probes, because a role scoped by resource ARN to another bucket holds no grant on this bucket at all). Recorded behaviour for the surrounding reads: after CreateDBInstance the FIRST DescribeDBInstances read reports DBInstanceStatus 'available', and after CreateDBSnapshot the FIRST DescribeDBSnapshots read reports Status 'available', so a caller reaches StartExportTask without waiting. The refused export must also leave nothing behind: no object under '<ExportTaskIdentifier>/' in the unauthorized bucket. The positive control — the same role, snapshot and key targeting the bucket the role IS granted on — is accepted and both the StartExportTask response and an independent DescribeExportTasks read report Status in (STARTING, IN_PROGRESS, COMPLETE).

Emulator: the check reports `[mismatch] rds__s3.rds-export-task-wrong-bucket-negative / Error: Check timed out after 60.0s` with NOT ONE assertion evaluated — no HTTP status, no error code and no message is produced for either leg. The run is killed inside the scenario's blocking setup/stability loops: _wait_db_instance_available polls DescribeDBInstances for DBInstanceStatus == 'available' every 20 s, _wait_snapshot_available polls DescribeDBSnapshots for Status == 'available' every 15 s, and _start_export_task_expect_error re-calls StartExportTask every 15 s to confirm the refusal is stable. Hypothesis: at least one of DBInstanceStatus / DBSnapshots[0].Status is not already terminal on the first read, so a single sleep is enough to exhaust the budget and the export leg is never entered at all. Caveat for the fixer, stated plainly because it bounds what a replay can prove: this check's own stability loop is budgeted at 90 s, longer than the 60 s per-check cap, so the chain must answer the provisioning reads on their FIRST probe AND StartExportTask must refuse synchronously for the scenario to get as far as its assertions; the emulator-side requirement is the synchronous refusal and the first-read-terminal statuses, not the loop's length.

Why: a client following the documented snapshot-export-to-S3 sequence with a role scoped to one bucket gets no answer at all where AWS answers a 400 IamRoleMissingPermissions naming s3:GetBucketLocation and the offending bucket. The negative path (a destination bucket outside the role's resource scope) cannot be distinguished from an accepted export, so permission-boundary regressions in an export pipeline pass silently, and the positive control (the same role against its granted bucket being accepted and described as started) cannot be confirmed either.

Fix: the RDS crate's DB-instance and DB-snapshot state machines behind DescribeDBInstances/DescribeDBSnapshots (both statuses must be terminal 'available' on the first read after creation) and StartExportTask's own authorization validation, which must evaluate the IamRoleArn's S3 grant against the requested S3BucketName and answer IamRoleMissingPermissions synchronously on the start call with AWS's s3:GetBucketLocation sentence, writing no object into the unauthorized bucket.

Traces: rds__s3.rds-export-task-wrong-bucket-negative (the only failing rds__s3 check not already owned or filed).

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 3087/3434 checks passed (89.9%); 291 mismatched, 56 errored, 0 skipped. Of the 336 failing checks listed, 335 are marked ALREADY FILED or OWNED by an open issue; this is the one that is not.

Suite report, verbatim:
  #### [mismatch] rds__s3.rds-export-task-wrong-bucket-negative
  Error: Check timed out after 60.0s
(no 'OWNED by' / 'ALREADY FILED' line, and no assertion evaluated)

Expected (AWS), from the check's own graded assertions:
  StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot ARN>, S3BucketName=<an existing bucket the role has NO grant on>, IamRoleArn=<role scoped by resource ARN to a DIFFERENT bucket>, KmsKeyId=<valid CMK>) is refused with HTTP 400, Error.Code == "IamRoleMissingPermissions" and Error.Message == "The IAM role <that role ARN> isn't authorized to call s3:GetBucketLocation on the S3 bucket <that bucket name>.";
  ListObjectsV2(Bucket=<unauthorized bucket>, Prefix="<ExportTaskIdentifier>/") returns no keys;
  the same role/snapshot/key against the GRANTED bucket is accepted, the StartExportTask response Status is in (STARTING, IN_PROGRESS, COMPLETE), and an independent DescribeExportTasks(ExportTaskIdentifier=<id>) read reports the same.
Actual (emulator): none of this is reached — no status, no error code, no message. The check is killed at the 60 s per-check cap while still in its blocking reads.

Blocking reads read from the check source (intervals are the check's, the requirement is that the FIRST read already be terminal):
  _wait_db_instance_available: DescribeDBInstances(...)["DBInstances"][0]["DBInstanceStatus"] == 'available' (interval 20 s)
  _wait_snapshot_available:    DescribeDBSnapshots(...)["DBSnapshots"][0]["Status"] == 'available' (interval 15 s)
  _start_export_task_expect_error: StartExportTask re-called every 15 s for 90 s to confirm the refusal is stable

Smithy grounding: StartExportTask errors include IamRoleMissingPermissionsFault (awsQueryError IamRoleMissingPermissions, httpError 400), InvalidS3BucketFault (400), IamRoleNotFoundFault (404), DBSnapshotNotFoundFault (DBSnapshotNotFound, 404), KMSKeyNotAccessibleFault (400); DescribeExportTasks errors are limited to ExportTaskNotFoundFault (404).

All instance, snapshot, role, key, task and bucket identifiers in this scenario are per-run values and are not part of the requirement — only the fixed sentence text, the error code and the HTTP status are.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running rds__s3.rds-export-task-wrong-bucket-negative.
2. Isolate the provisioning stall first: CreateDBSubnetGroup over the run's subnets, then CreateDBInstance(Engine=mysql, DBInstanceClass=db.t3.micro, MasterUsername=simadmin, AllocatedStorage=20, BackupRetentionPeriod=0, StorageType=gp2, MultiAZ=false, PubliclyAccessible=false, DBSubnetGroupName=<that group>). Call DescribeDBInstances ONCE and read DBInstanceStatus — AWS's recording has it 'available' on that first read.
3. CreateDBSnapshot on that instance, then call DescribeDBSnapshots ONCE and read DBSnapshots[0].Status — it must be 'available' on that first read; keep DBSnapshotArn.
4. CreateBucket twice (bucket A = authorized, bucket B = unauthorized). CreateKey in KMS (SYMMETRIC_DEFAULT, ENCRYPT_DECRYPT).
5. CreateRole trusted by export.rds.amazonaws.com and PutRolePolicy granting s3:PutObject*, s3:ListBucket, s3:GetObject*, s3:DeleteObject*, s3:GetBucketLocation on arn:aws:s3:::<bucket A> and arn:aws:s3:::<bucket A>/* ONLY, plus kms:CreateGrant/kms:DescribeKey on the key ARN.
6. StartExportTask(ExportTaskIdentifier=<id1>, SourceArn=<snapshot ARN>, S3BucketName=<bucket B>, IamRoleArn=<role ARN>, KmsKeyId=<key ARN>) — expect, on that single synchronous call, HTTP 400 with Code IamRoleMissingPermissions and Message "The IAM role <role ARN> isn't authorized to call s3:GetBucketLocation on the S3 bucket <bucket B>."
7. ListObjectsV2(Bucket=<bucket B>, Prefix="<id1>/") — expect no keys.
8. StartExportTask with the same role, snapshot and key but S3BucketName=<bucket A> — expect acceptance with Status in (STARTING, IN_PROGRESS, COMPLETE), and DescribeExportTasks(ExportTaskIdentifier=<id2>) to report the same.
Against the emulator the run is killed at the 60 s per-check cap before step 6 is ever graded.
