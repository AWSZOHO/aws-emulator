Issue-Source: trace-sweep-divergence
Issue-Trace: lambda-durable-execution-pause-resume-delete
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: lambda-durable-execution-pause-resume-delete lambda-durable-pause-resume-delete-unknown-execution
Issue-Shape-Id: com.amazonaws.lambda#AWSGirApiService
Issue-Key: lambda|GetDurableExecution|2xx->2xx|$.FunctionArn
Issue-Key: lambda|GetDurableExecution|2xx->2xx|$.TraceHeader
Issue-Key: lambda|DeleteDurableExecution|4xx->4xx|$.message
Issue-Key: lambda|GetDurableExecution|4xx->4xx|$.Message
Issue-Key: lambda|DeleteDurableExecution|4xx->4xx|$.Message
Issue-Key: lambda|Invoke|2xx->2xx|$headers.x-amz-durable-execution-arn
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 25208730feb4a9edc212952d5e0098fe67f1a24d

# lambda durable executions: the execution ARN is unqualified and every refusal message is the emulator's own wording

> _Note: this issue was identified against the code base at commit `25208730feb4a9edc212952d5e0098fe67f1a24d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDurableExecution

## Description
5 causes in the durable-execution read/delete surface. All five are about identity (the ARN the emulator publishes) and refusal wording.

Cause 1 of 5: GetDurableExecution returns an unqualified FunctionArn and omits TraceHeader.
AWS: Smithy: GetDurableExecutionResponse.FunctionArn is required and targets NameSpacedFunctionArn, whose pattern permits a trailing version/alias qualifier `:(\$LATEST(\.PUBLISHED)?|[a-zA-Z0-9-_]+)`; the recording shows AWS returns the QUALIFIED ARN of the version the execution ran, i.e. `arn:aws:lambda:<region>:<account>:function:<name>:$LATEST`. The response also carries TraceHeader with an XAmznTraceId.
Emulator: returns the bare `arn:aws:lambda:<region>:<account>:function:<name>` with no `:<qualifier>` suffix, and omits TraceHeader entirely.
Why: a client that derives the executing version from FunctionArn, or that correlates the execution with X-Ray via XAmznTraceId, has nothing to read; the ARN it echoes back is not the one Lambda's own durable-execution ARN embeds.
Fix: GetDurableExecution's serializer plus the durable-execution state (record the qualifier the execution ran under and the trace header assigned at start).
Traces: lambda-durable-execution-pause-resume-delete#task#9 and #task#12; lambda-durable-pause-resume-delete-unknown-execution#task#10, #task#12, #task#14, #task#16 (6 steps in the cluster).

Cause 2 of 5: the non-terminal DeleteDurableExecution refusal is reworded.
AWS: deleting an execution that is not in a terminal state is refused 409 (Smithy: ResourceConflictException, httpError 409) with the fixed sentence 'Durable Execution is not in a terminal state and cannot be deleted.' — no variable part at all.
Emulator: the same 409 and error class, but the message is its own prose: 'The durable execution <arn> is PAUSED: this operation is only valid for a durable execution that is in a terminal state (SUCCEEDED, FAILED, STOPPED, or TIMED_OUT)'.
Why: a client matching the documented sentence (or a human comparing log output) does not recognize the refusal; the emulator also discloses the current status, which AWS's message does not.
Fix: DeleteDurableExecution's handler — the terminal-state guard's message text.
Traces: lambda-durable-execution-pause-resume-delete#task#10.

Cause 3 of 5: GetDurableExecution's not-found message is reworded.
AWS: 404 ResourceNotFoundException with the fixed message 'Durable Execution does not exist' (member $.Message) — no variable part.
Emulator: 404 with 'Durable execution not found: <durable-execution ARN>' — different fixed text, plus an ARN AWS does not include.
Why: callers keying on the message cannot tell a missing execution from any other not-found; the leaked ARN is the emulator's own rendering.
Fix: GetDurableExecution's not-found path.
Traces: lambda-durable-execution-pause-resume-delete#task#14.

Cause 4 of 5: DeleteDurableExecution's not-found message is reworded the same way.
AWS: 404 ResourceNotFoundException, $.Message = 'Durable Execution does not exist'.
Emulator: 'Durable execution not found: <durable-execution ARN>'.
Why: as cause 3 — a delete that is idempotent-after-delete on AWS reports a non-AWS sentence here.
Fix: DeleteDurableExecution's not-found path.
Traces: lambda-durable-execution-pause-resume-delete#task#15.

Cause 5 of 5: Invoke's X-Amz-Durable-Execution-Arn header does not match the recorded ARN shape.
AWS: Smithy: InvocationResponse.DurableExecutionArn is bound to header X-Amz-Durable-Execution-Arn and targets DurableExecutionArn, pattern `^arn:([a-zA-Z0-9-]+):lambda:([a-zA-Z0-9-]+):(\d{12}):function:([a-zA-Z0-9_-]+):(\$LATEST(?:\.PUBLISHED)?|[0-9]+)/durable-execution/([a-zA-Z0-9_-]+)/([a-zA-Z0-9_-]+)$`. The fixture asserts this header by SHAPE, and AWS's value satisfies that shape.
Emulator: the 202 response carries a header whose value fails the recorded shape assertion. Hypothesis: the trailing execution-id segment the emulator emits is a 32-character unhyphenated hex string, where AWS emits a hyphenated UUID — the same unhyphenated id appears inside the emulator's own messages in causes 3 and 4.
Why: a client that parses the header to build a GetDurableExecution/DeleteDurableExecution ARN, or that validates it against the modelled pattern/format, rejects or mis-parses the emulator's value.
Fix: the durable-execution id generator in the durable-execution state, and the Invoke serializer that renders this header.
Traces: lambda-durable-pause-resume-delete-unknown-execution#task#9.

Note: two open issues describe the same surface — 20261217T065200Z-lambda-durable-executions-6-causes-every-delete-get.md and 20261216T081749Z-lambda-9-net-new-causes-in-the-durable.md. Neither carries the replay keys for the five clusters above (the replay report lists them as unowned), so they are filed here.

## Evidence
Cause 1 — lambda-durable-execution-pause-resume-delete#task#9 (200/200): $.FunctionArn expected 'arn:aws:lambda:us-west-2:000000000000:function:<fn>:$LATEST', got the same ARN without ':$LATEST'; $.TraceHeader expected {'XAmznTraceId': <shaped>}, got None.
Cause 2 — #task#10 (409/409): $.message expected 'Durable Execution is not in a terminal state and cannot be deleted.', got 'The durable execution <arn> is PAUSED: this operation is only valid for a durable execution that is in a terminal state (SUCCEEDED, FAILED, STOPPED, or TIMED_OUT)'.
Cause 3 — #task#14 (404/404): $.Message expected 'Durable Execution does not exist', got 'Durable execution not found: <arn>'.
Cause 4 — #task#15 (404/404): identical message divergence on DeleteDurableExecution.
Cause 5 — lambda-durable-pause-resume-delete-unknown-execution#task#9 (202/202): $headers.x-amz-durable-execution-arn shape_mismatch against the recorded shape.

## Steps to Reproduce
1. Replay fixture lambda-durable-execution-pause-resume-delete: start a durable execution and GET /2025-12-01/durable-executions/{arn} (task#9) — compare FunctionArn's qualifier and the presence of TraceHeader (cause 1). DELETE the same ARN while the execution is PAUSED (task#10) and compare the 409 message (cause 2). Delete the execution, then GET (task#14) and DELETE (task#15) it again and compare the 404 $.Message (causes 3, 4).
2. Replay fixture lambda-durable-pause-resume-delete-unknown-execution task#9: Invoke with X-Amz-Durable-Execution-Name set and validate the X-Amz-Durable-Execution-Arn response header against the modelled DurableExecutionArn pattern (cause 5).
