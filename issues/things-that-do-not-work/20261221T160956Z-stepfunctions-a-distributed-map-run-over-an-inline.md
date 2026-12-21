Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.update-map-run-negative-max-concurrency-rejected
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.update-map-run-negative-max-concurrency-rejected|_until#33|AssertionError|raise AssertionError(f"{what} not reached within {budget_s:.0f}s; last={value!r}")
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 59a114c767d0079d9a703d7cfc457ccf9959bb16

# stepfunctions: a DISTRIBUTED Map Run over an inline ItemsPath array never finishes — after UpdateMapRun lifts maxConcurrency to 0 the parent execution stays RUNNING instead of reaching SUCCEEDED with complete itemCounts

> _Note: this issue was identified against the code base at commit `59a114c767d0079d9a703d7cfc457ccf9959bb16`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateMapRun

## Description
One net-new root cause behind 1 failing check.

Cause 1 of 1: a STANDARD execution whose single state is a Map with ProcessorConfig {Mode: DISTRIBUTED, ExecutionType: STANDARD}, an inline ItemsPath array (no ItemReader) and a child workflow that holds (Wait) never drives its Map Run to completion. Every control in the check up to that point is answered correctly — ListMapRuns returns exactly one Map Run with a well-formed mapRun ARN, DescribeMapRun reports the declared maxConcurrency 1, UpdateMapRun with maxConcurrency=-1 is refused with the exact modeled ValidationException, the refused update leaves maxConcurrency at 1, and UpdateMapRun with maxConcurrency=0 is accepted and becomes visible on DescribeMapRun — but the parent execution then never leaves RUNNING, so neither the terminal ExecutionStatus nor the Map Run's terminal status and itemCounts are ever observable. Failing check: stepfunctions.update-map-run-negative-max-concurrency-rejected.

AWS: a Distributed Map whose items come from ItemsPath starts one child execution per item under the Map Run's maxConcurrency, and when UpdateMapRun raises the limit (0 means 'no limit') the remaining items start immediately; the parent execution then ends with DescribeExecution status='SUCCEEDED' and DescribeMapRun reports status='SUCCEEDED', maxConcurrency equal to the updated value, and itemCounts with total == succeeded == the number of items in the ItemsPath array and failed == 0. Smithy (com-amazonaws-sfn-awsstepfunctions): DescribeExecution output member `status: ExecutionStatus` is required; DescribeMapRun output members `status: MapRunStatus`, `maxConcurrency` (range min 0, default 0), `itemCounts: MapRunItemCounts` and `executionCounts: MapRunExecutionCounts` are all required; UpdateMapRun input `maxConcurrency` has @range min 0 and the operation models ValidationException (client, HTTP 400). The ASL Map/ItemProcessor/ProcessorConfig members and the 'MaxConcurrency 0 == unlimited' rule are recorded behavior only (not Smithy-modelled); the recording shows the execution ending SUCCEEDED once the limit is lifted.

Emulator: the execution is still RUNNING when the check's poll loop gives up — '[mismatch] stepfunctions.update-map-run-negative-max-concurrency-rejected ... AssertionError: execution end not reached within 16s; last='RUNNING''. DescribeExecution returns status='RUNNING' indefinitely after the Map Run's maxConcurrency has already been lifted to 0, so no terminal status, no Map Run terminal status and no settled itemCounts are ever produced. Everything else in the scenario is served (IAM, CreateStateMachine, TestState, StartExecution, ListMapRuns, DescribeMapRun and both UpdateMapRun calls all answer, and 1004/1047 stepfunctions checks pass), so the stall is the emulator's.

Related-but-not-covering: open issues 20261220T002937Z-stepfunctions-a-distributed-map-with-an-arn-aws.md and 20261118T223438Z-stepfunctions-a-distributed-map-with-an-s3-csv.md describe non-settling Distributed Maps driven by an S3 ItemReader; this check uses no ItemReader at all (items come from ItemsPath) and the replay did not mark it owned by either issue, so neither carries this failure's replay key. Open issue 20261217T075200Z-stepfunctions-9-causes-states-datalimitexceeded-is-not-catchable.md covers catchable error names, not Map Run progress.

Why: a client relying on AWS's behavior cannot complete any inline-items Distributed Map against the emulator. Any wait-for-terminal poll on DescribeExecution hangs until the client's own deadline, DescribeMapRun's required itemCounts/executionCounts never settle, and the documented effect of UpdateMapRun — raising or removing the concurrency limit so the remaining items run — is unobservable even though the field itself updates, so code that lifts a limit to unblock a stuck run sees nothing change.

Fix: the sfn service crate's Map-state execution driver and its map-run state — a DISTRIBUTED Map Run built from ItemsPath must start and retire its child executions, re-evaluate pending items when UpdateMapRun changes maxConcurrency (0 = no limit), record itemCounts/executionCounts, and carry the Map Run and its parent execution to a terminal status, instead of leaving the execution RUNNING forever.

Traces: stepfunctions.update-map-run-negative-max-concurrency-rejected.

## Evidence
Expected (AWS), after a Map Run with MaxConcurrency 1 over a 3-element ItemsPath array is updated with UpdateMapRun(maxConcurrency=0):
  - DescribeMapRun(mapRunArn).maxConcurrency == 0 (observed correctly on the emulator).
  - DescribeExecution(executionArn).status == 'SUCCEEDED' once the remaining items finish.
  - DescribeMapRun(mapRunArn).status == 'SUCCEEDED' with maxConcurrency == 0 and itemCounts (succeeded, failed, total) == (3, 0, 3).

Actual (emulator): DescribeExecution(executionArn).status stays 'RUNNING'; the check fails with AssertionError: execution end not reached within 16s; last='RUNNING'. DescribeMapRun's terminal status and itemCounts are therefore never reached either.

Correctly served in the same scenario (not part of this defect, recorded here as the controls that passed): UpdateMapRun(maxConcurrency=-1) is refused with code 'ValidationException' and message "1 validation error detected: Value '-1' at 'maxConcurrency' failed to satisfy constraint: Member must have value greater than or equal to 0" — in that message the fixed text is "N validation error(s) detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must have value greater than or equal to 0" and the value '-1' and member name 'maxConcurrency' are taken from the request; the refused update leaves maxConcurrency at 1.

Note on values: the state-machine name, role name, execution name ('spread'), Map state Label, mapRun ARN suffix, Region and account id are per-run values and are not part of the requirement; the item count (3) follows from the request's ItemsPath array. The requirements are the terminal ExecutionStatus 'SUCCEEDED', the terminal MapRunStatus 'SUCCEEDED', the updated maxConcurrency 0, and itemCounts total == succeeded == number of items with failed == 0.

## Steps to Reproduce
1. CreateRole trusted by states.amazonaws.com, with states:StartExecution/DescribeStateMachine on the state machine and states:DescribeExecution/StopExecution on its executions.
2. CreateStateMachine (type=STANDARD) with one state: {"Type":"Map","Label":"Spread","ItemsPath":"$.regions","MaxConcurrency":1,"ItemProcessor":{"ProcessorConfig":{"Mode":"DISTRIBUTED","ExecutionType":"STANDARD"},"StartAt":"Linger","States":{"Linger":{"Type":"Wait","Seconds":20,"End":true}}},"End":true}.
3. StartExecution with input {"regions":["north","south","east"]}.
4. Poll ListMapRuns(executionArn) until one Map Run appears; DescribeMapRun reports maxConcurrency 1. (Both answer correctly.)
5. UpdateMapRun(mapRunArn, maxConcurrency=-1) — expect ValidationException; DescribeMapRun still reports 1. (Both answer correctly.)
6. UpdateMapRun(mapRunArn, maxConcurrency=0) and poll DescribeMapRun until maxConcurrency == 0. (Answers correctly.)
7. Poll DescribeExecution(executionArn) for a terminal status. Expected: 'SUCCEEDED', then DescribeMapRun status 'SUCCEEDED' with itemCounts (succeeded, failed, total) == (3, 0, 3). Observed: status stays 'RUNNING' and never becomes terminal.
