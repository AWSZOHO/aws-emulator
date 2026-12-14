Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative
Issue-Key: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative|_assert_add_role_never_accepted#13|Timeout|assert code == "InvalidParameterValue", f"expected InvalidParameterValue for a mistrusted role, got {code}: {exc}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: a58c4ff28a6c7fb6e22e9786d31eed5356d021e1

# rds__s3: the Aurora feature-role trust check reaches no verdict — the AWS::RDS::DBCluster stack plus AddRoleToDBCluster never settle inside the check's budget, so the mistrusted-role refusal is never served

> _Note: this issue was identified against the code base at commit `a58c4ff28a6c7fb6e22e9786d31eed5356d021e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddRoleToDBCluster

## Description
One net-new cause on one service (rds__s3). Cause 1 of 1: the whole CloudFormation-deployed Aurora feature-role trust scenario never reaches a verdict — the check is killed at the per-check cap (60.0s) while still waiting on the deploy/role chain, so neither the positive control (a role trusting rds.amazonaws.com activating) nor the negative (a role trusting ec2.amazonaws.com being refused) is ever observed. Failing check id: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative.

AWS: the scenario is three modelled steps in sequence. (1) CreateStack of a template holding AWS::S3::Bucket, two AWS::IAM::Role resources and an AWS::RDS::DBCluster (Engine aurora-postgresql, MasterUsername/MasterUserPassword) reaches a terminal stack status and publishes its GetAtt Arn Outputs. (2) Smithy (com.amazonaws.rds#AmazonRDSv19): AddRoleToDBCluster takes DBClusterIdentifier (required), RoleArn (required, @length 20..2048, @pattern ^arn:aws[a-z-]*:iam::[0-9]*:role/.*$) and FeatureName, and its output is Unit — a 200 carrying only the AddRoleToDBClusterResponse envelope — for a role whose trust policy admits rds.amazonaws.com; DescribeDBClusters then reports that RoleArn under DBCluster.AssociatedRoles with Status 'ACTIVE'. (3) For a role that does NOT trust rds.amazonaws.com, AddRoleToDBCluster is refused: the modelled per-operation errors (DBClusterNotFoundFault 404, DBClusterRoleAlreadyExists 400, DBClusterRoleQuotaExceeded 400, InvalidDBClusterStateFault 400) do not cover it, so this is the service-common InvalidParameterValue — recorded behavior only: HTTP 400, Error.Code 'InvalidParameterValue', Error.Message 'IAM role ARN value is invalid or does not include the required permissions for: AWS_ROLE_INTEGRATION'. That message is entirely fixed text apart from the feature-integration token after the colon, which is derived from the request's FeatureName (s3Import -> AWS_ROLE_INTEGRATION); it carries no role ARN, cluster id, account id or timestamp. The refusal is permanent: it is repeated on every retry, and the mistrusted RoleArn never appears in DBCluster.AssociatedRoles.

Emulator: the check produces no response divergence at all because it never gets that far — the suite reports 'Check timed out after 60.0s' with the run still inside the deploy/association chain. The stack create and/or the first AddRoleToDBCluster/DescribeDBClusters poll never reaches the terminal state the check polls for, so the emulator never serves the InvalidParameterValue refusal that distinguishes a mistrusted role.

Why: a client that provisions an Aurora cluster from CloudFormation and then wires an s3Import feature role gets neither outcome AWS gives it — the correctly-trusted role never settles ACTIVE, and the wrongly-trusted role is never refused with InvalidParameterValue. Deployment tooling that waits on CREATE_COMPLETE or on AssociatedRoles[].Status hangs, and code that treats the mistrusted-role InvalidParameterValue as a hard configuration error (rather than as the transient InvalidParameterValue AWS also emits during IAM/RDS propagation lag) can never reach that branch.

Fix: the CloudFormation AWS::RDS::DBCluster resource handler (reaching a terminal stack status for an aurora-postgresql cluster declared with only DBClusterIdentifier/Engine/MasterUsername/MasterUserPassword) together with the AddRoleToDBCluster handler, its trust-policy validation against the named RoleArn, and the cluster state that DescribeDBClusters reads AssociatedRoles[].Status back from.

Related open issues that do NOT cover this check: 20261209T113110Z-rds-aurora-feature-role-lifecycle-collapses-createdbcluster-refused-and.md records the same surface from the WIRE corpus (CreateDBCluster refused, AddRoleToDBCluster/RemoveRoleFromDBCluster answering DBClusterNotFoundFault) but carries none of this check's replay key and says nothing about the trust-policy refusal or the CloudFormation path; 20261204T225048Z-rds-s3-the-whole-rds-snapshot-export-to.md owns the eight snapshot-export checks only.

Traces: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative.

## Evidence
Suite report, ### rds__s3:
  [mismatch] rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative
  Error: Check timed out after 60.0s

The check never produced an assertion failure, which places the stall before its first assertion: it is still inside _deploy_cfn (CreateStack + DescribeStacks polled for CREATE_COMPLETE/CREATE_FAILED/ROLLBACK_COMPLETE/ROLLBACK_FAILED) or inside _add_role_until_accepted / _poll_role_status. No other check under ### rds__s3 that exercises this template is marked OWNED by an open issue, so no filed issue carries this replay key.

Expected (AWS):
- CreateStack of the mixed-trust template reaches CREATE_COMPLETE and publishes Outputs GoodRoleArn and BadRoleArn.
- AddRoleToDBCluster(DBClusterIdentifier=<cluster>, RoleArn=<role trusting rds.amazonaws.com>, FeatureName=s3Import) -> HTTP 200, AddRoleToDBClusterResponse envelope; DescribeDBClusters reports that role under AssociatedRoles with Status 'ACTIVE'.
- AddRoleToDBCluster with the role trusting ec2.amazonaws.com -> HTTP 400, Error.Code 'InvalidParameterValue', Error.Message 'IAM role ARN value is invalid or does not include the required permissions for: AWS_ROLE_INTEGRATION', repeated on every retry, and that RoleArn absent from DBCluster.AssociatedRoles.

Actual (emulator): no terminal stack status and no AddRoleToDBCluster verdict within the 60.0s per-check cap; the scenario is killed with nothing asserted.

## Steps to Reproduce
1. Build and boot the emulator and replay the behavioral check rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative.
2. CreateStack with CAPABILITY_IAM/CAPABILITY_NAMED_IAM over a template containing: AWS::S3::Bucket; AWS::IAM::Role 'GoodTrustRole' trusting Service rds.amazonaws.com with s3:GetObject/s3:PutObject/s3:ListBucket on the bucket; AWS::IAM::Role 'BadTrustRole' with the identical policy but trusting Service ec2.amazonaws.com; AWS::RDS::DBCluster with Engine aurora-postgresql, MasterUsername dbadmin and a MasterUserPassword parameter; Outputs GoodRoleArn/BadRoleArn via GetAtt.
3. Poll DescribeStacks for a terminal status — observe that no terminal status is reached (the emulator never settles) within the check's budget.
4. Call AddRoleToDBCluster(DBClusterIdentifier=<ClusterId>, RoleArn=<GoodRoleArn>, FeatureName='s3Import'), then DescribeDBClusters and read AssociatedRoles[].Status — AWS reaches 'ACTIVE'.
5. Call AddRoleToDBCluster with <BadRoleArn> and the same FeatureName repeatedly — AWS answers HTTP 400 InvalidParameterValue 'IAM role ARN value is invalid or does not include the required permissions for: AWS_ROLE_INTEGRATION' every time, and the ARN never appears in AssociatedRoles.
