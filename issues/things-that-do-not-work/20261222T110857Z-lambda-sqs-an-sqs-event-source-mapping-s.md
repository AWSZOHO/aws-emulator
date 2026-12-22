Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sqs.sqs-esm-empty-item-identifier-in-a-partial-batch-response-fails-the-whole-batch-into-the-dead-letter-queue
Issue-Key: lambda__sqs.sqs-esm-empty-item-identifier-in-a-partial-batch-response-fails-the-whole-batch-into-the-dead-letter-queue|_collect#22|AssertionError|assert time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: c99a7fac7ae9a29a13a8120f2abae230d2707e05

# lambda__sqs: an SQS event-source mapping's ReportBatchItemFailures response never returns the named record, so nothing is redriven to the dead-letter queue

> _Note: this issue was identified against the code base at commit `c99a7fac7ae9a29a13a8120f2abae230d2707e05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping

## Description
One net-new root cause of service `lambda__sqs`, grounded in one failing behavioral check.

Cause 1 of 1: an SQS event-source mapping created with FunctionResponseTypes=['ReportBatchItemFailures'] does not act on the handler's partial-batch response — the record the handler names in batchItemFailures is never returned to the source queue, so its receive count never reaches the queue's maxReceiveCount and it is never redriven to the dead-letter queue. Failing check: lambda__sqs.sqs-esm-empty-item-identifier-in-a-partial-batch-response-fails-the-whole-batch-into-the-dead-letter-queue.

AWS: Smithy (lambda) `FunctionResponseType` has the single value `ReportBatchItemFailures`, accepted on CreateEventSourceMapping/UpdateEventSourceMapping; the semantics themselves are documented prose (services-sqs-errorhandling.html) and recorded behavior. For a batch of two messages where the handler returns {"batchItemFailures": [{"itemIdentifier": "<messageId of the reject- message>"}]}, Lambda DELETES the record not named and makes the named record visible again. With the source queue's RedrivePolicy maxReceiveCount=1 and VisibilityTimeout=15, that one redelivery dead-letters it: the dead-letter queue receives exactly the named body, with its original MessageAttributes intact and the Attribute `DeadLetterQueueSourceArn` naming the source queue, and the source queue drains to empty. (The check's companion leg additionally requires that an itemIdentifier of "" is an INVALID partial-batch response, failing the WHOLE batch, so both messages of that batch dead-letter; it was never reached.)

Emulator: the well-formed twin's dead-letter queue stays empty for the whole collection window — `dead-letter queue held [], still missing ['reject-wellformed-<token>']` — so the named failure was neither returned to its source queue nor dead-lettered. Nothing is refused: CreateEventSourceMapping, the function and the SendMessageBatch all answer 200.

Why: partial-batch reporting is the documented way to avoid reprocessing a whole batch for one bad record. A consumer that marks one record failed sees it silently disappear instead of being retried and finally dead-lettered, so a poison message is lost rather than quarantined and the dead-letter queue — the operator's only record of it — stays empty.

Fix: the SQS event-source-mapping poller's post-invocation bookkeeping in the lambda crate — when FunctionResponseTypes includes ReportBatchItemFailures it must parse the handler's batchItemFailures, delete exactly the un-named records, leave the named ones for redelivery after the visibility timeout, and treat a malformed entry (an empty or unknown itemIdentifier) as a whole-batch failure. Related OPEN issue 20261110T232651Z-lambda-sqs-2-net-new-causes-asynchronous-invocations.md describes the same surface from three other-runtime checks (cause 2 of 2), where the emulator instead dead-lettered the whole batch; it does not carry this check's replay key, and this check pins the opposite outcome (nothing redriven at all) plus the empty-itemIdentifier rule, so it is reported here.

Traces: lambda__sqs.sqs-esm-empty-item-identifier-in-a-partial-batch-response-fails-the-whole-batch-into-the-dead-letter-queue.

## Evidence
Failing check lambda__sqs.sqs-esm-empty-item-identifier-in-a-partial-batch-response-fails-the-whole-batch-into-the-dead-letter-queue ([mismatch]), at the first collection of the well-formed twin's dead-letter queue:

  File "check_lambda__sqs_sqs_esm_empty_item_identifier_in_a_partial_batch_response_fails_the_whole_batch_into_the_dead_letter_queue.py", line 253, in run
    _, well_dlq = _collect(ctx, sqs, queues["wellformed-dlq"][0], {bodies["wellformed"][0]})
  AssertionError: dead-letter queue held [], still missing ['reject-wellformed-<token>']

Setup (all accepted by the emulator): source queues `<base>-wellformed` and `<base>-malformed` with VisibilityTimeout 15 and RedrivePolicy {deadLetterTargetArn: <...-dlq>, maxReceiveCount: "1"}; two messages per source (`reject-<label>-<token>` and `accept-<label>-<token>`, each with a `tracer` String message attribute); one python3.12 function whose handler returns {"batchItemFailures": [{"itemIdentifier": <messageId>}]} for every body starting with `reject-`; one CreateEventSourceMapping per source with BatchSize 10 and FunctionResponseTypes=['ReportBatchItemFailures'].

Expected (well-formed twin): the dead-letter queue receives exactly one message, body `reject-wellformed-<token>`, carrying tracer {"DataType": "String", "StringValue": "r-<token>"} and Attribute DeadLetterQueueSourceArn = the `<base>-wellformed` queue ARN; the source queue drains to empty and the `accept-` body never reaches the dead-letter queue.
Actual: the dead-letter queue held [] for the whole window; the named failure was never redriven. (The bodies, token and queue names shown are this run's values; the requirement is that the record named in batchItemFailures — and only that record — returns to the queue and dead-letters at maxReceiveCount.)

Smithy (lambda): FunctionResponseType enum, single value ReportBatchItemFailures.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateQueue a dead-letter queue, then a source queue with VisibilityTimeout=15 and RedrivePolicy {"deadLetterTargetArn": <dlq arn>, "maxReceiveCount": "1"}.
3. CreateFunction (python3.12) whose handler returns {"batchItemFailures": [{"itemIdentifier": r["messageId"]} for r in event["Records"] if r["body"].startswith("reject-")]}; wait for it to go Active.
4. SendMessageBatch two messages, `reject-<token>` and `accept-<token>`, each with a String message attribute.
5. CreateEventSourceMapping on the source queue with BatchSize=10 and FunctionResponseTypes=['ReportBatchItemFailures'].
6. Poll the dead-letter queue with MessageAttributeNames=['All'].
   Expected: exactly the `reject-` body arrives, attributes intact, Attribute DeadLetterQueueSourceArn naming the source queue, and the source queue drains to empty.
   Observed: the dead-letter queue stays empty.
7. Repeat with a handler returning {"batchItemFailures": [{"itemIdentifier": ""}]} for that source: AWS fails the whole batch, so BOTH bodies dead-letter.
8. Replay the check in trace_ids.
