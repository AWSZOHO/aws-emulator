Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative
Issue-Key: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative|_assert_add_role_never_accepted#13|Timeout|assert code == "InvalidParameterValue", f"expected InvalidParameterValue for a mistrusted role, got {code}: {exc}"
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.s3#AmazonS3
Issue-Commit: 0db50414e9711dc96558eaa14222e88633ea8f63

# rds__s3: the CFN-deployed Aurora cluster + AddRoleToDBCluster(s3Import) feature-role chain never settles, so the mistrusted-role rejection check reaches no verdict at the 60 s cap

> _Note: this issue was identified against the code base at commit `0db50414e9711dc96558eaa14222e88633ea8f63`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddRoleToDBCluster

## Description
Cause 1 of 1: the positive control of the feature-role check — a CloudFormation-deployed Aurora PostgreSQL DBCluster plus a correctly-trusted IAM role attached with AddRoleToDBCluster(FeatureName=s3Import) that settles ACTIVE — never completes, so the check makes no progress and is killed at the per-check 60 s cap without ever exercising the mistrusted-role refusal it exists to grade. Failing check: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative.

AWS: Smithy (rds) models AddRoleToDBCluster(DBClusterIdentifier required, RoleArn required @pattern ^arn:aws[a-z-]*:iam::[0-9]*:role/.*$, FeatureName) with errors DBClusterNotFoundFault (404), DBClusterRoleAlreadyExistsFault (400), DBClusterRoleQuotaExceededFault (400), InvalidDBClusterStateFault (400). AWS additionally refuses a role the feature cannot assume with 400 InvalidParameterValue whose message is the fixed sentence 'IAM role ARN value is invalid or does not include the required permissions for: AWS_ROLE_INTEGRATION' — the only variable part is the feature token after the colon (here AWS_ROLE_INTEGRATION); the ARN and cluster id are NOT part of the text. For a role that DOES trust rds.amazonaws.com, AddRoleToDBCluster is accepted and DescribeDBClusters reports the role under AssociatedRoles with Status transitioning to ACTIVE. The acceptance/activation timing is recorded behavior only: the recording shows acceptance after a short IAM propagation lag and ACTIVE shortly after.

Emulator: the chain never reaches the verdict. CreateStack is accepted, but the check never gets past the stack-plus-positive-control phase: it is killed with 'Error: Check timed out after 60.0s' having produced no assertion, so AssociatedRoles is never read and the refusal for the ec2.amazonaws.com-trusting role is never graded. Hypothesis: either the AWS::RDS::DBCluster stack never reaches CREATE_COMPLETE (or reaches it without a cluster existing in RDS), or AddRoleToDBCluster keeps answering 400 InvalidParameterValue for the correctly-trusted role so the acceptance retry loop never terminates — both leave the chain unsettled. Related open issues describe neighbouring causes but carry other checks' keys: 20261102T114105Z-rds-secretsmanager-a-cloudformation-created-aws-rds-dbcluster.md (a CREATE_COMPLETE AWS::RDS::DBCluster does not exist in RDS) and 20261209T121106Z-rds-describedbclusters-readback-of-a-feature-role-cluster-answers.md (DescribeDBClusters on a feature-role cluster answers 404).

Why: a client that attaches an S3 import/export role to an Aurora cluster cannot tell a working association from a broken one — the correctly-trusted role never becomes ACTIVE, so no S3 import/export is reachable, and the security-relevant refusal (a role that does not trust rds.amazonaws.com must be rejected with InvalidParameterValue and must never appear in AssociatedRoles) is untestable. A permissive emulator here would silently accept a mistrusted role and nothing would catch it.

Fix: the rds AddRoleToDBCluster handler and the DBCluster AssociatedRoles state it writes (acceptance of a role trusting rds.amazonaws.com, Status progression to ACTIVE, and the InvalidParameterValue refusal with AWS's AWS_ROLE_INTEGRATION sentence for a role that does not), together with the CloudFormation AWS::RDS::DBCluster resource provider that must leave a real, describable cluster behind at CREATE_COMPLETE.

Traces: rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative.

## Evidence
Expected (AWS): CreateStack with AWS::S3::Bucket + two AWS::IAM::Role (one trusting rds.amazonaws.com, one trusting ec2.amazonaws.com, same S3 policy) + AWS::RDS::DBCluster (Engine aurora-postgresql) reaches CREATE_COMPLETE and exports both role ARNs; AddRoleToDBCluster(DBClusterIdentifier=<cluster>, RoleArn=<good role>, FeatureName='s3Import') is accepted (possibly after a short propagation lag answering 400 InvalidParameterValue) and DescribeDBClusters shows that role under AssociatedRoles with Status 'ACTIVE'; AddRoleToDBCluster with the ec2-trusting role answers 400 InvalidParameterValue, message exactly 'IAM role ARN value is invalid or does not include the required permissions for: AWS_ROLE_INTEGRATION', on every retry, and that ARN never appears in AssociatedRoles.

Actual (emulator): the check produces no assertion at all — the suite reports '[mismatch] rds__s3.cfn-deploy-rds-cluster-missing-iam-trust-negative / Error: Check timed out after 60.0s'. The stack-plus-positive-control phase never settles inside the cap, so neither the ACTIVE status of the correctly-trusted role nor the InvalidParameterValue refusal (status, code and message) of the mistrusted role is ever observed.

## Steps to Reproduce
1. CreateStack (CAPABILITY_NAMED_IAM) with: an AWS::S3::Bucket; GoodTrustRole (AssumeRolePolicyDocument Principal Service rds.amazonaws.com) and BadTrustRole (Principal Service ec2.amazonaws.com), both with s3:GetObject/PutObject/ListBucket on the bucket; and an AWS::RDS::DBCluster (Engine aurora-postgresql, MasterUsername dbadmin). Poll DescribeStacks for CREATE_COMPLETE and read the GoodRoleArn/BadRoleArn outputs.
2. Call AddRoleToDBCluster(DBClusterIdentifier=<cluster id>, RoleArn=<GoodRoleArn>, FeatureName='s3Import'), retrying while it answers 400 InvalidParameterValue. AWS accepts it within the propagation lag.
3. Poll DescribeDBClusters(DBClusterIdentifier=<cluster id>) until the role's AssociatedRoles entry reaches Status 'ACTIVE'.
4. Call AddRoleToDBCluster with <BadRoleArn> repeatedly and assert each call answers 400 InvalidParameterValue with message 'IAM role ARN value is invalid or does not include the required permissions for: AWS_ROLE_INTEGRATION'.
5. Assert <BadRoleArn> is absent from DescribeDBClusters AssociatedRoles. Against the emulator steps 2-5 are never reached: the check is killed at the 60 s cap.
