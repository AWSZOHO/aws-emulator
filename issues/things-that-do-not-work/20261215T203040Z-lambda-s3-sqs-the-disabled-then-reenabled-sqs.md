Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative
Issue-Key: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative|run#18|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: cbc07e05d72ff6acd76ee32847f259ce393ba69e

# lambda__s3__sqs: the disabled-then-reenabled SQS event source mapping reaches no verdict — the mapping's own delivery calibration never completes inside the per-check budget

> _Note: this issue was identified against the code base at commit `cbc07e05d72ff6acd76ee32847f259ce393ba69e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEventSourceMapping

## Description
One net-new root cause, grounded in the single failing check listed under the `lambda__s3__sqs` heading. The same check name under the `lambda__pipes__sqs` heading is marked OWNED by 20261126T113031Z-lambda-pipes-sqs-an-sqs-event-source-mapping--r2.md and was skipped; this instance is not owned by that or any other open issue (see also open 20261210T203131Z-lambda-sqs-an-sqs-event-source-mapping-with--r2.md and open 20261208T132500Z-events-lambda-sqs-an-sqs-event-source-mapping--r5.md, neither of which carries this check's replay key), so it is filed here.

Cause 1 of 1: an enabled SQS event source mapping does not deliver inside the budget, so the disabled/re-enabled contract is never reached.
  AWS: Smithy — lambda models `CreateEventSourceMapping`/`UpdateEventSourceMapping` with `Enabled`, `BatchSize` and `EventSourceArn`, and `GetEventSourceMapping` reports `State`. Recorded behavior: an ENABLED mapping over an SQS queue delivers a sent message to the function promptly (the recording first calibrates the live delivery latency of that very mapping); a mapping set `Enabled=false` delivers nothing for a window sized from that measured latency; and setting it back to `Enabled=true` delivers the message that was queued while it was disabled, exactly once.
  Emulator: the check produces no verdict at all — `Error: Check timed out after 60.0s`. The whole per-check budget is consumed before any of the three phases concludes; the first phase is the calibration poll for a delivery on an ENABLED mapping, so the recording's very first expectation (an enabled mapping delivers) is what fails to be met in time. Hypothesis: the enabled mapping never polls the queue, so the calibration loop spins to the budget and the disabled and re-enabled phases are never reached.
  Why: a client cannot rely on an event source mapping at all on this path — a message sent to a queue with an enabled mapping is not handed to the function, and because nothing is ever delivered, `Enabled=false` is indistinguishable from `Enabled=true` and re-enabling never drains what was queued while the mapping was off. The negative contract the recording exists to pin (a disabled mapping suppresses delivery) is vacuously "satisfied" by a mapping that never delivers at all.
  Fix: the event source mapping poller for SQS sources — the component that must poll the queue for an ENABLED mapping, stop polling when `Enabled=false`, and resume and drain on re-enable.
  Traces: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative.

## Evidence
Expected: (a) with the mapping Enabled=true, a message sent to the queue is delivered to the function and a per-invocation report lands in the report bucket within the mapping's measured delivery latency; (b) with Enabled=false, a message queued during that window is not delivered; (c) after Enabled=true again, that same message is delivered exactly once.
Actual: no response at all within the budget — `Error: Check timed out after 60.0s`, with the run cut off during the enabled-mapping calibration poll, so no delivery, no suppression and no drain-on-re-enable is ever observed.

## Steps to Reproduce
1. Create an S3 report bucket, an execution role, an SQS queue and a python function that writes a report of the SQS records it received to the bucket.
2. CreateEventSourceMapping(FunctionName=<fn>, EventSourceArn=<queue arn>, BatchSize=1, Enabled=true).
3. SendMessage to the queue and poll the bucket for the report: no report arrives.
4. UpdateEventSourceMapping(Enabled=false), send a second message, then UpdateEventSourceMapping(Enabled=true) and poll again.
5. Observe the check is cut off at the 60 s budget before the enabled mapping ever delivers.
6. Replay: lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative.
