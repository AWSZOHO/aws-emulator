Issue-Source: trace-sweep-divergence
Issue-Trace: start-execution-trace-id-header-length-and-form
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: start-execution-trace-id-header-length-and-form
Issue-Shape-Id: com.amazonaws.sfn#AWSStepFunctions
Issue-Key: states|StartExecution|4xx->2xx|$.__type
Issue-Key: states|StartExecution|4xx->2xx|$.message
Issue-Key: states|StartExecution|4xx->2xx|status
Issue-Key: states|DescribeExecution|4xx->2xx|$.__type
Issue-Key: states|DescribeExecution|4xx->2xx|$.message
Issue-Key: states|DescribeExecution|4xx->2xx|status
Issue-Key: states|ListExecutions|2xx->2xx|$.executions[*]
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 0fd31235404bb2997627684d0ce9754d2b271596

# StartExecution does not enforce the traceHeader length limit

> _Note: this issue was identified against the code base at commit `0fd31235404bb2997627684d0ce9754d2b271596`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
The emulator does not apply the modeled `traceHeader` constraint on StartExecution, so an execution AWS refuses is created and then stays visible through the read APIs. 3 causes, all on service `states`.

Cause 1 of 3 — StartExecution accepts a traceHeader longer than 256 characters (fixture start-execution-trace-id-header-length-and-form, step task#5).
AWS: Smithy: StartExecution input member `traceHeader` targets `TraceHeader` with `@length(min 0, max 256)` and `@pattern ^\p{ASCII}*$`; StartExecution's errors include `ValidationException` (client, httpError 400). Recorded response: HTTP 400, `__type` = `com.amazonaws.swf.service.v2.model#ValidationException`, message `1 validation error detected: Value <traceHeader value> failed to satisfy constraint: Member must have length less than or equal to 256`. Fixed text: `1 validation error detected: Value ` ... ` failed to satisfy constraint: Member must have length less than or equal to 256`; the only variable part is the submitted traceHeader value echoed in the middle, and the limit (256) comes from the model.
Emulator: HTTP 200 with an executionArn; no `__type`, no `message`.
Why: a client relying on the constraint-violation refusal (or on the validation message naming the limit) believes an over-limit X-Ray trace header was accepted by AWS, and gets an execution AWS would never have started.
Fix: StartExecution's input validation (the modeled length/pattern constraint on traceHeader).

Cause 2 of 3 — DescribeExecution answers 200 for an execution ARN that must not exist (fixture start-execution-trace-id-header-length-and-form, step task#6).
AWS: Smithy: DescribeExecution errors include `ExecutionDoesNotExist` (client, httpError 400). Recorded response: HTTP 400, `__type` = `com.amazonaws.swf.service.v2.model#ExecutionDoesNotExist`, message `Execution Does Not Exist: '<executionArn>'` — fixed text `Execution Does Not Exist: ` followed by the requested ARN in single quotes, taken from the request.
Emulator: HTTP 200 describing the execution the refused StartExecution wrongly created.
Why: the negative path a client probes for never triggers; the emulator reports an execution AWS has no record of.
Fix: follows from cause 1 (the execution must never enter state); the DescribeExecution handler must still raise ExecutionDoesNotExist with this message for an unknown ARN.

Cause 3 of 3 — ListExecutions returns an extra execution for the rejected start (fixture start-execution-trace-id-header-length-and-form, step task#9).
AWS: Smithy: ListExecutions output `executions` is required; it lists only executions that were actually started. The recording's second entry is the at-limit execution (the one whose traceHeader is exactly 256 characters and is therefore accepted); the over-limit one is absent entirely. Variable parts of each entry (ARNs, names, dates) come from the state machine and the accepted StartExecution calls.
Emulator: the list's entry at index 1 is the over-limit execution (`status` SUCCEEDED), i.e. a run that should not exist, which also displaces the at-limit execution the recording expects there.
Why: a client enumerating a state machine's runs sees a phantom execution and, because ordering shifts, misreads which of its starts actually took effect.
Fix: follows from cause 1 — the execution store must not hold a run whose StartExecution was refused; ListExecutions reads it unchanged.

No open issue covers these; the open `states`/sfn issues concern task dispatch and service integrations, not StartExecution input validation.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 1485 steps, 36 mismatched).

Cause 1 — StartExecution, start-execution-trace-id-header-length-and-form#task#5: expected status 400, got 200; `$.__type` missing (expected `com.amazonaws.swf.service.v2.model#ValidationException`); `$.message` missing (expected '1 validation error detected: Value Root=1-6a2b3c4d-dddddddddddddddddddddddd;Sampled=0;Fill=gggg...hh failed to satisfy constraint: Member must have length less than or equal to 256').

Cause 2 — DescribeExecution, start-execution-trace-id-header-length-and-form#task#6: expected 400, got 200; `$.__type` missing (expected `com.amazonaws.swf.service.v2.model#ExecutionDoesNotExist`); `$.message` missing (expected "Execution Does Not Exist: '<executionArn ...:header-trace-over-limit>'").

Cause 3 — ListExecutions, start-execution-trace-id-header-length-and-form#task#9: status 200 both sides; `$.executions[1]` extra — expected the `header-trace-at-limit` execution entry (name 'header-trace-at-limit', status SUCCEEDED, redriveCount 0, dates not asserted), got the `header-trace-over-limit` execution entry instead.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay start-execution-trace-id-header-length-and-form step task#5 — StartExecution with a `traceHeader` longer than the modeled 256-character maximum; expect HTTP 400 ValidationException, observe HTTP 200.
3. Replay step task#6 — DescribeExecution on the executionArn that start produced; expect HTTP 400 ExecutionDoesNotExist, observe HTTP 200.
4. Replay step task#9 — ListExecutions on the state machine; expect only the accepted (at-limit) execution, observe the over-limit one at index 1.
