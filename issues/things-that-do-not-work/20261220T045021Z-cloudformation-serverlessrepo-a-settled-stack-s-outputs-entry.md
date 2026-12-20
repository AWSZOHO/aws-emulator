Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__serverlessrepo.deploy-cfn-serverlessrepo-application-round-trip-and-delete
Issue-Key: cloudformation__serverlessrepo.deploy-cfn-serverlessrepo-application-round-trip-and-delete|stack_outputs#11|KeyError|return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.serverlessapplicationrepository#ServerlessApplicationRepository
Issue-Commit: 84ac47bce046c7a13e4529b856e5c9f518b4fd7e

# cloudformation__serverlessrepo: a settled stack's Outputs entry is served without OutputValue, so the stack's outputs cannot be read

> _Note: this issue was identified against the code base at commit `84ac47bce046c7a13e4529b856e5c9f518b4fd7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
One net-new root cause, grounded in a failing behavioral check this report marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: DescribeStacks on a settled stack that declares two Outputs — one `Ref` of an AWS::ServerlessRepo::Application and one `Fn::GetAtt App.CreationTime` — returns an Outputs list in which an entry carries `OutputKey` but NO `OutputValue`, so a client reading the stack's outputs as a key/value map fails on the missing member.
  AWS: Smithy (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json): Stack.Outputs is a list of Output, whose members are OutputKey, OutputValue, Description and ExportName. AWS resolves every declared Output before a stack reaches CREATE_COMPLETE: either the Output's value resolves and the entry is reported with both OutputKey and OutputValue, or the template reference does not resolve and the stack never settles successfully at all (an unsupported attribute is a template/validation failure, not a settled stack with a valueless output). Recorded behavior for this template: the stack reaches CREATE_COMPLETE and both outputs come back with values — `AppRef` the application's ApplicationId ARN, `AppCreationTime` the same string GetApplication reports as CreationTime.
  Emulator: the stack settles, but DescribeStacks' Outputs contains an entry with no `OutputValue`, so the check's `{o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])}` raises `KeyError: 'OutputValue'`.
  Why: a client cannot read any of the stack's outputs — the standard key/value comprehension over Stack.Outputs raises instead of yielding the stack's contract with its consumers. Worse, a settled CREATE_COMPLETE stack asserts that everything it declared resolved; an output with no value silently breaks that invariant, so cross-stack wiring (Ref/GetAtt plumbed through Outputs, and anything exported) reads as present-but-empty rather than failing where it actually went wrong.
  Fix: the Outputs resolution and serialization on the stack-provisioning path — an Output whose Value cannot be resolved (here the AWS::ServerlessRepo::Application GetAtt attribute) must fail the stack rather than be emitted as an entry without OutputValue, and a resolved one must be serialized with its value.
  Note: the fixed issue 20261109T223435Z-cloudformation-serverlessrepo-cloudformation-does-not-register-aws-serverlessrepo.md covered the type not being registered at all; the type now provisions and the stack settles, so this is the next divergence on the same check rather than that refusal returning.

Traces: behavioral check cloudformation__serverlessrepo.deploy-cfn-serverlessrepo-application-round-trip-and-delete (its `stack_outputs` helper, line 111, called from run() line 189).

## Evidence
Behavioral check cloudformation__serverlessrepo.deploy-cfn-serverlessrepo-application-round-trip-and-delete [error], replayed against the emulator.

Template: one `AWS::ServerlessRepo::Application` (Author/Description/HomePageUrl/Name/SpdxLicenseId Apache-2.0) with Outputs `AppRef: {Ref: App}` and `AppCreationTime: {Fn::GetAtt: [App, CreationTime]}`.

Failing step: DescribeStacks(StackName=<stack id>) immediately after the stack settles.
  Expected (AWS): every Outputs entry carries both `OutputKey` and `OutputValue` — `AppRef` = the application's ApplicationId ARN, `AppCreationTime` = the same CreationTime string GetApplication returns for that ApplicationId.
  Actual (emulator): an Outputs entry is returned with `OutputKey` but without `OutputValue`.
  Failure text: `File "check_cloudformation__serverlessrepo_deploy_cfn_serverlessrepo_application_round_trip_and_delete.py", line 189, in run / outputs = stack_outputs(cfn, stack_id) / line 111, in stack_outputs / return {o["OutputKey"]: o["OutputValue"] for o in stack.get("Outputs", [])} / KeyError: 'OutputValue'`.

The application id, stack id and creation timestamp in the run are per-run values; the requirement is that a settled stack reports each declared Output with an OutputValue (or does not settle successfully at all).

## Steps to Reproduce
1. CreateStack with a template whose only resource is an `AWS::ServerlessRepo::Application` (Author, Description, HomePageUrl, Name, SpdxLicenseId "Apache-2.0") and whose Outputs are `AppRef: {"Ref": "App"}` and `AppCreationTime: {"Fn::GetAtt": ["App", "CreationTime"]}`.
2. Wait for the stack to reach CREATE_COMPLETE.
3. DescribeStacks(StackName=<stack id>) and read Stacks[0].Outputs. Observe an entry with `OutputKey` and no `OutputValue`; AWS reports both for every declared output of a settled stack.
4. Re-replay behavioral check cloudformation__serverlessrepo.deploy-cfn-serverlessrepo-application-round-trip-and-delete to confirm the fix (it then compares `AppRef` against the SAR ApplicationId and `AppCreationTime` against GetApplication's CreationTime, and checks the application is gone from SAR after DeleteStack).
