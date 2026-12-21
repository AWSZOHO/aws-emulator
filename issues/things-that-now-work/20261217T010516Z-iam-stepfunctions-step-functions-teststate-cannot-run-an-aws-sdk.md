Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__stepfunctions.test-state-denied-sdk-call-reports-caught-error-and-next-state-per-level
Issue-Key: iam__stepfunctions.test-state-denied-sdk-call-reports-caught-error-and-next-state-per-level|run#7|AssertionError|assert granted["status"] == "SUCCEEDED", f"{level}: permitted read gave {granted!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# Step Functions TestState cannot run an aws-sdk:iam integration and fails the state with States.Runtime

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestState

## Description
Cause 1 of 1: TestState refuses to execute optimized AWS SDK integrations for IAM.
AWS: TestState on a Task state whose Resource is `arn:aws:states:::aws-sdk:iam:getRole` performs the SDK call as the supplied role and returns `status: SUCCEEDED` with the call's output when the role is permitted; when the role is denied, it returns the caught error and the next state per the requested inspectionLevel. Smithy (states): TestState models InvalidDefinition/InvalidExecutionInput/ValidationException and a `status` of SUCCEEDED/FAILED/RETRIABLE/CAUGHT_ERROR; the set of supported `aws-sdk:*` integrations is recorded behavior only, but iam is one of them.
Emulator: the permitted read fails. TestState returns HTTP 200 with `status: FAILED`, `error: States.Runtime` and the cause `the state under test: 'arn:aws:states:::aws-sdk:iam:getRole' names an integration with 'iam', which is not one of the services this emulator makes a 'Task' state's integration call to, so nothing was run for it` — an emulator-authored cause string that AWS never produces, for every inspectionLevel.
Why: a client cannot test or run any state machine whose Task states call IAM through the SDK integration; the positive control fails, so the denied-call behavior (caught error plus next state per inspection level) is unreachable too, and the cause text leaks emulator internals into a field clients parse.
Fix: the SDK-integration dispatch used by the states TestState handler (and the Task state execution path it shares) — it must support the `aws-sdk:iam:*` integrations rather than failing the state with States.Runtime.
Traces: iam__stepfunctions.test-state-denied-sdk-call-reports-caught-error-and-next-state-per-level.

## Evidence
Expected (AWS): `status: 'SUCCEEDED'` with the GetRole output for the permitted read at inspectionLevel INFO.
Actual (emulator): `{'error': 'States.Runtime', 'cause': "the state under test: 'arn:aws:states:::aws-sdk:iam:getRole' names an integration with 'iam', which is not one of the services this emulator makes a 'Task' state's integration call to, so nothing was run for it", 'status': 'FAILED'}` at HTTP 200. The request id and timestamp in the response metadata are this run's values only.

## Steps to Reproduce
1. Create a role Step Functions may assume that is allowed iam:GetRole.
2. Call TestState with a Task state whose Resource is `arn:aws:states:::aws-sdk:iam:getRole`, the role ARN, and inspectionLevel INFO.
3. Observe `status: FAILED` with `error: States.Runtime` instead of SUCCEEDED.
