Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# rds__s3: a CloudFormation stack holding an AWS::RDS::DBInstance with its export role and bucket never settles, so StartExportTask's missing-bucket refusal is never reached

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExportTask

## Description
Cause 1 of 1: the CFN-deployed export-role + DB-instance + snapshot chain never reaches a terminal state, so the negative arm of the snapshot-export scenario (StartExportTask naming a bucket that does not exist) is never exercised.

AWS: Smithy (com.amazonaws.cloudformation) — StackStatus is an enum whose terminal values include CREATE_COMPLETE, CREATE_FAILED and ROLLBACK_COMPLETE; a CreateStack call always walks the stack to one of them. Once the stack is CREATE_COMPLETE and the DB instance is available, a snapshot can be taken and RDS StartExportTask against a bucket that does not exist is refused (recorded behavior: an InvalidS3Bucket-class refusal naming the bucket), leaving no export task behind.

Emulator: "the check timed out: its process outlived its 60s budget and was killed" — the stack/DB-instance/snapshot provisioning never settles, so StartExportTask is never called and its refusal (status, error code and message) is never produced or compared.

Why: a client deploying an RDS instance by CloudFormation never sees a terminal StackStatus, so every follow-on call it gates on that status (snapshot, export, teardown) is unreachable; the documented refusal for exporting to a missing bucket cannot be relied on at all.

Fix: the CloudFormation resource handler for AWS::RDS::DBInstance and the RDS instance/snapshot state machine that must carry the instance to available and the stack to a terminal StackStatus, plus the StartExportTask handler's bucket-existence validation once reachable (service-com-amazonaws-rds-amazonrdsv19, service-com-amazonaws-cloudformation-cloudformation).

Traces: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative (verdict: mismatch, "the check timed out: its process outlived its 60s budget and was killed"). Open issues 20261221T200957Z-rds-s3-a-cloudformation-stack-holding-an-aws-3e0c2f.md and 20261221T215208Z-rds-s3-a-cloudformation-stack-holding-an-aws-823d59.md describe the same symptom but carry neither this check's replay key nor its gating.

## Evidence
Expected (AWS): CreateStack walks to CREATE_COMPLETE, the DB instance reaches available, a snapshot is created, and StartExportTask against a nonexistent bucket is refused with the InvalidS3Bucket-class error naming that bucket, creating no export task.
Actual (emulator): the check is killed at its 60s budget while still waiting on the stack/instance/snapshot chain; StartExportTask is never invoked, so no status, error code or message is produced for comparison.

## Steps to Reproduce
1. CreateStack with a template declaring an S3 bucket, an RDS snapshot-export IAM role and an AWS::RDS::DBInstance.
2. Poll DescribeStacks for a terminal StackStatus: on AWS it reaches CREATE_COMPLETE; on the emulator it never reaches one inside the replay budget.
3. Take a DB snapshot, then call StartExportTask with S3BucketName set to a bucket that was never created.
4. Compare the refusal: AWS answers the InvalidS3Bucket-class error naming the missing bucket; the emulator never reaches this call.
