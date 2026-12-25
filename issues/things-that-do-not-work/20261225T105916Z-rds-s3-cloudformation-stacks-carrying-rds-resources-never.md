Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative
Issue-Key: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative|_assert_add_role_never_accepted#13|Timeout|assert code == "InvalidParameterValue", f"expected InvalidParameterValue for a mistrusted role, got {code}: {exc}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 311fedcd6186988f3967b19a2454ef8277d39615

# rds__s3: CloudFormation stacks carrying RDS resources never reach a terminal status, so two RDS negative checks are killed at their 60s budget

> _Note: this issue was identified against the code base at commit `311fedcd6186988f3967b19a2454ef8277d39615`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new causes, both grounded in checks killed at the per-check budget while waiting for a CloudFormation stack that declares RDS resources to settle.

Cause 1 of 2 — a stack declaring an Aurora PostgreSQL DB cluster plus two IAM roles with the same S3 policy never settles, so AddRoleToDBCluster's trust differential is never graded. Failing check: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative.
AWS: recorded behavior only — the recording has CreateStack over AWS::RDS::DBCluster + AWS::IAM::Role reach CREATE_COMPLETE, after which AddRoleToDBCluster(FeatureName=s3Import) accepts the role trusting rds.amazonaws.com (the association settles ACTIVE) and refuses the role that does not trust it. The requirement is that the stack reaches a terminal status so the association calls can be made.
Emulator: 'Error: Check timed out after 60.0s' — the stack never reaches a terminal status, so neither the accepted association nor the refusal is ever observed.

Cause 2 of 2 — a stack declaring an AWS::RDS::DBInstance with its snapshot-export role and bucket never settles, so StartExportTask's missing-destination-bucket refusal is never graded. Failing check: rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.
AWS: recorded behavior only — the recording has the stack reach CREATE_COMPLETE, the instance become available, and StartExportTask against a bucket that does not exist be refused (InvalidS3BucketFault) while the same call against the deployed bucket is accepted.
Emulator: 'Error: the check timed out: its process outlived its 60s budget and was killed' — no terminal stack status, so the refusal is never reached.

Why: a client that provisions RDS through CloudFormation — the ordinary way these resources are created — has no way to learn that provisioning finished: DescribeStacks never leaves its in-progress status and every call that depends on the provisioned cluster or instance is unreachable, so neither the IAM-trust rule on AddRoleToDBCluster nor the export-bucket validation on StartExportTask can be exercised at all.

Fix: the CloudFormation stack-creation path for RDS resource types (AWS::RDS::DBCluster and AWS::RDS::DBInstance provisioning must drive the stack to a terminal status) and the rds state those resources are created in. Many open issues record Cause 2's check against earlier commits, most recently 20261224T151410Z-rds-s3-a-cloudformation-stack-holding-an-aws-822be3.md and 20261224T073038Z-rds-s3-a-cloudformation-stack-carrying-rds-resources.md; none carries this run's replay keys, and none covers Cause 1's DB-cluster/AddRoleToDBCluster scenario.

Traces: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative, rds__s3.cfn-deploy-rds-s3-export-bucket-missing-negative.

## Evidence
Cause 1 — Expected: CreateStack over AWS::RDS::DBCluster + two AWS::IAM::Role reaches CREATE_COMPLETE; AddRoleToDBCluster(FeatureName='s3Import') with the rds.amazonaws.com-trusting role settles ACTIVE and the non-trusting role is refused. Actual: 'Error: Check timed out after 60.0s'.
Cause 2 — Expected: CreateStack over AWS::RDS::DBInstance + export role + bucket reaches CREATE_COMPLETE and StartExportTask to a non-existent bucket is refused. Actual: 'Error: the check timed out: its process outlived its 60s budget and was killed'.
In both, the stack never reaches any terminal status, so every assertion past the wait is unreached.

## Steps to Reproduce
1. cloudformation.CreateStack with a template declaring AWS::RDS::DBCluster (Cause 1) or AWS::RDS::DBInstance (Cause 2) together with its IAM role(s) and S3 bucket.
2. Poll DescribeStacks for a terminal StackStatus.
Observed: the stack never leaves its in-progress status; the check is killed at its 60s budget before AddRoleToDBCluster / StartExportTask can be called.
