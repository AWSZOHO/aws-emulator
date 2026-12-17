Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: stepfunctions.parallel-lane-reported-data-limit-exceeded-caught-by-parallel-catch-naming-it stepfunctions.sdk-task-result-over-payload-quota-also-caught-by-states-all-catcher stepfunctions.task-worker-reported-data-limit-exceeded-caught-by-states-all-catcher stepfunctions.retrier-field-out-of-type-or-range-fails-validation-and-create stepfunctions.retry-fractional-intervalseconds-rejected-at-create-state-machine stepfunctions.retry-fractional-maxattempts-rejected-at-create-state-machine stepfunctions.retry-backoffrate-string-rejected-numeric-has-no-ceiling stepfunctions.retry-non-string-jitterstrategy-rejected-at-create-state-machine stepfunctions.activity-result-selector-missing-path-escapes-catch-naming-states-runtime stepfunctions.activity-worker-states-data-limit-exceeded-retried-by-named-retrier-then-succeeds stepfunctions.deleted-alias-refuses-new-executions-while-its-version-keeps-running stepfunctions.bare-latest-path-rejected-while-format-literal-latest-runs stepfunctions.payload-template-raw-text-orders-members-in-selector-and-parameters
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: stepfunctions.parallel-lane-reported-data-limit-exceeded-caught-by-parallel-catch-naming-it|run#19|AssertionError|assert caught_desc["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.sdk-task-result-over-payload-quota-also-caught-by-states-all-catcher|run#18|AssertionError|assert caught["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.task-worker-reported-data-limit-exceeded-caught-by-states-all-catcher|run#14|AssertionError|assert desc["status"] == "SUCCEEDED", (
Issue-Key: stepfunctions.retrier-field-out-of-type-or-range-fails-validation-and-create|run#14|AssertionError|assert verdict["result"] == "FAIL", (
Issue-Key: stepfunctions.retry-fractional-intervalseconds-rejected-at-create-state-machine|_refusal#27|AssertionError|raise AssertionError(f"CreateStateMachine accepted the definition: {made!r}")
Issue-Key: stepfunctions.retry-fractional-maxattempts-rejected-at-create-state-machine|_rejection#25|AssertionError|raise AssertionError(f"CreateStateMachine accepted the definition: {made!r}")
Issue-Key: stepfunctions.retry-backoffrate-string-rejected-numeric-has-no-ceiling|_refusal#16|AssertionError|raise AssertionError(f"CreateStateMachine accepted BackoffRate as a string and made {arn!r}")
Issue-Key: stepfunctions.retry-non-string-jitterstrategy-rejected-at-create-state-machine|run#26|AssertionError|assert got == (
Issue-Key: stepfunctions.activity-result-selector-missing-path-escapes-catch-naming-states-runtime|run#28|AssertionError|assert broken_desc.get("cause") == cause, f"cause was {broken_desc.get('cause')!r}"
Issue-Key: stepfunctions.activity-worker-states-data-limit-exceeded-retried-by-named-retrier-then-succeeds|_take#19|AssertionError|raise AssertionError("the activity handed out no task before the deadline")
Issue-Key: stepfunctions.deleted-alias-refuses-new-executions-while-its-version-keeps-running|run#33|AssertionError|assert message == f"State Machine Alias Does Not Exist: '{alias_arn}'", (
Issue-Key: stepfunctions.bare-latest-path-rejected-while-format-literal-latest-runs|run#3|AssertionError|assert (literal["result"], literal["diagnostics"]) == ("OK", []), (
Issue-Key: stepfunctions.payload-template-raw-text-orders-members-in-selector-and-parameters|run#37|AssertionError|assert raw == expected, f"raw rendered text per surface was {raw!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 51816ea51eb2129848ca81335493d1be042a636a

# stepfunctions: 9 causes — States.DataLimitExceeded is not catchable, Retry field types are not validated at CreateStateMachine, States.Runtime causes re-serialize the input, activity tasks on a retried attempt are never handed out, and a deleted alias answers the wrong message

> _Note: this issue was identified against the code base at commit `51816ea51eb2129848ca81335493d1be042a636a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStateMachine

## Description
Nine root causes in error handling, definition validation and the activity/alias surfaces. Net-new against the resolved 20261127T221043Z-stepfunctions-8-causes-in-retry-catch-and-parallel.md, 20261206T090012Z-stepfunctions-states-datalimitexceeded-raised-inside-an-inline-map.md, 20261129T145743Z-stepfunctions-8-causes-activity-tasks-inside-map-parallel.md and 20261129T115232Z-stepfunctions-3-net-new-causes-states-context-state.md; none of them carries the replay keys below.

Cause 1 of 9: States.DataLimitExceeded is not routed to a Catch.
AWS: a States.DataLimitExceeded raised by an over-quota task result or by a worker's SendTaskFailure is a catchable error — a Catch naming States.DataLimitExceeded on the Parallel state takes the lane's error, and a lone States.ALL catcher takes it too, so the execution follows the Catch transition instead of failing.
Emulator: the execution ends FAILED with error `States.DataLimitExceeded` (cause e.g. `The state/task '<task>' returned a result with a size exceeding the maximum number of bytes service limit.` — fixed text with the task name from the definition) and the catcher never fires, in all three shapes (Parallel Catch, Task States.ALL Catch, activity-worker-reported failure).
Why: the documented way to recover from an oversized payload does not work; every such workflow fails outright.
Fix: the retry/catch error classifier — make States.DataLimitExceeded catchable.
Traces: stepfunctions.parallel-lane-reported-data-limit-exceeded-caught-by-parallel-catch-naming-it, stepfunctions.sdk-task-result-over-payload-quota-also-caught-by-states-all-catcher, stepfunctions.task-worker-reported-data-limit-exceeded-caught-by-states-all-catcher.

Cause 2 of 9: Retry MaxAttempts and IntervalSeconds accept fractional values.
AWS: MaxAttempts and IntervalSeconds are integers; a fractional value is refused by CreateStateMachine (and reported FAIL by ValidateStateMachineDefinition) with 400 InvalidDefinition. Smithy: CreateStateMachine errors include InvalidDefinition (client, httpError 400); ValidateStateMachineDefinition returns result FAIL with diagnostics.
Emulator: returns 200 with a stateMachineArn, and ValidateStateMachineDefinition answers result 'OK' with no diagnostics.
Why: a malformed retrier deploys and only misbehaves at run time, which is exactly what the validator exists to prevent.
Fix: the ASL definition validator's Retrier schema (integer range checks).
Traces: stepfunctions.retrier-field-out-of-type-or-range-fails-validation-and-create, stepfunctions.retry-fractional-intervalseconds-rejected-at-create-state-machine, stepfunctions.retry-fractional-maxattempts-rejected-at-create-state-machine.

Cause 3 of 9: Retry BackoffRate accepts a string.
AWS: BackoffRate must be a number; a string value is refused by CreateStateMachine with 400 InvalidDefinition, while a large numeric value has no upper ceiling.
Emulator: creates the state machine (200, stateMachineArn returned).
Why: same as cause 2 — a type error reaches production.
Fix: the ASL definition validator's Retrier schema (type check for BackoffRate).
Traces: stepfunctions.retry-backoffrate-string-rejected-numeric-has-no-ceiling.

Cause 4 of 9: a non-string Retry JitterStrategy is refused with the wrong diagnosis.
AWS: JitterStrategy given the boolean true is a TYPE error, not an out-of-enum error. recorded behavior only.
Emulator: refuses with error code `InvalidDefinition` and message `Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: Value should be one of the following: [NONE, FULL] at /States/<StateName>/Retry[0]/JitterStrategy'` — the enum-membership sentence rather than the type sentence (the state name and the retrier index are the variable parts).
Why: the refusal tells the author to pick a different enum value when the real defect is that the value is not a string.
Fix: the ASL definition validator's Retrier schema — report the type violation before the enum check.
Traces: stepfunctions.retry-non-string-jitterstrategy-rejected-at-create-state-machine.

Cause 5 of 9: the States.Runtime cause re-serializes the quoted input without AWS's separator spacing.
AWS: the cause for a missing JSONPath quotes the input as AWS prints it, with `: ` and `, ` separators — `An error occurred while executing the state '<StateName>' (entered at the event id #<n>). The JSONPath '<path>' specified for the field '<field>' could not be found in the input '{"count": 7}'`. The fixed text is the frame and the sentence; the state name, event id, path, field and the input object come from the run.
Emulator: prints the input compactly, `'{"count":7}'`, with no space after the colon (and none after commas).
Why: a Catch handler or a log filter that matches the cause text — the only machine-readable place the offending input appears — mismatches on every such failure.
Fix: the JSON renderer used for quoted values in execution failure causes.
Traces: stepfunctions.activity-result-selector-missing-path-escapes-catch-naming-states-runtime.

Cause 6 of 9: an activity task on a retried attempt is never handed to a poller.
AWS: GetActivityTask hands out a task for each attempt of a retried activity Task state, so a worker that reports States.DataLimitExceeded and is retried by a named retrier receives the next attempt and the execution can succeed. Smithy: GetActivityTask returns taskToken + input, errors ActivityDoesNotExist / ActivityWorkerLimitExceeded / InvalidArn.
Emulator: the poller receives nothing before the deadline, so the retried attempt never runs.
Why: activity-backed workflows with retries hang; the worker idles while the execution waits.
Fix: the activity task dispatcher — enqueue a task for each retried attempt.
Traces: stepfunctions.activity-worker-states-data-limit-exceeded-retried-by-named-retrier-then-succeeds.

Cause 7 of 9: StartExecution through a deleted alias reports the state-machine message, not the alias message.
AWS: StartExecution on a deleted state machine ALIAS is refused with StateMachineDoesNotExist (Smithy: StartExecution errors include StateMachineDoesNotExist, client, httpError 400) whose message is `State Machine Alias Does Not Exist: '<alias-arn>'` — fixed text plus the alias ARN from the request.
Emulator: the message is `State Machine Does Not Exist: '<alias-arn>'`, i.e. the non-alias wording with the alias ARN pasted in.
Why: a client cannot distinguish a deleted alias from a deleted state machine, which is the whole point of the distinct wording during an alias cut-over.
Fix: the StartExecution handler's alias-resolution refusal message.
Traces: stepfunctions.deleted-alias-refuses-new-executions-while-its-version-keeps-running.

Cause 8 of 9: ValidateStateMachineDefinition reports UNDEFINED_VARIABLE for the literal text $LATEST.
AWS: a Parameters member whose value is the literal string `$LATEST` built through States.Format is valid — ValidateStateMachineDefinition answers result OK with no diagnostics; only a BARE `$LATEST` used as a path is rejected.
Emulator: answers result FAIL with the diagnostic {'severity': 'ERROR', 'code': 'UNDEFINED_VARIABLE', 'message': "Variable 'LATEST' referenced in the field '<field>' is not defined.", 'location': '/States/<StateName>/Parameters'}.
Why: every Lambda-alias workflow that builds a `...:$LATEST` ARN is reported invalid, blocking deploys that AWS accepts.
Fix: the definition validator's variable-reference detection — do not treat `$LATEST` inside an intrinsic string literal as a variable.
Traces: stepfunctions.bare-latest-path-rejected-while-format-literal-latest-runs.

Cause 9 of 9: payload templates do not preserve member order.
AWS: ResultSelector, ItemSelector and Parameters render their members in the order they appear in the definition, and the raw rendered text reflects that order.
Emulator: reorders members (path-bearing members appear to be emitted after/before literal ones), so the raw text differs from the definition's order on every surface.
Why: anything that hashes, signs or diffs the rendered payload text — or a consumer that reads a JSON object positionally — sees a different document than on AWS.
Fix: the payload-template renderer — keep definition order when emitting members.
Traces: stepfunctions.payload-template-raw-text-orders-members-in-selector-and-parameters.

## Evidence
Cause 1 — "the Parallel's Catch naming States.DataLimitExceeded should take the lane's error, got 'FAILED' error='States.DataLimitExceeded'"; "a States.ALL Catch must handle an over-quota result; got 'FAILED' 'States.DataLimitExceeded' \"The state/task 'aws-sdk:sfn' returned a result with a size exceeding the maximum number of bytes service limit.\""; "a reported States.DataLimitExceeded under a lone States.ALL catcher ended 'FAILED' with 'States.DataLimitExceeded'; the catcher should have taken it".
Cause 2 — "MaxAttempts=1.5 must fail validation; result was 'OK'"; CreateStateMachine accepted the fractional-IntervalSeconds and fractional-MaxAttempts definitions and returned 200 with a stateMachineArn.
Cause 3 — "CreateStateMachine accepted BackoffRate as a string and made 'arn:aws:states:<region>:<account>:stateMachine:<name>'".
Cause 4 — "JitterStrategy true was refused with ('InvalidDefinition', \"Invalid State Machine Definition: 'SCHEMA_VALIDATION_FAILED: Value should be one of the following: [NONE, FULL] at /States/Spread/Retry[0]/JitterStrategy'\")" — expected the type diagnosis.
Cause 5 — got cause "An error occurred while executing the state 'Tally' (entered at the event id #2). The JSONPath '$.total' specified for the field 'total.$' could not be found in the input '{\"count\":7}'"; AWS prints '{"count": 7}'. The same spacing defect appears in the lambda-service analogue, where expected '{"product": "bananas"}' vs got '{"product":"bananas"}'.
Cause 6 — "the activity handed out no task before the deadline".
Cause 7 — got "State Machine Does Not Exist: 'arn:aws:states:<region>:<account>:stateMachine:<sm>:<alias>'"; expected "State Machine Alias Does Not Exist: '<same arn>'".
Cause 8 — ValidateStateMachineDefinition returned {'result': 'FAIL', 'diagnostics': [{'severity': 'ERROR', 'code': 'UNDEFINED_VARIABLE', 'message': "Variable 'LATEST' referenced in the field 'lambda_arn.$' is not defined.", 'location': '/States/BuildArn/Parameters'}]}; expected result OK with no diagnostics.
Cause 9 — rendered {'ResultSelector': '{"count":2,"firstItem":"Apple","secondItem":"Apple"}', ...}; expected {'ResultSelector': '{"count":2,"secondItem":"Apple","firstItem":"Apple"}', ...} (definition order).

## Steps to Reproduce
1. Cause 1: a Parallel with a Catch on States.DataLimitExceeded whose lane reports that error, and a Task with a lone States.ALL Catch whose SDK result exceeds 256 KiB; StartExecution and read the terminal status.
2. Causes 2-4: CreateStateMachine (and ValidateStateMachineDefinition) with Retry entries carrying MaxAttempts 1.5, IntervalSeconds fractional, BackoffRate "2" (string) and JitterStrategy true; observe 200/OK instead of 400 InvalidDefinition / FAIL, and the JitterStrategy message.
3. Cause 5: a state whose ResultSelector references a missing JSONPath; read DescribeExecution cause and compare the quoted input's spacing.
4. Cause 6: an activity Task with a named retrier whose worker reports States.DataLimitExceeded, then poll GetActivityTask for the retried attempt.
5. Cause 7: publish a version, create an alias, DeleteStateMachineAlias, then StartExecution on the alias ARN and read the error message.
6. Cause 8: ValidateStateMachineDefinition on a definition whose Parameters build '...:$LATEST' via States.Format.
7. Cause 9: compare the raw rendered text of a ResultSelector/ItemSelector/Parameters block with the member order in the definition.
