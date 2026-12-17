Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sqs__stepfunctions.sdk-delete-message-batch-task-fails-only-the-stale-handle-entry-and-deletes-its-sibling
Issue-Key: sqs__stepfunctions.sdk-delete-message-batch-task-fails-only-the-stale-handle-entry-and-deletes-its-sibling|run#41|AssertionError|assert time.monotonic() >= window_end, (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions com.amazonaws.sqs#AmazonSQS
Issue-Commit: 51816ea51eb2129848ca81335493d1be042a636a

# sqs__stepfunctions: the express aws-sdk:sqs:deleteMessageBatch scenario still consumes its whole budget before the visibility read-back, so the deleted message's visibility window is never observed

> _Note: this issue was identified against the code base at commit `51816ea51eb2129848ca81335493d1be042a636a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteMessageBatch

## Description
Cause 1 of 1: the deleteMessageBatch leg of this scenario still exhausts the check's time budget before the post-delete visibility read-back can run to the end of the dropped message's own visibility timeout. The resolved issue 20261216T231223Z-sqs-stepfunctions-the-express-aws-sdk-sqs-deletemessagebatch.md describes exactly this symptom and is marked fixed, yet the check reproduces it unchanged — the fix did not land for this replay key.
AWS: a DeleteMessageBatch submitted through an aws-sdk:sqs:deleteMessageBatch Task returns Successful for the live receipt handle and Failed for the stale one, and the deleted message then stays absent for at least its full VisibilityTimeout (20 s in this scenario) while the message the batch never named becomes receivable again when ITS visibility lapses. recorded behavior only — the batch result shape is modelled (Successful/Failed with Code, Message, SenderFault), the timing is from the recording.
Emulator: the batch result itself is correct — Successful == ['live'], Failed == [{'Id': 'stale', 'Code': 'ReceiptHandleIsInvalid', 'Message': 'The input receipt handle is invalid.', 'SenderFault': True}] all match — but by the time the batch has been run through the state machine the run has so little budget left that the read-back loop's deadline falls BEFORE the end of the dropped message's visibility window, so the scenario can never show that the deleted message stays gone. The receive loop therefore stops early and the assertion that the window was fully observed fails.
Why: the delete-then-confirm half of the contract is unverifiable against this emulator, and the slowness that eats the budget is itself visible to clients: a workflow that deletes a batch and then polls spends its wall clock on the emulator's own latency rather than on the queue.
Fix: the express-execution / aws-sdk:sqs integration dispatch path's latency (the time the state machine takes to run one deleteMessageBatch Task), so the scenario's remaining budget still covers a 20 s visibility window; the SQS visibility bookkeeping itself is not implicated by this run.
Traces: sqs__stepfunctions.sdk-delete-message-batch-task-fails-only-the-stale-handle-entry-and-deletes-its-sibling.

## Evidence
All batch-result assertions passed: Successful entries == ['live']; Failed == [{'Id': 'stale', 'Code': 'ReceiptHandleIsInvalid', 'Message': 'The input receipt handle is invalid.', 'SenderFault': True}]. The kept message did return. The failure is the next assertion — "the read-back ended before the deleted message's visibility timeout lapsed" — i.e. the receive loop hit its own deadline (bounded by the run's remaining budget) while the dropped message's 20 s visibility window was still open, so `drop_body not in seen` was never checked over the full window.

## Steps to Reproduce
1. Create an SQS queue and an EXPRESS state machine with a Task whose Resource is arn:aws:states:::aws-sdk:sqs:deleteMessageBatch.
2. Send two messages and receive both with VisibilityTimeout 20, keeping their receipt handles.
3. StartExecution with entries [{Id: 'live', ReceiptHandle: <handle of the first>}, {Id: 'stale', ReceiptHandle: 'not-a-handle-this-queue-issued'}] and read the task result — it matches AWS.
4. Immediately poll ReceiveMessage until the untouched message returns AND the deleted message's 20 s visibility window has fully elapsed: the elapsed wall clock spent reaching step 3 leaves less than that window, so the loop cannot run to the end of it.
