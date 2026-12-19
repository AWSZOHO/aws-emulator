Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Key: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative|_assert_add_role_never_accepted#13|Timeout|assert code == "InvalidParameterValue", f"expected InvalidParameterValue for a mistrusted role, got {code}: {exc}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: c5173d527472636fc7504a307ca78e10e7309c09

# cloudformation/rds: stacks containing RDS resources never settle, so RDS+CFN checks are killed at their 60s budget

> _Note: this issue was identified against the code base at commit `c5173d527472636fc7504a307ca78e10e7309c09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CloudFormation stack whose template contains RDS resources (an Aurora PostgreSQL cluster, or a DB instance plus an export role/bucket/KMS key) never reaches a terminal stack status, so the deploy helper polls until the check's process is killed.

AWS: CreateStack followed by the stack-create-complete wait settles the stack at CREATE_COMPLETE (or CREATE_FAILED/ROLLBACK_COMPLETE) and publishes its Outputs; the checks then exercise the RDS behaviour they are about — AddRoleToDBCluster(s3Import) accepting the role trusting rds.amazonaws.com and refusing the one trusting ec2.amazonaws.com with `InvalidParameterValue`, and StartExportTask against a bucket that does not exist being refused with `InvalidS3BucketFault` and creating no task. Both recordings deployed the stack and then observed those refusals.

Emulator: neither check gets past the deploy: both are killed while the stack is still being polled (one reports "Check timed out after 60.0s", the other "the check timed out: its process outlived its 60s budget and was killed"), so the stack never settles and no RDS assertion is ever reached.

Why: a client cannot deploy any RDS resource through CloudFormation — CreateStack is accepted and then hangs in a non-terminal state, so every dependent output (role ARN, bucket name, DB identifier) and every downstream RDS call is unreachable.

Fix: the CloudFormation resource provisioning for RDS resource types (AWS::RDS::DBCluster / AWS::RDS::DBInstance and the resources these templates create alongside them) — the stack must reach a terminal status and publish its outputs.

Traces: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative, rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Expected: _deploy_cfn returns with the stack settled and outputs available (ExportRoleArn, ExportKmsKeyArn, GoodBucketName, DbInstanceId for the export check; the cluster id and both role names for the trust check), then the modeled refusals InvalidParameterValue / InvalidS3BucketFault are asserted.
Actual: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative — "Error: Check timed out after 60.0s"; rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative — "Error: the check timed out: its process outlived its 60s budget and was killed". Neither reached an RDS assertion.

## Steps to Reproduce
1. CreateStack with a template containing an AWS::RDS::DBCluster (Aurora PostgreSQL) plus two IAM roles, or an AWS::RDS::DBInstance plus an export role, bucket and KMS key.
2. Poll DescribeStacks for a terminal status — the stack never settles, and the caller is still polling when its budget expires.
