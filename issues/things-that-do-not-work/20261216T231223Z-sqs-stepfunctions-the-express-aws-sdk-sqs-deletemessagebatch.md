Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sqs__stepfunctions.sdk-delete-message-batch-task-fails-only-the-stale-handle-entry-and-deletes-its-sibling
Issue-Key: sqs__stepfunctions.sdk-delete-message-batch-task-fails-only-the-stale-handle-entry-and-deletes-its-sibling|run#41|AssertionError|assert time.monotonic() >= window_end, (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.sfn#AWSStepFunctions com.amazonaws.sqs#AmazonSQS
Issue-Commit: 0b1db9f8c813fdc640df1b5ff5e67334931229cd

# sqs__stepfunctions: the express aws-sdk:sqs:deleteMessageBatch scenario consumes its whole budget before the visibility read-back, so the batch's delete/visibility outcome is never graded

> _Note: this issue was identified against the code base at commit `0b1db9f8c813fdc640df1b5ff5e67334931229cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSyncExecution

## Description
Cause 1 of 1: the Step Functions EXPRESS SDK-integration scenario over SQS DeleteMessageBatch spends so much of the check's budget in its setup and execution phases that the final read-back window cannot run, so the property under test — the deleted message never returns while the untouched one does once its visibility timeout lapses — is never graded.

AWS: recorded behavior only for timing; the graded behaviour is that one synchronous execution of a Task with Resource arn:aws:states:::aws-sdk:sqs:deleteMessageBatch over one live receipt handle and one bogus handle ends SUCCEEDED, with output.Successful == [the live entry] and output.Failed == [{Id: 'stale', Code: 'ReceiptHandleIsInvalid', Message: 'The input receipt handle is invalid.', SenderFault: true}] (the fixed text is AWS's wording for that entry failure; Id comes from the request). After it, reading the queue past the deleted message's VisibilityTimeout must return only the untouched message. On AWS the preceding phases — create_state_machine (retried while the new role propagates), the warm-up stale-only execution, and receiving the two sent messages — settle in seconds, leaving the check its full read-back window.

Emulator: the run reaches the read-back with less than the needed window left and the check's own guard fires: 'AssertionError: the read-back ended before the deleted message's visibility timeout lapsed'. The read-back loop is sized from the budget the check has left (it is shortened to its 20 s floor once under ~110 s remain), so the loop ended before the 20 s VisibilityTimeout of the deleted message plus its margin had elapsed and the 'the deleted message never came back' assertion could not be made. Hypothesis: the earlier phases (the role-propagation retries around CreateStateMachine, the repeated StartSyncExecution warm-up attempts, and/or the loop that must receive both sent messages) each take tens of seconds here instead of returning promptly, exhausting the budget.

Why: a client that drives SQS through a Step Functions EXPRESS SDK integration cannot rely on the call completing in a comparable time to AWS: a workflow whose steps AWS answers in seconds instead burns the caller's whole timeout, and any downstream step that depends on a visibility timeout elapsing within the same execution window never gets there.

Fix: the Step Functions EXPRESS execution path (CreateStateMachine role usability, StartSyncExecution turnaround for an aws-sdk:sqs integration) and the SQS receive path that must return both sent messages on the first long poll, so the scenario reaches its read-back with its budget intact. No open issue covers this check.

Traces: sqs__stepfunctions.sdk-delete-message-batch-task-fails-only-the-stale-handle-entry-and-deletes-its-sibling.

## Evidence
Expected: after the batch execution the check reads the queue until the untouched message returns AND the deleted message's 20 s visibility timeout (plus a 5 s margin) has lapsed, then asserts that the deleted message never reappeared.

Actual (replay report, verdict mismatch):
File "check_sqs__stepfunctions_sdk_delete_message_batch_task_fails_only_the_stale_handle_entry_and_deletes_its_sibling.py", line 185, in run
    assert time.monotonic() >= window_end, (
AssertionError: the read-back ended before the deleted message's visibility timeout lapsed

The read-back loop's deadline is derived from the budget still left when it starts; it had been cut to its 20 s floor, which is shorter than the 25 s window the deleted message's VisibilityTimeout requires, so the earlier phases had already consumed the budget.

## Steps to Reproduce
1. Create an SQS queue and an IAM role trusted by states.amazonaws.com with sqs:DeleteMessage on that queue.
2. Create an EXPRESS state machine with one Task state, Resource arn:aws:states:::aws-sdk:sqs:deleteMessageBatch, Parameters {"QueueUrl.$": "$.queue", "Entries.$": "$.entries"}.
3. StartSyncExecution once with a single bogus receipt-handle entry as a warm-up and confirm it ends SUCCEEDED.
4. SendMessage twice, then ReceiveMessage (MaxNumberOfMessages 10, WaitTimeSeconds 5, VisibilityTimeout 20) until both messages are in hand.
5. StartSyncExecution with one live handle and one bogus handle; check output.Successful/Failed.
6. Read the queue until the untouched message returns and 25 s have passed since the receive; observe that the budget left allows only a 20 s loop, so the window never completes.
