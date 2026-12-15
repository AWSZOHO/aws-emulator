Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pcs.compute-node-group-and-queue-lifecycle pcs.delete-dependents-out-of-order-conflict-rejected
Issue-Shape-Id: com.amazonaws.pcs#AWSParallelComputingService
Issue-Key: iam|AttachRolePolicy|NoSuchEntity
Issue-Finder-Service: com.amazonaws.pcs#AWSParallelComputingService
Issue-Trace-Services: com.amazonaws.pcs#AWSParallelComputingService
Issue-Commit: 4347dcc033acb55d68c7ffcdd3b2b45fd62d40eb

# pcs: both compute-node-group checks cannot start — IAM AttachRolePolicy answers 404 NoSuchEntity for the published AWS-managed policy arn:aws:iam::aws:policy/AWSPCSComputeNodePolicy

> _Note: this issue was identified against the code base at commit `4347dcc033acb55d68c7ffcdd3b2b45fd62d40eb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachRolePolicy

## Description
REOPENS 20261208T000821Z-sagemaker-the-hyperpod-cluster-node-lifecycle-check-cannot.md: its fix left the call refused. That issue (Issue-Key iam|AttachRolePolicy|NoSuchEntity) required the emulator's IAM AWS-managed-policy catalog to publish the aws-namespace policies at their documented paths and required AttachRolePolicy never to classify a policy published in that namespace as NoSuchEntity; it was resolved for the SageMaker entries, but the same catalog gap is still present for the rest of the namespace — arn:aws:iam::aws:policy/AWSPCSComputeNodePolicy, the policy AWS documents for an AWS PCS compute node group's instance-profile role, is still refused 404 NoSuchEntity. This is not described as a new defect.

Cause 1 of 1: AttachRolePolicy refuses the published AWS-managed policy AWSPCSComputeNodePolicy as a non-existent entity, so no PCS compute-node instance profile can be built and neither PCS node-group/queue check reaches a single PCS assertion. Failing check ids: pcs.compute-node-group-and-queue-lifecycle, pcs.delete-dependents-out-of-order-conflict-rejected.

AWS: Smithy (iam) AttachRolePolicy takes RoleName (@required, roleNameType, @length 1-64, @pattern ^[\w+=,.@-]+$) and PolicyArn (@required, arnType, @length 20-2048), and answers HTTP 200 with an empty body when the ARN names an existing, attachable policy. Its modeled errors are InvalidInputException (400/InvalidInput), LimitExceededException (409/LimitExceeded), NoSuchEntityException (404/NoSuchEntity), PolicyNotAttachableException (400/PolicyNotAttachable), UnmodifiableEntityException (400/UnmodifiableEntity), ServiceFailureException (500/ServiceFailure). NoSuchEntity is reserved for a PolicyArn that resolves to NO policy; its message template is `Policy <PolicyArn> does not exist or is not attachable.` — fixed text `Policy ` + ` does not exist or is not attachable.`, with the request's PolicyArn as the only variable part. AWSPCSComputeNodePolicy IS published by AWS in the aws namespace at the root path (arn:<partition>:iam::aws:policy/AWSPCSComputeNodePolicy, no /service-role/ segment) and is the managed policy AWS's PCS documentation attaches to the IAM role behind a compute node group's iamInstanceProfileArn, so this attach answers 200 and ListAttachedRolePolicies then lists it.

Emulator: the attach is refused HTTP 404, error code NoSuchEntity, message `Policy arn:aws:iam::aws:policy/AWSPCSComputeNodePolicy does not exist or is not attachable.` The ARN is well-formed and correct, so the emulator's AWS-managed-policy catalog simply has no entry for it and the attach path classifies catalog-absence as entity-absence. The same two checks create the role and (in one case) a role inline policy successfully immediately before, which isolates this to the catalog's contents rather than the role plane.

Why: a client cannot provision a PCS compute-node instance profile the way AWS documents it; the refusal claims a published ARN does not exist, pointing the user at a non-existent typo. Because the profile is never provisioned, everything the two checks exist to verify is unreachable and no verdict is reached on it: the CreateComputeNodeGroup ValidationException for a role that breaks the AWSPCS naming rule (message `AWS PCS can't access a role associated with the instance profile because the role ARN is invalid. For more information, see CreateComputeNodeGroup or UpdateComputeNodeGroup in the API reference.`) and the absence of that node group afterwards; the ACTIVE node group echoing subnetIds, iamInstanceProfileArn and scalingConfiguration; the ACTIVE queue carrying its computeNodeGroupConfigurations; the repeat-delete ResourceNotFoundException; and the out-of-order ConflictException refusals for DeleteComputeNodeGroup while a queue uses the group and DeleteCluster while an ACTIVE queue and node group remain.

Fix: the IAM AWS-managed-policy catalog that the AttachRolePolicy handler resolves PolicyArn against — it must publish the aws-namespace PCS policies at their documented paths, including AWSPCSComputeNodePolicy at the root path, so an attach of a published ARN is never classified NoSuchEntity (and the policy is then resolvable by GetPolicy/ListAttachedRolePolicies/DetachRolePolicy). Related open issues report the identical catalog gap for other published policies (20261130T143536Z-cloudformation-s3-sqs-cdk-bootstrap-fails-at-deploymentactionrole.md and siblings for AWSCloudFormationReadOnlyAccess; 20261211T194948Z-iam-aws-managed-policy-catalog-and-service-last-accessed.md for stale catalog metadata) and the inverse over-permissive branch (20261127T173710Z-iam-five-refusals-the-control-plane-never-performs.md, cause 1: unknown aws-namespace ARNs accepted with 200); none of them names this policy or carries these checks' replay keys.

Traces: pcs.compute-node-group-and-queue-lifecycle, pcs.delete-dependents-out-of-order-conflict-rejected.

## Evidence
From one replay of simparity-behavioral-aws-v1 against the booted emulator; both checks are listed under the service heading `### pcs`. Role and profile names are per-run values, not requirements.

[error] pcs.compute-node-group-and-queue-lifecycle
  botocore.errorfactory.NoSuchEntityException: An error occurred (NoSuchEntity) when calling the AttachRolePolicy operation: Policy arn:aws:iam::aws:policy/AWSPCSComputeNodePolicy does not exist or is not attachable.

[error] pcs.delete-dependents-out-of-order-conflict-rejected
  botocore.errorfactory.NoSuchEntityException: An error occurred (NoSuchEntity) when calling the AttachRolePolicy operation: Policy arn:aws:iam::aws:policy/AWSPCSComputeNodePolicy does not exist or is not attachable.

Both checks reach this through the same instance-profile helper: create_role (trust policy allowing sts:AssumeRole to Service ec2.amazonaws.com) -> HTTP 200, then attach_role_policy(PolicyArn='arn:aws:iam::aws:policy/AWSPCSComputeNodePolicy').

Expected (AWS): HTTP 200 with an empty AttachRolePolicyResponse; iam.list_attached_role_policies then lists AWSPCSComputeNodePolicy. NoSuchEntity with `Policy <PolicyArn> does not exist or is not attachable.` is correct ONLY for a PolicyArn naming no published/attachable policy.
Actual (emulator): HTTP 404, error code NoSuchEntity, that message with the published ARN substituted.

Consequence: neither check reaches CreateComputeNodeGroup, CreateQueue, or any delete-ordering call, so the PCS node-group naming-rule ValidationException, the ACTIVE node-group/queue field echoes, the repeat-delete ResourceNotFoundException and the two out-of-order ConflictException refusals are all unverified.

## Steps to Reproduce
Against the booted emulator with boto3 pointed at it:
1. iam.create_role(RoleName='AWSPCS-<any>', AssumeRolePolicyDocument=<trust policy allowing sts:AssumeRole to Service ec2.amazonaws.com>) — observed HTTP 200.
2. iam.attach_role_policy(RoleName=<that role>, PolicyArn='arn:aws:iam::aws:policy/AWSPCSComputeNodePolicy').
   Expected: HTTP 200, empty body; iam.list_attached_role_policies(RoleName=<that role>) then lists AWSPCSComputeNodePolicy, and iam.get_policy on that ARN resolves it.
   Observed: HTTP 404, code NoSuchEntity, message 'Policy arn:aws:iam::aws:policy/AWSPCSComputeNodePolicy does not exist or is not attachable.'
3. Replay pcs.compute-node-group-and-queue-lifecycle and pcs.delete-dependents-out-of-order-conflict-rejected; once the attach succeeds, confirm each check proceeds past the instance-profile setup into CreateCluster/CreateComputeNodeGroup/CreateQueue and reaches its own assertions (naming-rule ValidationException text, ACTIVE node group and queue field echoes, ResourceNotFoundException on repeat delete, ConflictException on out-of-order deletes).
