Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iam__ssm.stackset-parameter-overrides-survive-a-stack-set-parameter-update
Issue-Key: cloudformation__iam__ssm.stackset-parameter-overrides-survive-a-stack-set-parameter-update|run#20|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 292ad9845cdf85b9d3c5d2bc2a0d406f3358a3e5

# DescribeStackInstance ParameterOverrides omits each Parameter's UsePreviousValue member

> _Note: this issue was identified against the code base at commit `292ad9845cdf85b9d3c5d2bc2a0d406f3358a3e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackInstance

## Description
Cause 1 of 1: DescribeStackInstance returns StackInstance.ParameterOverrides, but each Parameter inside it carries only ParameterKey and ParameterValue — the modeled UsePreviousValue member is dropped. Failing check id: cloudformation__iam__ssm.stackset-parameter-overrides-survive-a-stack-set-parameter-update.

AWS: Smithy com.amazonaws.cloudformation#StackInstance declares ParameterOverrides targeting the Parameters list of com.amazonaws.cloudformation#Parameter, whose members are ParameterKey, ParameterValue, UsePreviousValue (boolean) and ResolvedValue. On the DescribeStackInstance read path AWS serializes, for every parameter override recorded against the instance, ParameterKey, ParameterValue and UsePreviousValue; UsePreviousValue is the flag the CreateStackInstances/UpdateStackInstances caller supplied for that override and is serialized as false when the caller supplied a literal ParameterValue instead of asking for the previous value. ResolvedValue is only returned for Systems Manager parameter types in the template, so a plain String parameter override round-trips as exactly those three members.

Emulator: for a self-managed stack set with two instances — one created with no ParameterOverrides and one created with ParameterOverrides=[{ParameterKey: Note, ParameterValue: <override>}] — DescribeStackInstance for the non-overridden instance correctly returns an empty ParameterOverrides, but for the overridden instance it returns a single Parameter carrying only ParameterKey and ParameterValue. The replay captured the override pair as ([], [(('ParameterKey','Note'), ('ParameterValue','override-<generated>'))]) where AWS returns ([], [(('ParameterKey','Note'), ('ParameterValue','override-<generated>'), ('UsePreviousValue', False))]). The generated override value and the parameter name are per-run values; the requirement is that the third member is present and is the boolean the override was created with.

Why: a client that reads back an instance's ParameterOverrides to reconstruct the override set it must resubmit on a later UpdateStackInstances cannot tell whether an override asked for the previous value or pinned a literal one. Because the member is simply absent rather than false, an SDK consumer gets no key at all and must special-case a Parameter shape AWS never returns; code that round-trips the read-back overrides straight back into UpdateStackInstances loses the flag, and code that compares a desired override set against the live one reports a spurious difference on every override.

Fix: the DescribeStackInstance handler's StackInstance projection / Parameter serializer for ParameterOverrides, and, if the flag is not retained, the stack-instance state that records each override so UsePreviousValue survives from CreateStackInstances/UpdateStackInstances to the read path.

Related but not covering this: open issue 20261209T114523Z-cloudformation-stackset-and-stack-read-paths-omit-modeled-output.md Cause 1 reports DescribeStackInstance omitting StackInstance.ParameterOverrides and OrganizationalUnitId wholesale. That is a different defect — ParameterOverrides is now emitted; what is missing here is the UsePreviousValue member of each Parameter inside it.

Traces: cloudformation__iam__ssm.stackset-parameter-overrides-survive-a-stack-set-parameter-update.

## Evidence
Check cloudformation__iam__ssm.stackset-parameter-overrides-survive-a-stack-set-parameter-update [mismatch].

AssertionError raised at the check's ParameterOverrides comparison:
  AssertionError: DescribeStackInstance ParameterOverrides for (us-west-2, us-east-1) are ([], [(('ParameterKey', 'Note'), ('ParameterValue', 'override-ce23d68618b2'))])

Expected (AWS):
  ([], [(('ParameterKey', 'Note'), ('ParameterValue', '<override>'), ('UsePreviousValue', False))])
Actual (emulator):
  ([], [(('ParameterKey', 'Note'), ('ParameterValue', '<override>'))])

The instance without overrides matches (empty list). Only the overridden instance diverges, and only by the missing UsePreviousValue member; the parameter name 'Note' is the template's parameter key and 'override-ce23d68618b2' is a per-run generated value, not part of the requirement.

Everything preceding the comparison succeeded: CreateStackSet, both CreateStackInstances operations reached SUCCEEDED, and the SSM parameters read back as (base, override), proving the override was applied to state — it is the read-path projection of the override that is incomplete.

Smithy: com.amazonaws.cloudformation#StackInstance.ParameterOverrides -> Parameters -> Parameter{ParameterKey, ParameterValue, UsePreviousValue (boolean), ResolvedValue (read-only, SSM parameter types only)}.

## Steps to Reproduce
1. Boot the emulator from this checkout and run the behavioral suite.
2. Replay check cloudformation__iam__ssm.stackset-parameter-overrides-survive-a-stack-set-parameter-update, or reproduce by hand:
   a. Create the self-managed administration/execution IAM roles the check provisions.
   b. CreateStackSet with PermissionModel=SELF_MANAGED and a template declaring String parameters ParamName and Note plus one AWS::SSM::Parameter whose Value is {"Ref": "Note"}; pass Parameters=[ParamName=<name>, Note=<base>].
   c. CreateStackInstances for the caller account in region A with ParameterOverrides=[] and wait for SUCCEEDED.
   d. CreateStackInstances for the same account in region B with ParameterOverrides=[{ParameterKey: 'Note', ParameterValue: '<override>'}] and wait for SUCCEEDED.
   e. Call DescribeStackInstance(StackSetName=<name>, StackInstanceAccount=<account>, StackInstanceRegion=<region B>) and inspect StackInstance.ParameterOverrides.
3. Observe the single override Parameter carries only ParameterKey and ParameterValue; AWS additionally returns UsePreviousValue=false.
