Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__sqs.sqs-esm-empty-item-identifier-in-a-partial-batch-response-fails-the-whole-batch-into-the-dead-letter-queue
Issue-Key: lambda__sqs.sqs-esm-empty-item-identifier-in-a-partial-batch-response-fails-the-whole-batch-into-the-dead-letter-queue|_collect#22|AssertionError|assert time.monotonic() < deadline, (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# lambda__sqs: an empty itemIdentifier in a partial batch response does not fail the whole batch, so nothing reaches the dead-letter queue

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSourceMapping (SQS partial batch response)

## Description
Cause 1 of 1: a malformed batchItemFailures entry is ignored instead of failing the entire batch.

AWS: recorded behaviour only (ReportBatchItemFailures semantics). When a function returns a batchItemFailures list containing an entry whose itemIdentifier is an empty string, Lambda treats the whole response as invalid and fails the entire batch: every message in it is returned to the queue, its receive count advances, and at maxReceiveCount each message is moved to the source queue's dead-letter queue (where the copy carries DeadLetterQueueSourceArn naming the source queue).

Emulator: the dead-letter queue stayed empty — the check reports `dead-letter queue held [], still missing ['reject-wellformed-<id>']` — so the batch was treated as (partly) successful and the messages were deleted or kept rather than dead-lettered.

Why: a client whose handler emits a malformed partial-batch response silently loses messages that AWS would have redriven, and the dead-letter queue — its only safety net for poison batches — never receives them.

Fix: the Lambda event source mapping's partial-batch-response handling for SQS — validate every itemIdentifier and, on an invalid entry, fail the whole batch so each message's receive count advances toward the redrive policy.

Traces: lambda__sqs.sqs-esm-empty-item-identifier-in-a-partial-batch-response-fails-the-whole-batch-into-the-dead-letter-queue.

## Evidence
Expected: every message of the batch on the dead-letter queue after maxReceiveCount, the copy carrying DeadLetterQueueSourceArn of the source queue.
Actual: AssertionError: dead-letter queue held [], still missing ['reject-wellformed-ee49ff5a0d4b'].

## Steps to Reproduce
1. Create a source queue with a redrive policy to a DLQ and an event source mapping with FunctionResponseTypes=['ReportBatchItemFailures'].
2. Have the function return {'batchItemFailures': [{'itemIdentifier': ''}]} for the batch.
3. Poll the DLQ after maxReceiveCount receives: it stays empty.
