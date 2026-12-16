Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda.cfn-lambda-version-runtime-policy-change-refused-retained-replacement-invokes-both-then-not-found
Issue-Key: cloudformation__lambda.cfn-lambda-version-runtime-policy-change-refused-retained-replacement-invokes-both-then-not-found|_expect#20|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 4a0af041e08542af60300e46fad888546a5020c5

# cloudformation__lambda: a RuntimePolicy-only change to AWS::Lambda::Version is applied instead of being refused, so the stack reports UPDATE_COMPLETE where AWS rolls back with the AlreadyExists republish refusal

> _Note: this issue was identified against the code base at commit `4a0af041e08542af60300e46fad888546a5020c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
One net-new root cause under the service heading `cloudformation__lambda`, grounded in the single failing check there that this replay marks neither ALREADY FILED nor OWNED (every other cloudformation__lambda failure in this run is OWNED by an open issue and was skipped).

Cause 1 of 1: a stack update whose ONLY change is the `RuntimePolicy.UpdateRuntimeOn` of an already-published `AWS::Lambda::Version` resource (Auto -> FunctionUpdate), with the function's Code, Environment and the version's Description left byte-identical, must be refused by the version resource provider and must roll the whole stack back. The emulator applies it and settles the stack UPDATE_COMPLETE with no failed resource event at all. Failing check id: cloudformation__lambda.cfn-lambda-version-runtime-policy-change-refused-retained-replacement-invokes-both-then-not-found.

AWS: `AWS::Lambda::Version` has no in-place update path for an existing published version — a property change on it makes the provider publish again, and Lambda refuses because the unchanged function already carries that version. (Smithy, services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/com-amazonaws-lambda-awsgirapiservice.json: PublishVersion, POST /2015-03-31/functions/{FunctionName}/versions, success 201, modeled errors include ResourceConflictException 409 and InvalidParameterValueException 400; the version's Description is create-only, which is why a Description change replaces the resource while a RuntimePolicy change does not.) The CloudFormation-level behavior is recorded behavior only: the recorded update produces exactly one `_FAILED` event — logical id `Ver`, ResourceStatus `UPDATE_FAILED` — whose ResourceStatusReason is
  Resource handler returned message: "A version for this Lambda function exists ( <N> ). Modify the function to create a new version." (RequestToken: <uuid>, HandlerErrorCode: AlreadyExists)
The fixed text of that message is everything outside the two variable slots: `<N>` is the function's current highest published version number taken from the emulator's own state (1 in the recording, because exactly one version exists), and `<uuid>` is that update's per-request RequestToken (an 8-4-4-4-12 lowercase hex uuid), which differs on every update and is NOT part of the requirement. The stack then settles `UPDATE_ROLLBACK_COMPLETE`, the version's physical resource id stays the version-1 qualified ARN `<function arn>:1`, and GetRuntimeManagementConfig for that version still reports the pre-update UpdateRuntimeOn.

Emulator: the stack update is accepted and converges successfully. The replay reports `AssertionError: stack ended 'UPDATE_COMPLETE' (None), expected 'UPDATE_ROLLBACK_COMPLETE'; failed events: []` — DescribeStacks reaches UPDATE_COMPLETE with a null StackStatusReason and DescribeStackEvents carries no `*_FAILED` event for `Ver` or for any other resource, so neither the refusal message, its HandlerErrorCode `AlreadyExists`, nor the rollback exists. Everything before this leg matched: create reached CREATE_COMPLETE, `Ref Ver` and `GetAtt Ver.Version` were the qualified ARN and '1', the version's physical id was that ARN, and version 1 read back and invoked correctly.

Why: a client gets the opposite verdict on a template change AWS rejects. CloudFormation is the system of record for whether a change was applied; here the stack claims the new `UpdateRuntimeOn` is in effect on a published version while the published version is immutable, so a template that cannot be deployed against AWS deploys cleanly against the emulator, and the drift between the template and the real version goes unreported. It also makes the whole retained-replacement contract this check grades unverifiable: the downstream legs — a Description change under `UpdateReplacePolicy: Retain` publishing version 2 while version 1 is retained and still invocable with its own environment, the stack tracking `<function arn>:2`, ListVersionsByFunction reporting ['$LATEST','1','2'], and after DeleteStack both versions answering ResourceNotFoundException with message `Function not found: <qualified arn>` — are never reached.

Fix: the `AWS::Lambda::Version` resource provider's update path in the cloudformation service — its change planning for the `RuntimePolicy` property (which is neither an in-place-updatable nor a replacement-triggering property on a published version) and the mapping of the Lambda republish refusal onto a `Ver` UPDATE_FAILED event carrying the handler's message plus `HandlerErrorCode: AlreadyExists` and the per-request RequestToken, followed by the stack's UPDATE_ROLLBACK to UPDATE_ROLLBACK_COMPLETE with the version-1 physical id retained. Not the Lambda operation handlers: PublishVersion itself is not what the check reads. Adjacent open issues, named because a reader will find them and neither carries this check's replay key: 20261127T225047Z-cloudformation-lambda-9-net-new-causes-resource-schema.md (create-only changes planned as in-place, resource-schema validation never running) and 20261117T134237Z-cloudformation-lambda-3-causes-aws-lambda-version-is-absent-from.md (AWS::Lambda::Version missing from drift detection).

Traces: cloudformation__lambda.cfn-lambda-version-runtime-policy-change-refused-retained-replacement-invokes-both-then-not-found.

## Evidence
Behavioral suite (simparity-behavioral-aws-v1) against this checkout: Total 3423/3955 passed (86.5%); Mismatched 359, Errored 173, Skipped 0, Unloadable 0. No bootstrap signal — the emulator served, and all but one cloudformation__lambda failure is OWNED by an already-filed issue.

Failing check:
  [mismatch] cloudformation__lambda.cfn-lambda-version-runtime-policy-change-refused-retained-replacement-invokes-both-then-not-found
  AssertionError: stack ended 'UPDATE_COMPLETE' (None), expected 'UPDATE_ROLLBACK_COMPLETE'; failed events: []
  (raised at _expect(cfn, _settle(ctx, cfn, ref["stack"]), "UPDATE_ROLLBACK_COMPLETE") after the second UpdateStack)

Expected (AWS/recording) — the shape is the requirement; the stack name, function name and RequestToken are per-run values:
  * UpdateStack with the SAME template except RuntimePolicy.UpdateRuntimeOn 'Auto' -> 'FunctionUpdate' on the Ver resource;
  * DescribeStackEvents shows exactly one new *_FAILED event: ('Ver', 'UPDATE_FAILED') whose ResourceStatusReason is `Resource handler returned message: "A version for this Lambda function exists ( 1 ). Modify the function to create a new version." (RequestToken: <uuid>, HandlerErrorCode: AlreadyExists)`;
  * DescribeStacks settles UPDATE_ROLLBACK_COMPLETE;
  * the Ver physical resource id is still `<function arn>:1`, version 1 still reads back with Description 'first' and still invokes returning its own GREETING.

Actual (emulator): DescribeStacks settles UPDATE_COMPLETE with StackStatusReason None and DescribeStackEvents lists no *_FAILED event whatsoever (`failed events: []`). No error code, no handler message and no rollback are produced; the refusal class (AlreadyExists) is entirely absent.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite; observe cloudformation__lambda.cfn-lambda-version-runtime-policy-change-refused-retained-replacement-invokes-both-then-not-found failing with `stack ended 'UPDATE_COMPLETE' (None), expected 'UPDATE_ROLLBACK_COMPLETE'; failed events: []`.
2. By hand: CreateStack (Capabilities CAPABILITY_IAM) of a template holding an AWS::IAM::Role trusting lambda.amazonaws.com, an AWS::Lambda::Function (Runtime python3.12, Handler index.handler, Code.ZipFile inline, Environment.Variables.GREETING='one'), and an AWS::Lambda::Version `Ver` with `UpdateReplacePolicy: Retain`, Properties FunctionName {Ref Fn}, Description 'first', RuntimePolicy {UpdateRuntimeOn: 'Auto'}; Outputs FnArn, Ref Ver and GetAtt Ver.Version. Wait for CREATE_COMPLETE and confirm Ref Ver == `<FnArn>:1` and Ver.Version == '1'.
3. UpdateStack with the identical template except RuntimePolicy.UpdateRuntimeOn changed to 'FunctionUpdate' (Description, Code and Environment unchanged).
4. Poll DescribeStacks to a terminal status and read DescribeStackEvents.
   Expected: Ver UPDATE_FAILED with ResourceStatusReason `Resource handler returned message: "A version for this Lambda function exists ( 1 ). Modify the function to create a new version." (RequestToken: <uuid>, HandlerErrorCode: AlreadyExists)` and the stack in UPDATE_ROLLBACK_COMPLETE; the Ver physical id stays `<FnArn>:1`.
   Emulator: UPDATE_COMPLETE with no failed events.
5. Re-replay cloudformation__lambda.cfn-lambda-version-runtime-policy-change-refused-retained-replacement-invokes-both-then-not-found to confirm the fix; the check then continues into the retained-replacement leg (Description change publishing version 2 while version 1 is kept and invocable) and the post-DeleteStack `Function not found: <qualified arn>` leg, which are unreached today.
