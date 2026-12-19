Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive
Issue-Key: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive|run#17|AssertionError|assert error_code == "NO_PERMISSIONS", (
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 11fc10700d529053734f0ba1baea878afdc41712

# redshift__sqs: an EventBridge delivery that fails because the target SQS queue has no resource policy is captured on the DLQ with ERROR_CODE 'NO_RESOURCE' instead of 'NO_PERMISSIONS'

> _Note: this issue was identified against the code base at commit `11fc10700d529053734f0ba1baea878afdc41712`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
=== Cause 1 of 1: the DLQ capture of a permission-denied target delivery carries the wrong ERROR_CODE ===
AWS: recorded behavior only (the EventBridge DLQ message attributes are not described by the Smithy model). When a rule target is an SQS queue that has no resource policy granting events.amazonaws.com sqs:SendMessage, EventBridge cannot deliver and writes the event to the target's DeadLetterConfig queue, carrying the message attributes RULE_ARN (the rule's ARN), TARGET_ARN, ERROR_CODE and ERROR_MESSAGE. For an authorization failure against an EXISTING target the ERROR_CODE is the fixed string 'NO_PERMISSIONS'; 'NO_RESOURCE' is the code AWS uses when the target resource itself does not exist. The captured body is the original event, so detail still carries the request's payload.
Emulator: the DLQ does capture the event with the right body and RULE_ARN, but the ERROR_CODE attribute is the fixed string 'NO_RESOURCE' even though the target queue exists and the only defect is its missing resource policy (the check confirms this by granting the policy and re-sending: delivery then succeeds at the target, so the queue was present all along).
Why: a client triages DLQ captures by ERROR_CODE — 'NO_PERMISSIONS' tells it to fix the target's resource policy, 'NO_RESOURCE' tells it the target was deleted and to re-create or re-point the rule. The emulator sends every such capture down the wrong remediation branch, and alarms/metrics keyed on NO_PERMISSIONS never fire.
Fix: the EventBridge target-delivery path that classifies a failed delivery before writing to the DeadLetterConfig queue — an authorization failure on an existing target must be classified NO_PERMISSIONS, with NO_RESOURCE reserved for a target that does not exist.
Traces: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive.

Note on attribution: the suite lists this check under the composite heading '### redshift__sqs' (SERVICES = ['redshift', 'sqs']), so the issue carries that token; the defective component is the EventBridge rule-target delivery/DLQ classification reached from PutEvents.

## Evidence
Behavioral replay (suite simparity-behavioral-aws-v1), service heading '### redshift__sqs'.

[mismatch] redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive
  check_redshift__sqs_sqs_dead_letter_queue_captures_failed_eventbridge_delivery_positive.py, line 61:
  assert error_code == 'NO_PERMISSIONS'
  AssertionError: expected ERROR_CODE=NO_PERMISSIONS (missing SQS resource policy), got 'NO_RESOURCE'

Everything before that assertion passed: the DLQ received the event, body.detail carried the request's token, and the RULE_ARN attribute equalled the rule's ARN. Only the ERROR_CODE string diverges — expected the fixed value 'NO_PERMISSIONS', got the fixed value 'NO_RESOURCE'. The queue ARNs, rule name and tokens in the recording are per-run values and are not part of the requirement.

## Steps to Reproduce
1. CreateQueue a DLQ and CreateQueue a target queue; leave the TARGET queue with no resource policy.
2. PutRule with an event pattern (e.g. source 'sim2real.dlqtest', detail-type 'DLQ Capture Test').
3. SetQueueAttributes on the DLQ only, granting events.amazonaws.com sqs:SendMessage scoped to the rule ARN.
4. PutTargets for that rule with the target queue's ARN, DeadLetterConfig={'Arn': <DLQ ARN>} and RetryPolicy={'MaximumRetryAttempts': 0, 'MaximumEventAgeInSeconds': 60}.
5. PutEvents one matching event, then ReceiveMessage from the DLQ with MessageAttributeNames=['All'].
6. Expect the captured message's ERROR_CODE attribute to be 'NO_PERMISSIONS' (the target exists; only its policy is missing); observe 'NO_RESOURCE'.
7. Grant the same policy on the target queue and re-send: delivery succeeds at the target, proving the target resource existed throughout.
8. Re-replay redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive to confirm.
