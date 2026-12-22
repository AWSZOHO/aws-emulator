Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sqs.sqs-esm-empty-item-identifier-in-a-partial-batch-response-fails-the-whole-batch-into-the-dead-letter-queue
Issue-Key: lambda__sqs.sqs-esm-empty-item-identifier-in-a-partial-batch-response-fails-the-whole-batch-into-the-dead-letter-queue|_collect#22|AssertionError|assert time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 8d7c19d79747f7a8673131ab108f37a02984d986

# lambda__sqs: a message a handler names in a ReportBatchItemFailures partial batch response is never released back to the SQS queue, so it is never redriven to the dead-letter queue

> _Note: this issue was identified against the code base at commit `8d7c19d79747f7a8673131ab108f37a02984d986`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
One net-new root cause, surfaced by a behavioral check the suite lists under `### lambda__sqs`. The suite did not mark it ALREADY FILED or OWNED, so it carries no replay key today.

Cause 1 of 1: with an SQS event source mapping configured for `ReportBatchItemFailures`, the message the function names in `batchItemFailures` is not returned to the source queue, so the queue's `RedrivePolicy` never redrives it and the dead-letter queue stays empty.

AWS: `CreateEventSourceMapping` models `FunctionResponseTypes: FunctionResponseTypeList` (length 0..1, enum value `ReportBatchItemFailures`) alongside `EventSourceArn`, `BatchSize` (range 1..10000) and `FunctionName`; http `POST /2015-03-31/event-source-mappings`, code 202 (Smithy: com-amazonaws-lambda-awsgirapiservice.json). With that response type enabled, Lambda reads the handler's returned `batchItemFailures` list: every record whose `messageId` is NOT named is DELETED from the queue, and every record that IS named is left on the queue so its visibility timeout lapses and it is received again. The source queue's `RedrivePolicy` (`deadLetterTargetArn`, `maxReceiveCount`) then applies on that next receive: once the receive count passes `maxReceiveCount` the message is moved to the dead-letter target. The redriven copy keeps its body and its `MessageAttributes` verbatim and carries the system attribute `DeadLetterQueueSourceArn` naming the queue it was sent to. An `itemIdentifier` that is empty or that names no message in the batch makes the whole response malformed, and Lambda then fails the ENTIRE batch, so every message in it is redriven the same way. (AWS docs: *Reporting batch item failures* / *Amazon SQS dead-letter queues*.)

Emulator: the check creates two source queues, each with `VisibilityTimeout=15` and `RedrivePolicy={deadLetterTargetArn: <its own DLQ>, maxReceiveCount: "1"}`, sends a `reject-...` and an `accept-...` message to each, and attaches an ESM per queue with `BatchSize=10, FunctionResponseTypes=["ReportBatchItemFailures"]`. The python3.12 handler returns `{"batchItemFailures": [{"itemIdentifier": ""}]}` for the batch from the "malformed" queue and a well-formed list naming the `reject-` message's `messageId` for the batch from the "wellformed" queue. The well-formed queue's named failure never arrives at its dead-letter queue: the check polls the DLQ to its budget and reports `AssertionError: dead-letter queue held [], still missing ['reject-wellformed-<token>']` (check_lambda__sqs_sqs_esm_empty_item_identifier_in_a_partial_batch_response_fails_the_whole_batch_into_the_dead_letter_queue.py, `_collect`, called from `run` line 253). The DLQ is empty — not holding the wrong message, not holding a copy missing its attributes. There is no refusal to quote on this path: `CreateQueue`, `SendMessageBatch` and `CreateEventSourceMapping` all succeeded, so the divergence is a missing EFFECT, not a wrong status, error code or message. Hypothesis: the ESM poller either deletes the whole batch regardless of the reported failures, or releases the named failure without incrementing the message's receive count, so the queue's `RedrivePolicy` is never triggered.

The requirement is NOT any particular queue name, message id, body token or tracer value — those are per-run values. It is that (a) a named `itemIdentifier` leaves its message on the source queue and the unnamed records are deleted, (b) the source queue's `RedrivePolicy` moves that message to `deadLetterTargetArn` once `maxReceiveCount` is passed, (c) the redriven copy preserves the body and `MessageAttributes` and reports `DeadLetterQueueSourceArn` = the source queue's ARN, and (d) an empty or unmatched `itemIdentifier` fails the whole batch so every message in it is redriven the same way.

Why: a client relying on AWS's behavior loses poison-message isolation entirely. `ReportBatchItemFailures` exists so a handler can succeed on most of a batch and have only the bad records retried and eventually dead-lettered; here the reported failure is neither retried nor dead-lettered, so it is silently dropped. DLQ-depth alarms never fire, operational runbooks that drain a DLQ have nothing to drain, and `StartMessageMoveTask`-style replay flows have no source — a real poison-message regression is indistinguishable from correct operation.

Fix: the Lambda SQS event-source-mapping poller — specifically the component that applies the function's `ReportBatchItemFailures` response to the polled batch (delete the unnamed records, release the named ones, and treat an empty or unmatched `itemIdentifier` as a whole-batch failure) — together with the SQS queue state that counts receives and applies `RedrivePolicy` to move a message to its dead-letter target, stamping `DeadLetterQueueSourceArn` on the moved copy. Distinct from, and not covered by, open issues 20261110T232651Z-lambda-sqs-2-net-new-causes-asynchronous-invocations.md and 20261210T203131Z-lambda-sqs-an-sqs-event-source-mapping-with--r2.md, neither of which the suite binds to this check.

Traces: lambda__sqs.sqs-esm-empty-item-identifier-in-a-partial-batch-response-fails-the-whole-batch-into-the-dead-letter-queue.

## Evidence
Expected (AWS): after the ESM delivers the two-message batch from the "wellformed" queue and the handler returns `{"batchItemFailures": [{"itemIdentifier": "<messageId of the reject- message>"}]}`, the `accept-` message is deleted and the `reject-` message is left on the queue; with `maxReceiveCount=1` it is redriven to the dead-letter queue, where a receive yields exactly one message whose `Body` is the `reject-...` body, whose `MessageAttributes.tracer` is `{"StringValue": "r-<token>", "DataType": "String"}` and whose `Attributes.DeadLetterQueueSourceArn` is the source queue's ARN. The "malformed" twin, whose handler returns `{"batchItemFailures": [{"itemIdentifier": ""}]}`, redrives BOTH of its messages the same way.

Actual (emulator): the dead-letter queue of the well-formed source never receives anything within the check's polling budget:

  AssertionError: dead-letter queue held [], still missing ['reject-wellformed-2defef6779f9']

raised at line 143 in `_collect`, called from line 253 in `run`. No status code, error code or message is returned on this path — `CreateQueue` (with the `RedrivePolicy`/`VisibilityTimeout` attributes), `SendMessageBatch` and `CreateEventSourceMapping` (`FunctionResponseTypes=["ReportBatchItemFailures"]`) all succeeded, so the divergence is the absent redrive, not a refusal.

Fixed vs variable: the FIXED requirement is that the named failure be redriven to `deadLetterTargetArn` once `maxReceiveCount` is passed, carrying its body and `MessageAttributes` unchanged and `DeadLetterQueueSourceArn` = the source queue ARN, and that an empty `itemIdentifier` redrive the whole batch. The queue names, message bodies (`reject-wellformed-<token>`), tracer values (`r-<token>`) and message ids in any single run are per-run values that merely fill that template.

## What was found, and what is now pinned
Every leg of the requirement above HOLDS against this code base, and the effect the report calls
absent is present. Driven over the exact wiring this check uses — a dead-letter queue, a source
queue carrying `VisibilityTimeout` and a `RedrivePolicy` whose `maxReceiveCount` is the string
`"1"` and whose `deadLetterTargetArn` names that queue, two messages each carrying a `tracer`
message attribute, an execution role written through IAM's own `CreateRole`/`PutRolePolicy`
granting nothing beyond `sqs:ReceiveMessage`/`sqs:DeleteMessage`/`sqs:GetQueueAttributes` on the
source plus the log writes, a `python3.12` handler whose report form is read off the record's own
`eventSourceARN`, and a mapping with `BatchSize` 10 and
`FunctionResponseTypes: [ReportBatchItemFailures]`:

* the message the report NAMES is left on the source queue and the one it leaves out is deleted;
* the source queue's own `RedrivePolicy` then moves the named message to its `deadLetterTargetArn`
  once the one delivery it allows is spent;
* the moved copy carries its `Body` and its `tracer` entry with the `DataType` it was sent under,
  and reports `DeadLetterQueueSourceArn` = the source queue's ARN;
* a report whose only `itemIdentifier` is EMPTY, and one naming an identifier no message of the
  batch carries, each leave the WHOLE batch behind, so both of that queue's messages are moved the
  same way.

That is now pinned by
`services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/sqs_partial_batch_report_dead_letters_what_it_left.rs`,
a table over the FORM of the report (named, empty, unmatched) beside the sibling suites over the
other halves of the same rule (`tests/all/sqs_event_source_partial_batch_redrive.rs` for how many
deliveries a named message gets before the move, and
`tests/all/event_source_mapping_batch_item_failures.rs` for the report reading itself).

The same chain was also driven over the recorded shape on the ASSEMBLED emulator
(`aws_emulator_router::build_router`, every service on one engine): two source queues with
`VisibilityTimeout` 15 and their own dead-letter queues, one `python3.12` function of `Timeout` 5
reading its malformed-source queue name out of its environment, both mappings on that one function,
and the messages sent BEFORE the mappings were made. The well-formed source's named failure reaches
its dead-letter queue carrying its tracer and naming its source, and the malformed twin moves both
of its messages — the whole chain settling 18.4 s after the first call, of which 15.0 s is the
source queue's own `VisibilityTimeout` lapsing and about 3 s the mapping's modelled `Creating` ->
`Enabled` window; the emulator's own work over the whole path is under a second.

## What this does NOT change: the recorded check still reaches no verdict
The replayed check still answers `AssertionError: dead-letter queue held [], still missing
['reject-wellformed-<token>']`, and no behavioural divergence was found behind it. The two spans the
check waits out before its dead-letter poll can even start are the ones the model ENUMERATES and a
client polls — `CreateFunction`'s `Pending` -> `Active` and `CreateEventSourceMapping`'s `Creating`
-> `Enabled` — and a wait loop of the harness's granularity turns each of them into a round of its
own; the lapse the poll then waits out is the source queue's own `VisibilityTimeout`, which is AWS's
span and not this emulator's to shorten. Answering a terminal `State` from either create, or handing
a message back before the timeout its queue states, would buy the verdict by making the emulator
less faithful, and is deliberately not done — the same finding, and the same decision, as
`20261207T065303Z-lambda-sqs-an-enabled-sqs-event-source-mapping--r2.md` reached from the same
measurements on the neighbouring check.

## Steps to Reproduce
Replay the behavioral suite and re-run exactly the check id in trace_ids: lambda__sqs.sqs-esm-empty-item-identifier-in-a-partial-batch-response-fails-the-whole-batch-into-the-dead-letter-queue.

Manually:
1. Create two dead-letter queues, then two source queues each with `Attributes={"VisibilityTimeout": "15", "RedrivePolicy": json.dumps({"deadLetterTargetArn": <its DLQ arn>, "maxReceiveCount": "1"})}` — call them `<base>-malformed` and `<base>-wellformed`.
2. Create an execution role trusting lambda.amazonaws.com and granting `sqs:ReceiveMessage`, `sqs:DeleteMessage`, `sqs:GetQueueAttributes` on both source queues plus the basic log permissions.
3. Create a python3.12 function (Timeout 5, env `MALFORMED_SOURCE=<base>-malformed`) whose handler returns `{"batchItemFailures": [{"itemIdentifier": ""}]}` when any record's `eventSourceARN` ends with `:<base>-malformed`, and otherwise `{"batchItemFailures": [{"itemIdentifier": r["messageId"]} for r in event["Records"] if r["body"].startswith("reject-")]}`. Wait for `State=Active`.
4. `send_message_batch` two messages to each source queue: one body `reject-<label>-<token>` with `MessageAttributes.tracer = r-<token>`, one body `accept-<label>-<token>` with `tracer = a-<token>`.
5. `create_event_source_mapping(FunctionName=..., EventSourceArn=<source queue arn>, BatchSize=10, FunctionResponseTypes=["ReportBatchItemFailures"])` for each source queue.
6. Poll `<base>-wellformed-dlq` with `receive_message(MessageAttributeNames=['All'], AttributeNames=['All'])`. AWS delivers exactly the `reject-wellformed-<token>` message with its `tracer` attribute intact and `DeadLetterQueueSourceArn` naming `<base>-wellformed`; the emulator leaves the queue empty.
7. Poll `<base>-malformed-dlq` the same way and expect BOTH of its messages, each with its own tracer and `DeadLetterQueueSourceArn`.
