Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda.durable-callback-failure-error-object-over-one-mib-rejected lambda.durable-chained-invoke-of-a-stopped-target-reports-stopped lambda.durable-chained-invoke-of-a-timed-out-durable-target-reports-timed-out lambda.durable-execution-past-its-timeout-ends-timed-out-with-its-timeout-message lambda.get-durable-execution-arn-in-a-foreign-partition-rejected lambda.list-durable-executions-multiple-statuses-rejected lambda.stop-durable-execution-error-payload-reaches-history lambda.stop-durable-execution-unknown-execution-rejected lambda.stream-self-invocation-chain-stopped-by-recursion-guardrail-rejected
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda.durable-callback-failure-error-object-over-one-mib-rejected|run#19|AssertionError|assert got == ("InvalidParameterValueException",
Issue-Key: lambda.durable-chained-invoke-of-a-stopped-target-reports-stopped|run#23|AssertionError|assert result == {"fast": {"paused": 0}, "slow": "CallableRuntimeError"}, (
Issue-Key: lambda.durable-chained-invoke-of-a-timed-out-durable-target-reports-timed-out|run#22|AssertionError|assert len(succeeded) == 1 and len(timed_out) == 1, (
Issue-Key: lambda.durable-execution-past-its-timeout-ends-timed-out-with-its-timeout-message|run#26|AssertionError|assert details == {}, f"ExecutionTimedOutDetails carried {details!r}, expected an empty object"
Issue-Key: lambda.get-durable-execution-arn-in-a-foreign-partition-rejected|run#18|AssertionError|assert got == ("InvalidParameterValueException", "Invalid Durable Execution ARN"), (
Issue-Key: lambda.list-durable-executions-multiple-statuses-rejected|run#22|AssertionError|assert got == expected, f"two Statuses entries were answered {got!r}, expected {expected!r}"
Issue-Key: lambda.stop-durable-execution-error-payload-reaches-history|run#33|AssertionError|assert "Payload" not in compact_error and compact_error.get("Truncated") is True, (
Issue-Key: lambda.stop-durable-execution-unknown-execution-rejected|run#13|AssertionError|assert read == ("ResourceNotFoundException", "Durable Execution does not exist"), (
Issue-Key: lambda.stream-self-invocation-chain-stopped-by-recursion-guardrail-rejected|_start_chain#10|AssertionError|assert failure is None, f"the top-level invocation failed with {failure!r}: {payload[:300]!r}"
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 986b7f2d6e7f25f95f946bb08dce5f295d31bd82

# lambda: 9 net-new causes in the durable-execution surface and InvokeWithResponseStream — four refusal texts/codes are the emulator's own wording, chained invokes of stopped/timed-out targets are mis-reported, timeout and stop event details carry the wrong EventError, and an in-function InvokeWithResponseStream answers a null EventStream

> _Note: this issue was identified against the code base at commit `986b7f2d6e7f25f95f946bb08dce5f295d31bd82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendDurableExecutionCallbackFailure, StopDurableExecution, GetDurableExecution, ListDurableExecutions, InvokeWithResponseStream

## Description
Nine net-new root causes, all in the lambda service. Each is numbered with its own failing check id. None is marked ALREADY FILED or OWNED in the replay report; the open durable-execution issues 20261129T090000Z-lambda-durable-execution-runtime-surface-chained-invokes-callback-lifecycle-and-invoke-preconditions.md and 20261213T014831Z-lambda-durable-execution-8-net-new-causes-the.md cover other checks in this area but carry none of these replay keys, and 20261128T180000Z-lambda-response-streaming-is-buffered-to-completion-and-re-framed.md does not carry cause 9's.

Cause 1 of 9 — SendDurableExecutionCallbackFailure refuses an oversized Error object with the generic request-size text instead of the error-object-size text.
Check: lambda.durable-callback-failure-error-object-over-one-mib-rejected
AWS: Smithy: SendDurableExecutionCallbackFailure (POST /2025-12-01/durable-execution-callbacks/{CallbackId}/fail) models Error as the httpPayload of shape ErrorObject and lists InvalidParameterValueException (client, httpError 400). An Error object over 1 MiB is refused 400 InvalidParameterValueException with the message 'Error object size must be less than or equal to 1048576 bytes.' — the whole sentence is fixed text; 1048576 is the modelled limit, not a recorded value — and the execution stays RUNNING with no CallbackFailed event recorded.
Emulator: answers InvalidParameterValueException with 'Request must be smaller than 1048576 bytes for the SendDurableExecutionCallbackFailure operation' — a generic whole-request-size refusal rather than the member-specific one.
Why: a client matching on the documented message (or distinguishing 'my Error object is too big' from 'my whole request is too big') mis-classifies the refusal and cannot tell which member to shrink.
Fix: the SendDurableExecutionCallbackFailure handler's validation of the Error payload.

Cause 2 of 9 — a chained invoke of a STOPPED durable target returns normally instead of raising, and no ChainedInvokeStopped event is recorded.
Check: lambda.durable-chained-invoke-of-a-stopped-target-reports-stopped
AWS: Smithy: ChainedInvokeStoppedDetails carries a required Error member of shape EventError {Payload: ErrorObject, Truncated: boolean}; StopDurableExecution is modelled with an Error httpPayload. When a durable target reached by a chained invoke ends STOPPED, the chained invoke fails in the caller — the caller's handler sees a CallableRuntimeError — and the caller's history records exactly one ChainedInvokeStopped event, named for that chained invoke, whose ChainedInvokeStoppedDetails is {'Error': {'Payload': {}, 'Truncated': False}} when the stop carried no error payload.
Emulator: the chained invoke returns normally — the caller's result for the held call is the string 'returned' where AWS yields 'CallableRuntimeError' — so no stopped outcome is surfaced and no ChainedInvokeStopped event is written.
Why: a durable workflow cannot detect that a child it invoked was stopped; it proceeds as if the child succeeded and its history has no record of the stop.
Fix: the chained-invoke completion path of the durable-execution engine, where a target's terminal status is mapped to the caller's outcome and history event.

Cause 3 of 9 — a chained invoke of a TIMED_OUT durable target is recorded as ChainedInvokeFailed instead of ChainedInvokeTimedOut.
Check: lambda.durable-chained-invoke-of-a-timed-out-durable-target-reports-timed-out
AWS: Smithy: ChainedInvokeTimedOutDetails is a distinct shape from the failed-details shape and carries a required Error of shape EventError. A chained invoke whose durable target ends TIMED_OUT is recorded as one ChainedInvokeTimedOut event in the caller's history; the recorded history for this scenario is ['ExecutionStarted','ChainedInvokeStarted','ChainedInvokeSucceeded','ChainedInvokeStarted','ChainedInvokeTimedOut','ExecutionSucceeded'].
Emulator: records ChainedInvokeFailed in that position — history was ['ExecutionStarted','ChainedInvokeStarted','ChainedInvokeSucceeded','ChainedInvokeStarted','ChainedInvokeFailed','ExecutionSucceeded'] — so the timeout is indistinguishable from an ordinary failure.
Why: a caller or operator reading the history cannot tell a child timeout from a child error, and retry/alarm logic keyed on ChainedInvokeTimedOut never fires.
Fix: the chained-invoke terminal-status-to-event mapping in the durable-execution engine's history writer.

Cause 4 of 9 — the ExecutionTimedOut history event carries an Error payload where ExecutionTimedOutDetails must be empty.
Check: lambda.durable-execution-past-its-timeout-ends-timed-out-with-its-timeout-message
AWS: Smithy: ExecutionTimedOutDetails has a single, OPTIONAL Error member of shape EventError (unlike ChainedInvokeStoppedDetails/ChainedInvokeTimedOutDetails/ExecutionStoppedDetails, whose Error is required). For an execution that exceeds its own ExecutionTimeout, the ExecutionTimedOut event closes the history with ExecutionTimedOutDetails as an empty object {}; the reason is reported by GetDurableExecution, whose Error is exactly {'ErrorMessage': 'Execution timed out after <ExecutionTimeout> seconds.'} — 'Execution timed out after ' and ' seconds.' are fixed text and the number is the configured ExecutionTimeout from the request.
Emulator: the event carries ExecutionTimedOutDetails = {'Error': {'Payload': {'ErrorMessage': 'Execution timed out after 10 seconds.'}, 'Truncated': False}} — the timeout message is duplicated into the history event's details instead of being left empty.
Why: a consumer that treats a non-empty ExecutionTimedOutDetails.Error as an additional, distinct error sees a phantom error payload on every timed-out execution.
Fix: the durable-execution history serializer for the ExecutionTimedOut event.

Cause 5 of 9 — GetDurableExecution on an ARN in a foreign partition is refused with the emulator's own wording.
Check: lambda.get-durable-execution-arn-in-a-foreign-partition-rejected
AWS: Smithy: GetDurableExecution's DurableExecutionArn is an httpLabel constrained by pattern ^arn:([a-zA-Z0-9-]+):lambda:...$ and the operation lists InvalidParameterValueException (client, httpError 400). An execution ARN whose partition is not this endpoint's is refused 400 InvalidParameterValueException with the message 'Invalid Durable Execution ARN' — the entire message is fixed text and carries no request value.
Emulator: answers InvalidParameterValueException with "Invalid durable execution arn: '<the ARN sent>'" — different capitalisation, a colon, and the offending ARN interpolated.
Why: clients matching the documented message do not recognise the refusal, and echoing the ARN leaks a value AWS deliberately omits.
Fix: the ARN validation in the GetDurableExecution handler.

Cause 6 of 9 — ListDurableExecutions with two Statuses entries is refused as a Smithy constraint violation instead of the service's own parameter refusal.
Check: lambda.list-durable-executions-multiple-statuses-rejected
AWS: recorded behavior only — ListDurableExecutions is not present in this checkout's lambda Smithy model, so the requirement comes from the recording: more than one Statuses entry is refused 400 InvalidParameterValueException with the message 'Cannot filter by more than one status' (the whole message is fixed text, with no request value interpolated).
Emulator: answers ValidationException with "1 validation error detected: Value '[SUCCEEDED, FAILED]' at 'statuses' failed to satisfy constraint: Member must have length less than or equal to 1" — a generic Smithy length-constraint report under a different error code, with the submitted statuses echoed.
Why: the error code itself is wrong, so a client catching InvalidParameterValueException does not catch this refusal at all, and retry/validation logic keyed on the service's message cannot match.
Fix: the ListDurableExecutions handler's Statuses validation — it must refuse the multi-status filter itself rather than leaving it to the generic constraint validator.

Cause 7 of 9 — a stop error recorded in history reports Truncated=False with an empty Payload where AWS reports Truncated=True and omits Payload.
Check: lambda.stop-durable-execution-error-payload-reaches-history
AWS: Smithy: EventError has members Payload (ErrorObject) and Truncated (boolean), both optional; ExecutionStoppedDetails.Error is required. When the execution data is not included, the stop error in history carries only Truncated=True and no Payload member at all — the payload is withheld, and Truncated is the flag that says so.
Emulator: the stop error is {'Truncated': False} — no Payload, but Truncated reported as False, i.e. it claims nothing was withheld while the payload is in fact absent.
Why: a reader cannot distinguish 'this stop genuinely carried no error payload' from 'the payload was withheld because execution data was not included', so it concludes the stop had no error information.
Fix: the EventError serialization in the durable-execution history reader, where execution data is excluded.

Cause 8 of 9 — StopDurableExecution/GetDurableExecution for a never-started execution is refused with the emulator's own wording.
Check: lambda.stop-durable-execution-unknown-execution-rejected
AWS: Smithy: StopDurableExecution (POST /2025-12-01/durable-executions/{DurableExecutionArn}/stop) and GetDurableExecution both list ResourceNotFoundException (client, httpError 404). Reading or stopping an execution that was never started is refused 404 ResourceNotFoundException with the message 'Durable Execution does not exist' — the whole message is fixed text and the ARN is not echoed.
Emulator: answers ResourceNotFoundException with 'Durable execution not found: <the ARN sent>' — different wording and the ARN interpolated.
Why: clients matching the documented message do not recognise the not-found refusal.
Fix: the not-found path of the durable-execution lookup shared by the StopDurableExecution and GetDurableExecution handlers.

Cause 9 of 9 — InvokeWithResponseStream called from inside a function answers a response whose EventStream is null.
Check: lambda.stream-self-invocation-chain-stopped-by-recursion-guardrail-rejected
AWS: Smithy: InvokeWithResponseStream answers an event-stream body (application/vnd.amazon.eventstream) that the SDK binds to the response member EventStream, an iterable yielding PayloadChunk and InvokeComplete events; InvokeComplete.ErrorCode is absent for a successful invocation. A handler calling the operation with the runtime's bundled SDK must be able to iterate resp['EventStream'].
Emulator: resp['EventStream'] is null, so the handler's `for event in resp["EventStream"]` raises, and the top-level invocation comes back with an Unhandled function error: errorType 'TypeError', errorMessage "'NoneType' object is not iterable" from the handler's drain loop. The whole recursion-guardrail scenario therefore reaches no verdict.
Why: any function (or client) that streams a response gets no stream at all — not a short or re-framed one — so response streaming is unusable from inside the sandbox and the RecursiveLoop guardrail it was exercising can never be observed.
Fix: the InvokeWithResponseStream serializer / response path, so the operation answers an event-stream body with PayloadChunk and InvokeComplete frames on the in-sandbox endpoint as well as the external one.

## Evidence
Verbatim from the replay report, one block per cause:

Cause 1 — expected ('InvalidParameterValueException', 'Error object size must be less than or equal to 1048576 bytes.'); actual: AssertionError: a failure callback carrying 1048577 bytes of ErrorData answered ('InvalidParameterValueException', 'Request must be smaller than 1048576 bytes for the SendDurableExecutionCallbackFailure operation')

Cause 2 — expected caller result {'fast': {'paused': 0}, 'slow': 'CallableRuntimeError'} plus one ChainedInvokeStopped event; actual: AssertionError: the caller returned {'fast': {'paused': 0}, 'slow': 'returned'}

Cause 3 — expected one ChainedInvokeSucceeded and one ChainedInvokeTimedOut; actual: AssertionError: expected one ChainedInvokeSucceeded and one ChainedInvokeTimedOut, history was ['ExecutionStarted', 'ChainedInvokeStarted', 'ChainedInvokeSucceeded', 'ChainedInvokeStarted', 'ChainedInvokeFailed', 'ExecutionSucceeded']; caller result {'fast': {'paused': 0}, 'slow': 'CallableRuntimeError'}

Cause 4 — expected ExecutionTimedOutDetails == {}; actual: AssertionError: ExecutionTimedOutDetails carried {'Error': {'Payload': {'ErrorMessage': 'Execution timed out after 10 seconds.'}, 'Truncated': False}}, expected an empty object

Cause 5 — expected ('InvalidParameterValueException', 'Invalid Durable Execution ARN'); actual: AssertionError: the execution ARN moved to the aws-cn partition was answered ('InvalidParameterValueException', "Invalid durable execution arn: 'arn:aws-cn:lambda:us-west-2:000000000000:function:sim2real-gdxp-durable-cc0c55676380:$LATEST/durable-execution/exec-93bb8a885a58/e03580e50d384916854175b7d8c23e8c'")  [the ARN is a per-run value; the divergence is the wording and the fact that it is echoed at all]

Cause 6 — expected ('InvalidParameterValueException', 'Cannot filter by more than one status'); actual: AssertionError: two Statuses entries were answered ('ValidationException', "1 validation error detected: Value '[SUCCEEDED, FAILED]' at 'statuses' failed to satisfy constraint: Member must have length less than or equal to 1")

Cause 7 — expected the stop error to carry only Truncated=True with no Payload member; actual: AssertionError: without execution data the stop error should carry only Truncated=True, got {'Truncated': False}

Cause 8 — expected ('ResourceNotFoundException', 'Durable Execution does not exist'); actual: AssertionError: reading the never-started execution answered ('ResourceNotFoundException', 'Durable execution not found: arn:aws:lambda:us-west-2:000000000000:function:sim2real-dsnf-fn-401d31157613:$LATEST/durable-execution/sim2real-never-started-ef32a8e81c45/2d4e52d1acbf4feca990ec9c4cc0fdff')  [the ARN is a per-run value; the divergence is the wording and the echo]

Cause 9 — expected resp['EventStream'] to be an iterable of PayloadChunk/InvokeComplete events; actual: AssertionError: the top-level invocation failed with 'Unhandled': b'{"errorMessage": "\'NoneType\' object is not iterable", "errorType": "TypeError", ... "stackTrace": ["  File \\"/var/task/chain.py\\", line 41, in handler\\n    payload, failure = _drain(resp)\\n", "  File \\"/var/task/chain.py\\", line 15, in _drain\\n    for' — the request id in that body is a per-run value and is not part of the requirement.

## Steps to Reproduce
Cause 1: start a durable execution that waits for a callback; call SendDurableExecutionCallbackFailure with Error={'ErrorType':'ReviewRejected','ErrorData': 'd'*1048577}. Expect 400 InvalidParameterValueException 'Error object size must be less than or equal to 1048576 bytes.', the execution still RUNNING and no CallbackFailed event.
Cause 2: from a durable caller, chain-invoke a durable target twice (one fast, one long-held); StopDurableExecution on the held target run; read the caller's result and history. Expect the held chained call to raise CallableRuntimeError in the caller and one ChainedInvokeStopped event.
Cause 3: same shape, but let the held target run exceed its own ExecutionTimeout instead of stopping it; read the caller's history. Expect one ChainedInvokeTimedOut event (not ChainedInvokeFailed).
Cause 4: start a durable execution whose wait exceeds its configured ExecutionTimeout; read GetDurableExecutionHistory. Expect the closing ExecutionTimedOut event's ExecutionTimedOutDetails to be {} and GetDurableExecution's Error to be {'ErrorMessage': 'Execution timed out after <ExecutionTimeout> seconds.'}.
Cause 5: call GetDurableExecution with a well-formed execution ARN whose partition is changed to aws-cn. Expect 400 InvalidParameterValueException 'Invalid Durable Execution ARN'.
Cause 6: call ListDurableExecutions with Statuses=['SUCCEEDED','FAILED']. Expect 400 InvalidParameterValueException 'Cannot filter by more than one status'.
Cause 7: stop a durable execution with an Error payload, then read its history without including execution data. Expect the stop error to carry only Truncated=True and no Payload.
Cause 8: call StopDurableExecution (and GetDurableExecution) with a well-formed execution ARN for an execution that was never started. Expect 404 ResourceNotFoundException 'Durable Execution does not exist'.
Cause 9: deploy a Python function that calls lambda:InvokeWithResponseStream on itself with the runtime's bundled SDK and iterates resp['EventStream']; invoke it with InvokeWithResponseStream. Expect an iterable event stream of PayloadChunk/InvokeComplete frames at both levels; observe EventStream is null and the handler raises TypeError.
