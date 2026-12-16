Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cli-rds-describe-export-tasks-status-progression
Issue-Key: rds__s3.cli-rds-describe-export-tasks-status-progression|run#25|AssertionError|assert pre_complete, "only a single observation was captured; no progression was observed"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 67cfe02047bfe05834cb725cdfea22482850c0cb

# rds__s3: an RDS snapshot export task is already COMPLETE at PercentProgress 100 on its FIRST DescribeExportTasks read, so no STARTING/IN_PROGRESS progression is ever observable

> _Note: this issue was identified against the code base at commit `67cfe02047bfe05834cb725cdfea22482850c0cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeExportTasks

## Description
One root cause, grounded in the single failing check the replay reported neither ALREADY FILED nor OWNED by an open issue.

Why this is not already covered: open issue 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md carries eight OTHER rds__s3 export check ids, every one of which is killed at the 60 s per-check cap with no assertion evaluated (a convergence failure in the provisioning chain); open issue 20261211T190634Z-rds-s3-startexporttask-against-a-bucket-the-export--r3.md carries only the bucket-without-grant leg. This check is different in kind: it DOES converge — the provisioning, the start and the export all complete — and then fails a graded assertion about the task's observable state progression. Neither of those issues names this check id, so a fixer closing either would never replay it.

Cause 1 of 1: StartExportTask materialises a fully-finished export task synchronously, so DescribeExportTasks has no non-terminal stage to report.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) models DescribeExportTasks -> ExportTasks: [ExportTask]. ExportTask$Status is documented as "The progress status of the export task. The status can be one of the following: CANCELED, CANCELING, COMPLETE, FAILED, IN_PROGRESS, STARTING"; ExportTask$PercentProgress is "The progress of the snapshot or cluster export task as a percentage"; ExportTask also carries TaskStartTime ("The time when the snapshot or cluster export task started") and TaskEndTime ("The time when the snapshot or cluster export task ended"), i.e. the model states that a task has a start distinct from its end and a percentage that is a progress value rather than a constant. An export is therefore a staged resource: a task is created in a non-terminal status (STARTING), advances through IN_PROGRESS with PercentProgress below 100, and only then reaches COMPLETE with PercentProgress 100; the exported objects appear under the task's S3 prefix as the export proceeds, not before it starts. Recorded behavior: a client polling DescribeExportTasks for the same task captures MORE THAN ONE observation before the terminal one, and at least one pre-terminal observation shows either a Status other than COMPLETE, or PercentProgress < 100, or zero objects under the task-identifier prefix in the target bucket. The status order never regresses (never IN_PROGRESS back to STARTING).
Emulator: the first DescribeExportTasks read issued immediately after StartExportTask already answers Status "COMPLETE" with PercentProgress 100, and ListObjectsV2 on the target bucket under the task-identifier prefix already lists the exported objects on that same first read. The check's poll loop therefore breaks on its very first iteration with exactly one observation and fails with: AssertionError: only a single observation was captured; no progression was observed. The export has no STARTING stage, no IN_PROGRESS stage and no sub-100 PercentProgress at any observable moment; TaskStartTime and TaskEndTime are both already populated on the first read.
Why: a client that follows the documented export workflow — start the task, then poll DescribeExportTasks until Status is terminal, surfacing PercentProgress meanwhile — gets no progress signal at all and cannot be exercised against the emulator. Code that waits for STARTING or IN_PROGRESS before arming a watcher, that reports a percentage to a user, that measures elapsed export time from TaskStartTime to TaskEndTime, or that asserts the S3 objects are absent until the export has advanced, all behave differently here than against AWS. Any test or runbook that distinguishes "export submitted" from "export finished" silently collapses into one state.
Fix: the RDS crate's export-task state machine behind StartExportTask/DescribeExportTasks (and the point at which the exported objects are written into the target bucket). StartExportTask must record the task in a non-terminal status with PercentProgress below 100 and no objects yet under its prefix, and successive DescribeExportTasks reads must advance it monotonically to COMPLETE/100 as the objects are written, rather than returning a finished task on the first read.
Traces: rds__s3.cli-rds-describe-export-tasks-status-progression.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 3104/3434 checks passed (90.4%); 270 mismatched, 60 errored. Under the heading `### rds__s3`:

  #### [mismatch] rds__s3.cli-rds-describe-export-tasks-status-progression
  Error: File "run.py", line 461, in <lambda>
  body = calls.in_phase(calls.BODY, lambda: fn(ctx))
  File "check_rds__s3_cli_rds_describe_export_tasks_status_progression.py", line 84, in run
  assert pre_complete, "only a single observation was captured; no progression was observed"
  AssertionError: only a single observation was captured; no progression was observed

What the check does (from its source): after creating a bucket, a KMS key, an export role trusted by export.rds.amazonaws.com, a DB instance and a snapshot, it calls `aws rds start-export-task` and then loops, each iteration calling `aws rds describe-export-tasks --export-task-identifier <id>` and `ListObjectsV2(Bucket=<bucket>, Prefix=<task id>)`, appending (Status, PercentProgress, object count) and breaking as soon as Status is COMPLETE, FAILED or CANCELED.

Expected (AWS): the observation list holds at least two entries, the last being ("COMPLETE", 100, >0) and at least one earlier entry showing an in-flight state — Status "STARTING" or "IN_PROGRESS", or PercentProgress < 100, or an object count of 0.
Actual (emulator): the list holds exactly ONE entry, ("COMPLETE", 100, >0) — the break fires on the first iteration, so `observations[:-1]` is empty. The three preceding assertions (final status COMPLETE, final PercentProgress 100, at least one object present) all pass, which pins the divergence precisely to the absence of any pre-terminal state rather than to a failed or missing export.
The status-regression guard in the same loop never fires, so the defect is not an out-of-order status: it is that only the terminal status ever exists. Bucket, key, role, instance, snapshot and task identifiers are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running rds__s3.cli-rds-describe-export-tasks-status-progression.
2. Isolate it by hand: CreateBucket in the run's region and tag it; CreateKey in KMS; CreateRole trusted by export.rds.amazonaws.com with s3:PutObject*/GetObject*/ListBucket/GetBucketLocation/DeleteObject*/AbortMultipartUpload on that bucket plus kms:Encrypt/Decrypt/GenerateDataKey*/DescribeKey on the key.
3. CreateDBSubnetGroup and CreateDBInstance (Engine=mysql, DBInstanceClass=db.t3.micro, AllocatedStorage=20), wait for DBInstanceStatus 'available', then CreateDBSnapshot and wait for its Status 'available'.
4. StartExportTask(ExportTaskIdentifier=<id>, SourceArn=<snapshot ARN>, S3BucketName=<bucket>, IamRoleArn=<role ARN>, KmsKeyId=<key ARN>) and read the Status it returns — AWS returns a non-terminal status (STARTING), not COMPLETE.
5. IMMEDIATELY call DescribeExportTasks(ExportTaskIdentifier=<id>) once and read Status and PercentProgress, and call ListObjectsV2(Bucket=<bucket>, Prefix=<id>) once. Against AWS this first probe shows an in-flight export: Status STARTING or IN_PROGRESS, or PercentProgress < 100, or no objects yet.
6. Keep polling step 5 every 5 s until Status is COMPLETE, FAILED or CANCELED, collecting every observation. Against AWS the collected list has more than one entry and the status never regresses to an earlier stage.
Against the emulator step 5's FIRST probe already answers Status COMPLETE with PercentProgress 100 and the exported objects already listed, so step 6 collects a single observation and no progression exists to observe.
