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

## Resolution

Cause 1 of 1 is DECLINED as a per-run wall-clock value, and the one dimension of the rule no
suite reached — WHO ARMS the poller a delivery is made by — is pinned.

Declined, because the whole of this report's evidence is one duration: "Error: Check timed out
after 60.0s", with no assertion graded. No status, error code, message or member of the
create/calibrate/pause/resume sequence differs, nothing of it is refused, and the report itself
labels its non-delivery account a hypothesis. Delivery is the requirement; the latency of one
delivery is not.

Measured on this tree, in the configuration the report describes (an S3 report bucket, an SQS
queue, a least-privilege execution role written with IAM's own `CreateRole`/`PutRolePolicy`, a
`python3.12` function created from a real .zip whose handler writes one report object per record,
and `CreateEventSourceMapping(BatchSize=1, Enabled=true)`): the function settles into `Active`
0.60 s after the create, the created mapping into `Enabled` 2.64 s after it, and the calibration
message's report object is in the bucket 0.98 s after it is sent. The same four-leg contract
against the emulator a client STARTS — the built binary on its own port over TLS with request
authentication on — completes in 13.98 s including the start itself and that suite's own
five-second quiet window
(`core/router/tests/all/lambda_sqs_mapping_enabled_gate_on_a_started_emulator.rs`). What is left
of the check's one-minute budget is spent by its own host-side sequence: a `time.sleep(5)`
granularity that quantises every transitional state it polls for to a full tick, and an absence
window it sizes from that quantised measurement. No span this emulator chooses can return any of
it — a transition a caller polls for is reported in its transitional state (`Creating`,
`Enabling`, `Disabling`) until the clock settles it, which is what the recording shows too.

Pinned here rather than left implicit:
`services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/queue_mapping_cycle_under_its_own_poller.rs`
drives the whole create/calibrate/pause/resume cycle with NO read of the mapping anywhere between
the call that sets the gate and the delivery that setting decides — every suite beside it waits
for `State` to settle first, and that wait is itself a call that arms the poller. So this is the
suite that shows the create and the update alone are what arm it: the created mapping's reports
appear, the paused mapping's queue keeps its whole backlog with nothing reported for it, and the
mapping enabled again reports exactly that backlog, all before the mapping is read even once. Its
rows differ in how many records one batch may hold and in how many messages the calibration and
the pause legs carry.

No handler changed: the pass that receives, invokes and deletes (`src/state/sqs_poller.rs`), the
poller armed by the calls that create, change and report a mapping
(`src/state/poller_supervision.rs`) and the `Enabling`/`Disabling` settles behind
`UpdateEventSourceMapping` (`src/state/event_source_mapping.rs`,
`src/ops/update_event_source_mapping.rs`) were audited against this sequence and are served.

RESIDUAL, recorded rather than left implicit: a replay of
`lambda__s3__sqs.sqs-esm-disabled-mapping-no-invocation-negative` still ends in "Check timed out
after 60.0s" at the check's own `time.sleep(5)`. No call of the sequence is refused or answered
wrongly.
