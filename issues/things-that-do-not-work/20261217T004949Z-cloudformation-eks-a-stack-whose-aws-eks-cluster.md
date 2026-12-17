Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__eks.deploy-eks-cluster-scaling-tier-outside-enum-rejected
Issue-Key: cloudformation__eks.deploy-eks-cluster-scaling-tier-outside-enum-rejected|run#13|AssertionError|assert len(rows) == 1, f"the out-of-enum tier yields one validation error, got {rows!r}"
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 689b336570c688e311ede05a6772d3f2d0fe0a33

# cloudformation__eks: a stack whose AWS::EKS::Cluster names an out-of-enum ControlPlaneScalingConfig.Tier rolls back but DescribeEvents emits no VALIDATION_ERROR OperationEvent, so nothing says which property was refused

> _Note: this issue was identified against the code base at commit `689b336570c688e311ede05a6772d3f2d0fe0a33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEvents

## Description
ONE net-new root cause in the CloudFormation emulator's early-validation reporting for EKS resources.

Cause 1 of 1: CloudFormation's DescribeEvents produces no EventType=VALIDATION_ERROR OperationEvent for a template property that fails enum validation.
AWS:      recorded behavior only for the event payload (CloudFormation's DescribeEvents returns OperationEvents; the early-validation results it carries are not in DescribeStackEvents). When an AWS::EKS::Cluster resource is submitted with ControlPlaneScalingConfig.Tier outside the modelled enum (EKS's Smithy ControlPlaneScalingConfig.tier; 'standard' is the legal tier), the stack ends ROLLBACK_COMPLETE AND DescribeEvents carries EXACTLY ONE OperationEvent with EventType 'VALIDATION_ERROR' for that resource: LogicalResourceId = the cluster's logical id, ValidationName 'PROPERTY_VALIDATION', ValidationStatus 'FAILED', ValidationFailureMode 'FAIL', ValidationPath '/Resources/<LogicalId>/Properties/ControlPlaneScalingConfig/Tier', and a ValidationStatusReason that OPENS with "<value> is not a valid enum value." and goes on to list the legal tier 'standard'. The fixed text is "is not a valid enum value." plus the enumeration of legal values; the variable parts are the refused value, the logical id and the property path, all taken from the submitted template. The refused stack also provisions nothing (ListStackResources is empty) and no cluster exists in EKS.
Emulator: the stack DOES end ROLLBACK_COMPLETE and provisions nothing, but DescribeEvents returns no VALIDATION_ERROR OperationEvent at all — the validation-row list is EMPTY ([]), so there is no LogicalResourceId, no ValidationName/Status/FailureMode, no ValidationPath and no reason text anywhere in the response.
Why:      ROLLBACK_COMPLETE on its own tells a client only that the deployment failed. The VALIDATION_ERROR OperationEvent is the only place CloudFormation says WHICH property of WHICH resource was rejected and WHY; CI, `cdk deploy`/`cfn diagnose` output and any human reading the console rely on it. Without it an enum typo in a nested property is an opaque rollback with no actionable diagnosis.
Fix:      the CloudFormation crate's DescribeEvents handler and the operation-event state it reads — the resource-property validation pass that already refuses the stack must RECORD an OperationEvent of EventType VALIDATION_ERROR (ValidationName PROPERTY_VALIDATION, ValidationStatus FAILED, ValidationFailureMode FAIL, ValidationPath pointing at the offending property, ValidationStatusReason naming the refused value and the legal values) and DescribeEvents must serialize those members.
Traces:   cloudformation__eks.deploy-eks-cluster-scaling-tier-outside-enum-rejected (the check's positive control — the identical template at Tier 'standard' reaching CREATE_COMPLETE — is not reached, so it is not part of this report).

## Evidence
Suite simparity-behavioral-aws-v1: 365/441 passed; cloudformation__eks 3/9 with 6 failures, five of which the report marks "OWNED by" existing issues; this is the only net-new one.

[mismatch] cloudformation__eks.deploy-eks-cluster-scaling-tier-outside-enum-rejected
  File "check_cloudformation__eks_deploy_eks_cluster_scaling_tier_outside_enum_rejected.py", line 268, in run
    assert len(rows) == 1, f"the out-of-enum tier yields one validation error, got {rows!r}"
  AssertionError: the out-of-enum tier yields one validation error, got []

The assertion that precedes it PASSED: the stack created with ControlPlaneScalingConfig.Tier = 'tier-3xl' ended ROLLBACK_COMPLETE. rows comes from validation_rows(), which pages cf.describe_events(StackName=...)['OperationEvents'] and keeps rows with EventType == 'VALIDATION_ERROR', projecting (LogicalResourceId, ValidationName, ValidationStatus, ValidationFailureMode, ValidationStatusReason, ValidationPath).

Expected (AWS): exactly one such row = ('Cluster', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', <reason starting "tier-3xl is not a valid enum value." and mentioning 'standard'>, '/Resources/Cluster/Properties/ControlPlaneScalingConfig/Tier').
Actual (emulator): zero VALIDATION_ERROR OperationEvents — DescribeEvents reports nothing about the refused property.

## Steps to Reproduce
Boot the emulator and point boto3 cloudformation, eks and ec2 clients at it.
1. Deploy a network stack giving a VPC and two subnets in two distinct AZs (CAPABILITY_IAM).
2. cf.create_stack with a template whose only resource is AWS::EKS::Cluster with Properties including ResourcesVpcConfig over those subnets, AccessConfig {AuthenticationMode: API}, UpgradePolicy {SupportType: STANDARD} and ControlPlaneScalingConfig {Tier: 'tier-3xl'} (an out-of-enum tier).
3. Wait for the stack to settle: it ends ROLLBACK_COMPLETE (this already matches).
4. Page cf.describe_events(StackName=<that stack>)['OperationEvents'] and keep rows with EventType == 'VALIDATION_ERROR'.
   Expect: exactly one row with LogicalResourceId 'Cluster', ValidationName 'PROPERTY_VALIDATION', ValidationStatus 'FAILED', ValidationFailureMode 'FAIL', ValidationPath '/Resources/Cluster/Properties/ControlPlaneScalingConfig/Tier' and a ValidationStatusReason beginning "tier-3xl is not a valid enum value." that also names 'standard'.
   Observed: no VALIDATION_ERROR events at all.
5. cf.list_stack_resources on the refused stack is empty and eks.describe_cluster for its cluster name 404s — both already match.
Replay cloudformation__eks.deploy-eks-cluster-scaling-tier-outside-enum-rejected to confirm.
