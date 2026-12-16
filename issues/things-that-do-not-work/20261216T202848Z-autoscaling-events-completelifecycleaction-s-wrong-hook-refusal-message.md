Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__events.launch-action-token-completed-under-the-terminating-hook-rejected autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint
Issue-Key: autoscaling__events.launch-action-token-completed-under-the-terminating-hook-rejected|run#31|AssertionError|assert refused == ("ValidationError", f"No Lifecycle Action found with token {token} for hook {terminate_hook}"), (
Issue-Key: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint|_until#27|AssertionError|raise AssertionError(f"never saw {what}")
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# autoscaling__events: CompleteLifecycleAction's wrong-hook refusal message omits the hook clause, and instance-refresh checkpoint events are never published (2 causes)

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteLifecycleAction

## Description
Cause 1 of 2: completing a launch hook's lifecycle-action token under a different (terminating) hook is refused with the wrong message.
AWS: recorded behavior only (the message is not in the Smithy model; the error code is ValidationError, HTTP 400). AWS answers ValidationError with the fixed text 'No Lifecycle Action found with token ' + the LifecycleActionToken from the request + ' for hook ' + the LifecycleHookName from the request — i.e. the refusal names BOTH the token and the hook it was presented against.
Emulator: answers ValidationError 'No active Lifecycle Action found with token <token>' — different fixed text ('No active Lifecycle Action found with token' vs 'No Lifecycle Action found with token') and the whole ' for hook <hook>' clause is missing.
Why: an operator or automation that reads the refusal cannot tell which hook rejected the token, and matchers on AWS's sentence do not fire.
Failing check: autoscaling__events.launch-action-token-completed-under-the-terminating-hook-rejected

Cause 2 of 2: an instance refresh with checkpoints publishes no 'EC2 Auto Scaling Instance Refresh Checkpoint Reached' event.
AWS: recorded behavior only. After the first replacement completes, Auto Scaling emits the checkpoint-reached event for the checkpoint percentage just crossed to the default bus (and skips the lower checkpoint already passed), so a rule on that detail-type receives it.
Emulator: the rule's queue never receives any checkpoint event for the whole 900 s budget — 'never saw a checkpoint event'.
Why: a refresh pipeline that waits on the checkpoint event to run its validation step between batches never proceeds.
Failing check: autoscaling__events.refresh-checkpoint-event-after-one-replacement-skips-the-lower-checkpoint

Fix: cause 1 in the CompleteLifecycleAction handler's not-found refusal (message template); cause 2 in the instance-refresh state machine's EventBridge publisher (checkpoint-reached emission).

Traces: the two failing checks named above.

## Evidence
Cause 1 — Expected: ('ValidationError', 'No Lifecycle Action found with token <token> for hook <terminate-hook>'). Actual: ('ValidationError', 'No active Lifecycle Action found with token 00000002-0000-4000-8000-000000000002').
Cause 2 — Expected: a checkpoint-reached event on the default bus after the first replacement. Actual: AssertionError: never saw a checkpoint event (queue empty for the full budget).

## Steps to Reproduce
Cause 1: create an ASG with both an EC2_INSTANCE_LAUNCHING and an EC2_INSTANCE_TERMINATING hook; take the launch hook's LifecycleActionToken and call CompleteLifecycleAction naming the TERMINATING hook — compare the ValidationError message with AWS's.
Cause 2: start an instance refresh with CheckpointPercentages and CheckpointDelay on an ASG, put a rule for the Auto Scaling checkpoint detail-type targeting an SQS queue, let one replacement finish and read the queue.
