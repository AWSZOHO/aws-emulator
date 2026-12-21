Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__stepfunctions.task-credentials-external-id-mismatch-and-too-short-rejected
Issue-Key: lambda__stepfunctions.task-credentials-external-id-mismatch-and-too-short-rejected|_run_past_assume_race#21|Timeout|last = sfn.start_sync_execution(
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 3321d0783e287e3bf1f6186d7da3ebc354f9b1fb

# REOPENS: a Task state's Credentials.RoleArn assumption is still permanently refused, so a lambda:invoke Task under Credentials never settles and neither ExternalId refusal is ever produced

> _Note: this issue was identified against the code base at commit `3321d0783e287e3bf1f6186d7da3ebc354f9b1fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSyncExecution

## Description
REOPENS 20261206T022051Z-lambda-stepfunctions-a-task-credentials-role-assumption-never.md: its fix left the call refused. That issue carried this exact check id (lambda__stepfunctions.task-credentials-external-id-mismatch-and-too-short-rejected) and was marked fixed; the check still fails identically — every StartSyncExecution on a Task carrying a `Credentials` map keeps answering the role-assumption denial, and the check is killed at its 60s cap having graded nothing. Also related, still open: 20261208T121213Z-lambda-stepfunctions-a-task-state-whose-credentials-supply.md and 20261109T210043Z-lambda-stepfunctions-8-net-new-causes-step-functions-ignores-task.md (its Cause 1 describes a fail-fast States.Runtime 'Credentials ... which this emulator does not interpret', which is NOT the behavior now observed); the suite reports this check as owned by neither.

Cause 1 of 1 — a Task state's `Credentials.RoleArn` / `RoleArn.$` role assumption never becomes authorized, so the positive control never turns SUCCEEDED and the two documented refusals are never reached.

AWS: recorded behavior only (Step Functions' state-machine semantics are not in the Smithy model; the Smithy surface here is only sfn StartSyncExecution → status/error/cause/output — reference https://docs.aws.amazon.com/step-functions/latest/dg/tutorial-access-cross-acct-resources.html). Three outcomes are required of StartSyncExecution on an EXPRESS machine whose single Task is `Resource: arn:aws:states:::lambda:invoke` with `Credentials`:
(a) task role trusting the execution role, no `sts:ExternalId` trust condition, granting `lambda:InvokeFunction` on the target function → `status = "SUCCEEDED"` and the function's reply under `output.Payload` (here `Payload.ok == true`). AWS may answer the trust-propagation denial for a few seconds, but it clears.
(b) task role whose trust requires `StringEquals sts:ExternalId == <value>` the machine never supplies (no `Credentials.ExternalId`, so Step Functions passes its default, the state machine's own ARN) → `status = "FAILED"`, `error = "States.TaskFailed"`, `cause` = `The role <execution-role-arn> is not authorized to assume the task state's role, <task-role-arn>.` — fixed text: `The role `, ` is not authorized to assume the task state's role, `, and the trailing `.`; variable parts: the two role ARNs, taken from the request and the state machine's configuration. NO `output` member.
(c) `Credentials.ExternalId` of one character → refused BEFORE any assumption with `status = "FAILED"`, `error = "States.Runtime"`, `cause` = `An error occurred while executing the state '<StateName>' (entered at the event id #<id>). The Credentials '<Credentials map as JSON>' could not be used to start the Task: ['ExternalId' must be between 2 and 1224 characters, containing only letters, numbers, plus (+), equals (=), comma (,), period (.), at (@), colon (:), forward slash (/), and hyphen (-)]` — fixed text: that sentence and the bracketed STS 2–1224 constraint; variable parts: the state name, the event id and the rendered Credentials map (its RoleArn and ExternalId), all from the definition and the request. NO `output` member.

Emulator: none of the three is ever observed. The check ends `Error: Check timed out after 60.0s`. The only budget-consuming loop in the check is its bounded retry of the trust-propagation answer (20 rounds x 3.0s = exactly the 60s consumed), which continues ONLY while a StartSyncExecution answer is `status == "FAILED"` and its `cause` contains `not authorized to assume the task state's role` or `UnrecognizedClientException`. Everything before it returned (IAM CreateRole with an IAM-ARN principal, CreateFunction + function_active waiter, two CreateStateMachine calls, PutRolePolicy), so the stall is at execution time in the Task's credential override. Hypothesis: the emulator treats the task-role assumption as permanently unauthorized (the freshly created role is never seen as assumable by the execution role, or the assumed session is never recognized by Lambda), answering the transient-looking denial forever.

Why: a Task `Credentials` override — the only way to run an integration call under a role other than the execution role, i.e. the cross-account access pattern — is unusable, and unusable in the one shape a client cannot work around: the refusal carries the SAME wording AWS uses for a transient propagation race, so every retry wrapper and operator keeps retrying a condition that never clears and the call never produces a terminal answer. The two refusals clients distinguish by `error` (States.TaskFailed for a denied assumption vs States.Runtime for a malformed Credentials map) can never be relied on.

Fix: the Step Functions Task-state interpreter's `Credentials` handling — assume the role named by `Credentials.RoleArn`/`RoleArn.$` against the emulator's IAM/STS state (default ExternalId = the state machine ARN, honoring an `ExternalId`/`ExternalId.$` override), run the `arn:aws:states:::lambda:invoke` integration under that assumed session so a role trusting the execution role and granting `lambda:InvokeFunction` SUCCEEDS, reserve the `not authorized to assume the task state's role` cause for an actual trust/permission denial, and validate ExternalId against STS's 2–1224 bound before attempting the assumption, failing that case States.Runtime with AWS's Credentials sentence.

Traces: lambda__stepfunctions.task-credentials-external-id-mismatch-and-too-short-rejected.

## Evidence
Check lambda__stepfunctions.task-credentials-external-id-mismatch-and-too-short-rejected — verdict mismatch, detail: `Error: Check timed out after 60.0s` (no terminal assertion reached, no stack frame: the check was killed).

Expected (AWS), in order, from one EXPRESS machine with `"Credentials": {"RoleArn.$": "$.roleArn"}` on an `arn:aws:states:::lambda:invoke` Task:
  control  → status="SUCCEEDED", json.loads(output)["Payload"]["ok"] is True;
  mismatch → status="FAILED", error="States.TaskFailed", cause="The role <exec-role-arn> is not authorized to assume the task state's role, <task-role-arn>.", no `output`;
  too-short→ status="FAILED", error="States.Runtime", cause="An error occurred while executing the state '<StateName>' (entered at the event id #<id>). The Credentials '{\"ExternalId\":\"a\",\"RoleArn\":\"<task-role-arn>\"}' could not be used to start the Task: ['ExternalId' must be between 2 and 1224 characters, containing only letters, numbers, plus (+), equals (=), comma (,), period (.), at (@), colon (:), forward slash (/), and hyphen (-)]", no `output`.

Actual (emulator): no terminal execution outcome at all. The 60s exactly matches the control's bounded retry of StartSyncExecution (20 rounds x 3.0s), which only continues while the answer is FAILED with `not authorized to assume the task state's role` or `UnrecognizedClientException` in its cause — so the control kept being refused the assumption for the whole budget and the mismatch/too-short refusals were never graded.

Role ARNs, state-machine ARNs, state names, event ids and execution names are per-run values; the classifications (SUCCEEDED / States.TaskFailed / States.Runtime), the absence of `output` on the two refusals, and the two message templates are the requirements.

## Steps to Reproduce
1. Create an IAM role trusting lambda.amazonaws.com with logs write permissions; create a python3.12 function whose handler returns {'ok': True} with it and wait for Active.
2. Create an execution role trusting states.amazonaws.com.
3. Create a task role trusting that execution role's ARN (Principal AWS, no sts:ExternalId condition) with an inline policy allowing lambda:InvokeFunction on the function ARN, and grant the execution role sts:AssumeRole on it.
4. Create an EXPRESS state machine: StartAt Invoke, one Task with Resource arn:aws:states:::lambda:invoke, Credentials {"RoleArn.$": "$.roleArn"}, Parameters {FunctionName: <fn arn>, "Payload.$": "$"}.
5. Call StartSyncExecution with input {"roleArn": "<task role arn>"}. AWS settles SUCCEEDED with output.Payload.ok == true; the emulator keeps answering FAILED / States.TaskFailed with cause "The role ... is not authorized to assume the task state's role, ..." on every retry, so the call never settles.
6. Repeat against a task role whose trust adds Condition {"StringEquals": {"sts:ExternalId": "<other value>"}} (expect States.TaskFailed, no output), and against a second machine carrying "ExternalId.$": "$.extid" with extid "a" (expect States.Runtime with AWS's Credentials/ExternalId 2–1224 sentence, no output).
7. Re-replay lambda__stepfunctions.task-credentials-external-id-mismatch-and-too-short-rejected.
