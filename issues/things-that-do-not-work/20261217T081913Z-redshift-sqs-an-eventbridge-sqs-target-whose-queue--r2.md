Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive
Issue-Key: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive|run#17|AssertionError|assert error_code == "NO_PERMISSIONS", (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.sqs#AmazonSQS
Issue-Commit: e4204ea6513f71c3a1bbf8a8a834f9575c2aa497

# redshift__sqs: an EventBridge SQS target whose queue carries no resource policy is dead-lettered with ERROR_CODE=NO_RESOURCE instead of NO_PERMISSIONS

> _Note: this issue was identified against the code base at commit `e4204ea6513f71c3a1bbf8a8a834f9575c2aa497`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause, grounded in one failing check the suite lists under `redshift__sqs`.

Cause 1 of 1: when an EventBridge rule target is an SQS queue that EXISTS but whose resource policy grants events.amazonaws.com nothing, the dead letter EventBridge writes to that target's DeadLetterConfig queue is classified as a missing-resource failure instead of a permission failure. Failing check: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive.

AWS: EventBridge assumes no role for an SQS target — the send is authorized solely by the destination queue's resource policy — and when a delivery finally fails it writes the event to the target's dead-letter queue stamped with message attributes describing why. Smithy (eventbridge): `Target$DeadLetterConfig` -> `DeadLetterConfig` ("Configuration details of the Amazon SQS queue for EventBridge to use as a dead-letter queue (DLQ)", doc points at eb-rule-event-delivery.html#eb-rule-dlq) and `DeadLetterConfig$Arn` ("The ARN of the SQS queue specified as the target for the dead-letter queue."); `Target$RetryPolicy` -> `RetryPolicy$MaximumRetryAttempts` @range min 0 max 185 and `RetryPolicy$MaximumEventAgeInSeconds` @range min 60 max 86400, so MaximumRetryAttempts=0 means the first refusal is terminal. The dead-letter message attributes themselves are NOT modelled — recorded behavior only. The recording requires, for a target queue that exists and authorizes the service nothing: ERROR_CODE = the fixed token `NO_PERMISSIONS` (the permission class; `NO_RESOURCE` is the class AWS uses for a target that does not exist), RULE_ARN and TARGET_ARN = the failing delivery's rule and target ARNs taken from state (per-run values, not part of the requirement), and the body = the undelivered event envelope. The check proves the queue existed and was addressed correctly throughout: after SetQueueAttributes grants that rule's ARN `sqs:SendMessage` on the same queue, an identical event IS delivered to it.

Emulator: the dead letter does arrive on the DLQ with the right envelope and the right RULE_ARN (both earlier assertions passed), but its ERROR_CODE attribute reads `NO_RESOURCE` instead of `NO_PERMISSIONS`, i.e. the emulator attributes the refusal to the not-found class (SQS QueueDoesNotExist / `AWS.SimpleQueueService.NonExistentQueue`) rather than to the unauthorized-send class.

Why: ERROR_CODE is the only field that tells an operator, an alarm or an automated redrive tool why a delivery failed. A client that branches on `NO_PERMISSIONS` — the signal meaning "add the queue policy for events.amazonaws.com" — never fires, and one that branches on `NO_RESOURCE` is sent to recreate a queue that exists and is named correctly. Triage of the single commonest EventBridge->SQS misconfiguration takes the wrong branch.

Related but NOT covering this check: open issue `20261204T231231Z-elbv2-events-sqs-the-dead-letter-for-an.md` reports the same classification for a CloudTrail-sourced event under a different service heading, and it records a CONFLICT a fixer must resolve first — open issues `20261127T024328Z-events-an-sqs-target-whose-queue-policy-does.md` and `20261115T165311Z-events-the-eventbridge-sqs-target-dead-letter-error.md` assert the OPPOSITE pair (NO_RESOURCE with the NonExistentQueue sentence) for other checks of the same misconfiguration. Neither of those carries this check's replay key, so this divergence is open and reported here; do not flip the classifier globally without reconciling all four.

Fix: EventBridge's rule-target delivery failure path — the component that classifies a failed send and fills the dead-letter ERROR_CODE/ERROR_MESSAGE attributes, together with the SQS SendMessage authorization refusal it records. The DLQ transport, the envelope, RULE_ARN and the post-grant delivery are already right.

Traces: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive (assertion at check line 61).

## Evidence
Failing check redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive, line 61:
  assert error_code == "NO_PERMISSIONS", (
      f"expected ERROR_CODE=NO_PERMISSIONS (missing SQS resource policy), got {error_code!r}")
  AssertionError: expected ERROR_CODE=NO_PERMISSIONS (missing SQS resource policy), got 'NO_RESOURCE'

Expected dead-letter message attributes for a rule target queue that exists and whose policy grants events.amazonaws.com nothing:
  ERROR_CODE = 'NO_PERMISSIONS'   (fixed token)
  RULE_ARN   = the failing rule's ARN from state (per-run value)
  TARGET_ARN = the unpermitted target queue's ARN from state (per-run value)
  Body       = the undelivered event, detail carrying the publisher's token
Actual:
  ERROR_CODE = 'NO_RESOURCE'
  RULE_ARN   = correct (assertion at line 57 passed)
  Body       = correct (detail.token assertion passed)

The queue is not missing and is addressed correctly: the earlier legs passed and the check's repair leg (SetQueueAttributes granting the rule sqs:SendMessage, then re-publishing the same event) is what distinguishes "refused for want of a policy" from "queue absent".

Smithy (eventbridge) DeadLetterConfig$Arn: "The ARN of the SQS queue specified as the target for the dead-letter queue." RetryPolicy$MaximumRetryAttempts @range 0..185, RetryPolicy$MaximumEventAgeInSeconds @range 60..86400. Dead-letter message attributes are unmodelled — recorded behavior only.

## Steps to Reproduce
1. CreateQueue twice: `dlq` and `target`. Leave `target` with NO resource policy at all.
2. PutRule on the default bus, State=ENABLED, EventPattern {"source": ["sim2real.dlqtest"], "detail-type": ["DLQ Capture Test"]}.
3. SetQueueAttributes on `dlq` only, with a Policy allowing Principal {"Service": "events.amazonaws.com"} Action sqs:SendMessage on the DLQ ARN, Condition ArnEquals aws:SourceArn = the rule's ARN.
4. PutTargets on the rule with {Id: "1", Arn: <target queue arn>, DeadLetterConfig: {Arn: <dlq arn>}, RetryPolicy: {MaximumRetryAttempts: 0, MaximumEventAgeInSeconds: 60}}.
5. PutEvents one entry: Source "sim2real.dlqtest", DetailType "DLQ Capture Test", Detail {"token": <unique token>}.
6. ReceiveMessage the DLQ with MessageAttributeNames=["All"].
   Expected: the event arrives with ERROR_CODE='NO_PERMISSIONS' and RULE_ARN naming the rule.
   Emulator: the event arrives with the right body and RULE_ARN, but ERROR_CODE='NO_RESOURCE'.
7. Confirm the policy-less target received nothing; then SetQueueAttributes granting that same rule sqs:SendMessage on `target` and PutEvents an identical event — it is now delivered to `target`, proving the queue existed and was correctly addressed when the dead letter was stamped NO_RESOURCE.
