Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: c54e363b2fb2475b0fa57baaf1a617000c66c1ac

# rds__s3: a CloudFormation stack containing RDS resources never reaches a terminal StackStatus, so the StartExportTask missing-bucket refusal is never reached

> _Note: this issue was identified against the code base at commit `c54e363b2fb2475b0fa57baaf1a617000c66c1ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new behavioral root cause, grounded in the single non-owned failing check of the rds__s3 group of the simparity-behavioral-aws-v1 replay.

Cause 1 of 1: CreateStack is accepted for a template containing an AWS::RDS::DBInstance alongside the export role, bucket and KMS key the snapshot-export scenario needs, and the stack then never reaches a terminal StackStatus, so the deploy helper polls until the check's process is killed at its budget and no RDS assertion is ever evaluated.

AWS: recorded behavior. CreateStack returns a StackId and the stack settles at CREATE_COMPLETE (or, on failure, CREATE_FAILED/ROLLBACK_COMPLETE), after which DescribeStacks publishes the template's Outputs — here the export role ARN, the export KMS key ARN, the good bucket name and the DB instance identifier. The check then exercises the behavior it is actually about: StartExportTask naming an S3 bucket that does not exist is refused and creates no export task, while the same call against the bucket the stack created is accepted. The recording deployed the stack and then observed that refusal.

Emulator: the check never gets past the deploy. The replay verdict is "Error: the check timed out: its process outlived its 60s budget and was killed" — the stack is still being polled for a terminal status when the process is killed. No Outputs are published, so the export role ARN, KMS key ARN, bucket name and DB instance identifier are all unreachable and the StartExportTask refusal is never asserted.

Why: a client cannot deploy any RDS resource through CloudFormation. CreateStack is accepted and then hangs in a non-terminal state, so DescribeStacks never settles, the stack's Outputs never appear, dependent resources cannot be referenced, and the stack cannot even be driven to a state from which it can be deleted and retried. Every downstream RDS call that depends on stack outputs becomes unreachable.

Fix: the CloudFormation resource provisioning for the RDS resource types (AWS::RDS::DBInstance / AWS::RDS::DBCluster and the resources these templates create alongside them) — the stack must reach a terminal StackStatus and publish its Outputs.

An open issue, 20261219T205745Z-rds-s3-cloudformation-rds-stacks-containing-rds-resources-never-settle.md, describes this same family and lists this check among its trace ids, but the replay report did not mark this check as owned by it (a timed-out check yields no replay key, so the report cannot bind it). This cause is one and the same as that issue's; closing it should close that one.

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against this checkout; rds__s3 had 11 failures, 10 of which are OWNED by already-filed issues.

[mismatch] rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): CreateStack with a template holding an AWS::RDS::DBInstance plus an export IAM role trusting export.rds.amazonaws.com, an S3 bucket and a KMS key settles at a terminal StackStatus and DescribeStacks publishes its Outputs (export role ARN, export KMS key ARN, bucket name, DB instance identifier); StartExportTask naming a bucket that does not exist is then refused and creates no export task, while the same call against the stack's own bucket is accepted.

Actual (emulator): the stack never reaches a terminal StackStatus. The check is killed while still polling DescribeStacks, so no Outputs were published and no StartExportTask assertion — neither the missing-bucket refusal nor the accepted control call — was ever evaluated.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateStack with a template containing an AWS::RDS::DBInstance, an AWS::IAM::Role trusting export.rds.amazonaws.com, an AWS::S3::Bucket and an AWS::KMS::Key, with Outputs exporting the role ARN, key ARN, bucket name and DB instance identifier.
3. Poll DescribeStacks for a terminal StackStatus: none is ever reached, and DescribeStacks never publishes the Outputs.
4. On AWS the stack settles and StartExportTask against a bucket that does not exist is then refused with no export task created, while the same call against the stack's bucket is accepted.
5. Re-replay the check id listed in trace_ids.
