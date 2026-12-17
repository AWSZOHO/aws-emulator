Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# rds: the CloudFormation RDS export stack with a missing S3 bucket never settles within the check budget

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the CloudFormation-deployed RDS snapshot-export scenario whose destination bucket does not exist never reaches a terminal state within the replay budget.
AWS: recorded behavior only — the export against a non-existent bucket is refused and the deployment settles (the stack rolls back or the export task ends FAILED with a bucket-not-found reason); nothing is written.
Emulator: the check's process outlived its 60-second budget and was killed, so neither the refusal nor a terminal stack/task state was observed.
Why: a caller that mistypes the export bucket gets no failure to act on and the deploy hangs.
Fix: StartExportTask's destination-bucket validation and the CloudFormation path's progression to a terminal state when it fails.
Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative. Note for the fixer: this is a timeout, not an asserted value — establish on re-replay whether the stack/task settles at all. The open issue 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md carries the direct StartExportTask checks; this CloudFormation-deployed one is not among its replay keys.

## Evidence
`Error: the check timed out: its process outlived its 60s budget and was killed`. Expected: a terminal stack state (or a FAILED export task) naming the missing destination bucket.

## Steps to Reproduce
1. CreateStack with an RDS instance/snapshot, an export role and KMS key, and an export whose S3 destination names a bucket that was never created.
2. Poll DescribeStacks / DescribeExportTasks for a terminal state.
