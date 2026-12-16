Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.checkpoint-durable-execution-chained-invoke-tenant-id-pattern-rejected lambda.durable-callback-heartbeat-lapse-records-callback-timed-out-event lambda.durable-chained-invoke-of-a-timed-out-durable-target-reports-timed-out lambda.checkpoint-durable-execution-malformed-token-rejected lambda.checkpoint-durable-execution-parent-id-over-length-rejected lambda.checkpoint-durable-execution-token-length-bounds-rejected lambda.checkpoint-durable-execution-unknown-operation-type-rejected lambda.checkpoint-repeated-client-token-has-one-effect lambda.durable-checkpoint-after-execution-failed-rejected lambda.durable-wait-cancel-checkpoint-records-wait-cancelled lambda.durable-wait-cancel-checkpoint-records-wait-cancelled-without-its-error lambda.durable-stopping-a-chained-child-records-chained-invoke-stopped lambda.durable-history-reports-failed-child-context-error lambda.checkpoint-durable-execution-unknown-update-action-rejected lambda.checkpoint-durable-execution-arn-over-1024-chars-rejected lambda.checkpoint-chained-invoke-trace-id-over-8192-characters-rejected lambda.checkpoint-durable-execution-malformed-chained-function-name-rejected lambda.durable-callback-failure-error-object-over-one-mib-rejected lambda.durable-callback-after-stop-rejected lambda.durable-chained-invoke-child-execution-timeout-reports-timed-out lambda.durable-chained-invoke-of-a-stopped-target-reports-stopped lambda.chained-invoke-of-stopped-execution-records-stop-error lambda.durable-stop-during-wait-records-caller-error lambda.durable-callback-closed-by-failure-rejects-a-late-success lambda.durable-callback-failure-is-recorded-as-callback-failed-in-history lambda.durable-history-reports-callback-timeout-error-type lambda.list-durable-executions-multiple-statuses-rejected lambda.durable-sync-invoke-execution-timeout-over-30-minutes-rejected lambda.durable-sync-invoke-over-execution-limit-rejected lambda.durable-function-response-stream-invoke-rejected lambda.get-durable-execution-under-a-non-durable-function-rejected lambda.non-durable-function-runs-every-invoke-despite-reused-execution-name lambda.durable-sync-invoke-past-execution-timeout-reports-function-error lambda.durable-closed-execution-name-with-other-payload-rejected lambda.stop-durable-execution-name-past-64-chars-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.checkpoint-durable-execution-chained-invoke-tenant-id-pattern-rejected|run#19|AssertionError|assert done["Status"] == "SUCCEEDED", (
Issue-Key: lambda.durable-callback-heartbeat-lapse-records-callback-timed-out-event|run#16|AssertionError|assert final["Status"] == "SUCCEEDED", (
Issue-Key: lambda.durable-chained-invoke-of-a-timed-out-durable-target-reports-timed-out|run#15|AssertionError|assert final["Status"] == "SUCCEEDED", (
Issue-Key: lambda.checkpoint-durable-execution-malformed-token-rejected|run#14|AssertionError|assert resp["StatusCode"] == 200 and "FunctionError" not in resp, (
Issue-Key: lambda.checkpoint-durable-execution-parent-id-over-length-rejected|run#16|AssertionError|assert "FunctionError" not in out, f"the durable handler failed: {seen!r}"
Issue-Key: lambda.checkpoint-durable-execution-token-length-bounds-rejected|run#13|AssertionError|assert done["Status"] == "SUCCEEDED", (
Issue-Key: lambda.checkpoint-durable-execution-unknown-operation-type-rejected|run#13|AssertionError|assert done["Status"] == "SUCCEEDED", (
Issue-Key: lambda.checkpoint-repeated-client-token-has-one-effect|run#13|AssertionError|assert done["Status"] == "SUCCEEDED", f"execution ended {done['Status']!r}: {done.get('Error')!r}"
Issue-Key: lambda.durable-checkpoint-after-execution-failed-rejected|run#14|AssertionError|assert (ended["Status"], ended["Error"]["ErrorType"], ended["Error"]["ErrorMessage"]) == (
Issue-Key: lambda.durable-wait-cancel-checkpoint-records-wait-cancelled|run#11|AssertionError|assert final == "SUCCEEDED", f"execution ended {final!r}: {detail.get('Error')!r}"
Issue-Key: lambda.durable-wait-cancel-checkpoint-records-wait-cancelled-without-its-error|run#15|AssertionError|assert final["Status"] == "SUCCEEDED", (
Issue-Key: lambda.durable-stopping-a-chained-child-records-chained-invoke-stopped|run#19|KeyError|child_arn = held_start["ChainedInvokeStartedDetails"]["DurableExecutionArn"]
Issue-Key: lambda.durable-history-reports-failed-child-context-error|run#12|AssertionError|assert desc["Status"] == "SUCCEEDED", (
Issue-Key: lambda.checkpoint-durable-execution-unknown-update-action-rejected|run#16|AssertionError|assert unknown == (
Issue-Key: lambda.checkpoint-durable-execution-arn-over-1024-chars-rejected|run#29|AssertionError|assert got == ("InvalidParameterValueException", f"Invalid durable execution arn: '{at_bound}'"), (
Issue-Key: lambda.checkpoint-chained-invoke-trace-id-over-8192-characters-rejected|run#10|AssertionError|assert got_at_limit == (
Issue-Key: lambda.checkpoint-durable-execution-malformed-chained-function-name-rejected|run#9|AssertionError|assert answer == ("InvalidParameterValueException", "Invalid checkpoint token"), (
Issue-Key: lambda.durable-callback-failure-error-object-over-one-mib-rejected|_refusal#18|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {answer!r}")
Issue-Key: lambda.durable-callback-after-stop-rejected|run#12|AssertionError|assert live == "SUCCEEDED", f"the answered execution ended {live!r}: {live_detail.get('Error')!r}"
Issue-Key: lambda.durable-chained-invoke-child-execution-timeout-reports-timed-out|run#27|AssertionError|assert by_name.get("slow-leg") == ["ChainedInvokeStarted", "ChainedInvokeTimedOut"], (
Issue-Key: lambda.durable-chained-invoke-of-a-stopped-target-reports-stopped|_wait_for#14|Timeout|time.sleep(2)
Issue-Key: lambda.chained-invoke-of-stopped-execution-records-stop-error|_wait_for#10|Timeout|time.sleep(2)
Issue-Key: lambda.durable-stop-during-wait-records-caller-error|_frozen_history#17|AssertionError|raise AssertionError(f"history of the stopped execution kept changing; last {shape!r}")
Issue-Key: lambda.durable-callback-closed-by-failure-rejects-a-late-success|_until#6|AssertionError|raise AssertionError(f"waited {timeout_s:.0f}s and {what} did not happen: {value!r}")
Issue-Key: lambda.durable-callback-failure-is-recorded-as-callback-failed-in-history|_poll#6|AssertionError|raise AssertionError(f"timed out after {timeout_s:.0f}s until {what}; last={last!r}")
Issue-Key: lambda.durable-history-reports-callback-timeout-error-type|run#15|AssertionError|assert result == {"signed": json.dumps(signature), "receipt": "expired"}, (
Issue-Key: lambda.list-durable-executions-multiple-statuses-rejected|_refusal#20|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Key: lambda.durable-sync-invoke-execution-timeout-over-30-minutes-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected the invocation to be refused, but it returned {result!r}")
Issue-Key: lambda.durable-sync-invoke-over-execution-limit-rejected|_error#20|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: lambda.durable-function-response-stream-invoke-rejected|_refused#18|AssertionError|raise AssertionError(f"expected a refusal, but the call was accepted: {result!r}")
Issue-Key: lambda.get-durable-execution-under-a-non-durable-function-rejected|run#24|AssertionError|assert got == missing, f"GetDurableExecution under the non-durable function answered {got!r}"
Issue-Key: lambda.non-durable-function-runs-every-invoke-despite-reused-execution-name|_named_sync#6|AssertionError|assert "DurableExecutionArn" not in resp, (
Issue-Key: lambda.durable-sync-invoke-past-execution-timeout-reports-function-error|run#13|AssertionError|assert (late["StatusCode"], late["FunctionError"], late["Payload"]) == (200, "Unhandled", expected_error), (
Issue-Key: lambda.durable-closed-execution-name-with-other-payload-rejected|run#23|AssertionError|assert message.startswith(prefix) and _arn_shape(ctx, fn, taken).fullmatch(message[len(prefix):]), (
Issue-Key: lambda.stop-durable-execution-name-past-64-chars-rejected|run#11|AssertionError|assert got == ("ResourceNotFoundException", "Durable Execution does not exist"), (
Issue-Commit: 35f7de95e926ecd075d4f0c5efe73729faf5e0c1

# lambda: the durable-execution RUNTIME surface, the chained-invoke and callback lifecycle, and the durable invoke preconditions still diverge (7 causes)

> _Note: these causes were identified against the code base at commit `35f7de95e926ecd075d4f0c5efe73729faf5e0c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace them back to the current code base._

> _Provenance: these are the UNFIXED causes of `20261128T011751Z-lambda-durable-execution-is-unusable-end-to-end.md` (10 causes). The refusal half of that report — the durable `Marker` sentence, the `Statuses` filter's enum set and order, the callback-id refusal classes and sentences, the one-MiB callback payload bound, the handle's partition and function-name width, `StopDurableExecution`'s not-found sentence, the checkpoint's option ranges, the `TIMED_OUT` execution's own error and the execution-level event name, plus the names the bundled Python SDK publishes — is fixed and that report now sits under `issues/things-that-now-work/`; these causes are unfixed and are re-filed here so their 35 checks are not recorded as working. Every `Issue-Key` and `Issue-Trace-Id` of a check that still fails moved with them._

## Operation
CheckpointDurableExecution

## Description
Cause 1 of 7: the durable invoke EVENT and the durable `LambdaContext` are missing the rest of the runtime surface a durable handler is written against.
AWS: the event a durable invocation hands the handler carries `InitialExecutionState` beside `DurableExecutionArn` and `CheckpointToken`, and the context exposes `create_callback` and `run_in_child_context`.
Emulator: the event carries the ARN and the token (pinned by `tests/all/durable_execution_sdk_runtime.rs`) but no `InitialExecutionState`, so a handler reading it fails `KeyError: 'InitialExecutionState'`; a handler calling `context.create_callback(...)` fails `AttributeError: 'LambdaContext' object has no attribute 'create_callback'`, and one calling `context.run_in_child_context(...)` fails the same way.
Why: a handler written against the published programming model cannot start, so none of the behaviour the checks below are about is reachable from inside the function.
Fix: the durable invoke event construction and the `DurableContext` the python runtime builds (`src/state/execution/durable_sdk_guest.rs`, and the invoke path that builds the event).
Traces: lambda.checkpoint-durable-execution-chained-invoke-tenant-id-pattern-rejected, lambda.durable-callback-heartbeat-lapse-records-callback-timed-out-event, lambda.durable-history-reports-failed-child-context-error, lambda.checkpoint-durable-execution-malformed-token-rejected, lambda.checkpoint-durable-execution-parent-id-over-length-rejected, lambda.checkpoint-durable-execution-token-length-bounds-rejected, lambda.checkpoint-durable-execution-unknown-operation-type-rejected, lambda.checkpoint-repeated-client-token-has-one-effect, lambda.durable-checkpoint-after-execution-failed-rejected, lambda.durable-wait-cancel-checkpoint-records-wait-cancelled, lambda.durable-wait-cancel-checkpoint-records-wait-cancelled-without-its-error, lambda.durable-stopping-a-chained-child-records-chained-invoke-stopped.

Cause 2 of 7: a durable handler's own call to `CheckpointDurableExecution` is refused by the authorization gate.
AWS: a durable function's handler checkpoints its own execution with the token Lambda handed it, and the call is served.
Emulator: the handler's call is answered `AccessDeniedException` — `User: arn:aws:sts::000000000000:assumed-role/<role>/<function> is not authorized to perform: lambda:...` — so a handler that catches `ClientError` reports `{"accepted": false, …}` and one that does not fails the execution.
Why: every check that drives the checkpoint API from inside the function sees an authorization refusal instead of the operation's own answer, so the operation's behaviour is unobservable there.
Fix: which action the durable checkpoint call is judged under, and what the execution role is taken to hold (`src/service/control_plane_authorization.rs`, `src/state/caller_authorization.rs`).
Traces: lambda.checkpoint-durable-execution-malformed-token-rejected, lambda.checkpoint-durable-execution-parent-id-over-length-rejected.

Cause 3 of 7: `CheckpointDurableExecution` refuses a CALLBACK operation type outright, and states its own prose for an `Action` outside the enum.
AWS: a checkpoint may carry an update of operation type `CALLBACK` — Lambda mints the callback id and reports it back through `NewExecutionState` — and an `Action` outside the enum is refused against the value set AWS reports for `OperationAction`.
Emulator: a `CALLBACK` update is refused `InvalidParameterValueException` with emulator-specific prose ("A callback's id is generated by the DurableContext …"), and the `Action` value set is reported in the model's declaration order, for which no recorded answer is available.
Fix: `src/ops/checkpoint_durable_execution.rs` (the `CALLBACK` branch of `planned_update`, which must open a callback through `src/state/durable_callbacks.rs` and report its id), and a recorded row for `OperationAction` in `REPORTED_ENUM_ORDERS` (`src/service.rs`).
Traces: lambda.checkpoint-durable-execution-unknown-update-action-rejected.

Cause 4 of 7: a malformed checkpoint identifier is still reported as a missing execution.
AWS: a `DurableExecutionArn` at the member's own 1024-character maximum that names no execution, an 8192-character trace header and a malformed chained function name are refused by request validation before any execution lookup.
Emulator: the handle's partition, its Region and the width of its function name, execution name and execution id are now read before the lookup (`src/state/durable_execution_arn.rs`), but the recorded 1024-character handle is still resolved and answered as a lookup failure — the recording does not disclose which field of it carries the padding.
Fix: the remaining fields of the composite identifier, plus the chained-invoke options' own validation in `src/ops/checkpoint_durable_execution.rs`.
Traces: lambda.checkpoint-durable-execution-arn-over-1024-chars-rejected, lambda.checkpoint-chained-invoke-trace-id-over-8192-characters-rejected, lambda.checkpoint-durable-execution-malformed-chained-function-name-rejected.

Cause 5 of 7: the callback plane's remaining divergences.
AWS: a callback failure whose `Error` object exceeds one MiB is refused with AWS's own sentence, and a callback signalled after the execution was STOPPED is refused rather than failing the run.
Emulator: the oversize error object is now refused `400 InvalidParameterValueException`, but with this service's own published-quota sentence rather than AWS's (which the recording does not disclose); on the after-stop path the execution ends `FAILED` with `{'ErrorMessage': 'the JSON object must be str, bytes or bytearray, not dict', 'ErrorType': 'TypeError'}` — an internal type error in the bundled SDK's callback polling, not a refusal.
Fix: the sentence in `src/ops/send_durable_execution_callback_failure.rs`, and the callback answer the guest SDK reads in `src/state/execution/durable_sdk_guest.rs`.
Traces: lambda.durable-callback-failure-error-object-over-one-mib-rejected, lambda.durable-callback-after-stop-rejected.

Cause 6 of 7: execution history records the wrong events for chained invokes and callbacks.
AWS: a chained invoke whose child times out records `ChainedInvokeTimedOut`; stopping a chained child records `ChainedInvokeStopped`; a chained invoke of a stopped execution records the stop's error; a failed callback records `CallbackFailed` and a lapsed heartbeat `CallbackTimedOut` with its error type.
Emulator: the timed-out child records `['ChainedInvokeStarted', 'ChainedInvokeFailed']`, the callback lifecycle events never appear for the recorded handlers, and a chained invoke of a stopped target answers `CallableRuntimeError` rather than the stop's own outcome.
Fix: the chained-invoke outcome classification and the callback lifecycle events in the durable state machine (`src/state/durable_steps.rs`, `src/state/durable_callbacks.rs`) and in the guest SDK's `invoke`/`wait_for_callback`.
Traces: lambda.durable-chained-invoke-child-execution-timeout-reports-timed-out, lambda.durable-chained-invoke-of-a-stopped-target-reports-stopped, lambda.chained-invoke-of-stopped-execution-records-stop-error, lambda.durable-stop-during-wait-records-caller-error, lambda.durable-callback-closed-by-failure-rejects-a-late-success, lambda.durable-callback-failure-is-recorded-as-callback-failed-in-history, lambda.durable-history-reports-callback-timeout-error-type, lambda.durable-chained-invoke-of-a-timed-out-durable-target-reports-timed-out.

Cause 7 of 7: the durable INVOKE and READ preconditions, and two refusal messages.
AWS: a synchronous durable invoke with `ExecutionTimeout` over 30 minutes is refused, and so is one past the account execution limit; `InvokeWithResponseStream` against a durable function is refused; `GetDurableExecution` under a non-durable function is refused on the FUNCTION; a non-durable function never answers a `DurableExecutionArn`; a synchronous invoke past the execution timeout answers `200`, `FunctionError: Unhandled` and the timeout's own error document; reusing a CLOSED execution name with a different payload is refused `Execution already started: <arn>`; and a stop naming an execution whose name is past 64 characters is the not-found of the execution.
Emulator: each of those is accepted or answered differently; the `TIMED_OUT` execution's own error is now the timeout's (`{"ErrorMessage": "Execution timed out after <N> seconds."}`), but the synchronous invoke still answers the sandbox's timeout document, and a stop naming a 65-character execution name is refused as a malformed handle rather than as a missing execution.
Fix: the preconditions in `src/ops/invoke.rs` and `src/ops/invoke_with_response_stream.rs`, the function reading in `src/state/durable_execution_arn.rs`, and the name-conflict message in the durable start path (`src/state/function_record.rs`).
Traces: lambda.durable-sync-invoke-execution-timeout-over-30-minutes-rejected, lambda.durable-sync-invoke-over-execution-limit-rejected, lambda.durable-function-response-stream-invoke-rejected, lambda.get-durable-execution-under-a-non-durable-function-rejected, lambda.non-durable-function-runs-every-invoke-despite-reused-execution-name, lambda.durable-sync-invoke-past-execution-timeout-reports-function-error, lambda.durable-closed-execution-name-with-other-payload-rejected, lambda.stop-durable-execution-name-past-64-chars-rejected, lambda.list-durable-executions-multiple-statuses-rejected.

## Evidence
From the `simparity-behavioral-aws-v1` replay against the emulator built from this checkout, 35 of the bundle's 49 checks still fail:

```
execution ended 'FAILED' with error {'ErrorMessage': "'InitialExecutionState'", 'ErrorType': 'KeyError'}
got 'FAILED' with error {'ErrorMessage': "'LambdaContext' object has no attribute 'create_callback'", 'ErrorType': 'AttributeError'}
a checkpoint with the token Lambda issued to the handler was refused: ClientError('An error occurred (AccessDeniedException) when calling the CheckpointDurableExecution operation: …')
expected one ChainedInvokeSucceeded and one ChainedInvokeTimedOut, history was ['ExecutionStarted', 'ChainedInvokeStarted', 'ChainedInvokeSucceeded', 'ChainedInvokeStarted', 'ChainedInvokeFailed', 'ExecutionSucceeded']
```

## Steps to Reproduce
Replay the 35 check ids in `Issue-Trace-Ids`. Minimal repros: (1) deploy a durable handler that reads `event['InitialExecutionState']`, calls `context.create_callback(...)` or `context.run_in_child_context(...)` and invoke it; (2) have a durable handler call `checkpoint_durable_execution` with the token it was handed; (3) `send-durable-execution-checkpoint` with an update of type `CALLBACK`; (4) chain a durable invoke whose child times out, or stop a chained child, then read `get-durable-execution-history`; (5) durable `invoke` with `ExecutionTimeout` over 1800s, `invoke-with-response-stream` against a durable function, and `get-durable-execution` under a function with no `DurableConfig`.
