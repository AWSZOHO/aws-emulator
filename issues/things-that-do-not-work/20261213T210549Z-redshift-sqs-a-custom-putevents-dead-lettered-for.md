Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive
Issue-Key: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive|run#17|AssertionError|assert error_code == "NO_PERMISSIONS", (
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 8adc569ad4617e2ff6201f7761fbec4bb5466b44

# redshift__sqs: a custom PutEvents dead-lettered for an unpermitted SQS target is stamped ERROR_CODE=NO_RESOURCE instead of NO_PERMISSIONS

> _Note: this issue was identified against the code base at commit `8adc569ad4617e2ff6201f7761fbec4bb5466b44`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause, grounded in one failing check the suite lists under `redshift__sqs`.

Cause 1 of 1: when an EventBridge rule on the default bus has an SQS target whose resource policy grants events.amazonaws.com nothing, the dead letter EventBridge writes to that target's DeadLetterConfig queue is classified as a MISSING-RESOURCE failure instead of a PERMISSION failure. Failing check: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive.

AWS: EventBridge assumes no role for an SQS target — the send is authorized solely by the destination queue's resource policy — and when the delivery fails it stamps the dead letter with message attributes recording why. Smithy (eventbridge): `Target$DeadLetterConfig` -> `DeadLetterConfig` — "Configuration details of the Amazon SQS queue for EventBridge to use as a dead-letter queue (DLQ)" (doc points at eb-rule-event-delivery.html#eb-rule-dlq), `DeadLetterConfig$Arn` — "The ARN of the SQS queue specified as the target for the dead-letter queue."; `Target$RetryPolicy` — "The retry policy configuration to use for the dead-letter queue." The dead-letter message attributes themselves are NOT modelled, so their values are recorded behavior only. For a target queue that EXISTS but authorizes the service nothing, the recording requires ERROR_CODE = the fixed token `NO_PERMISSIONS` (the permission class; `NO_RESOURCE` is the class AWS uses for a target that does not exist), ERROR_MESSAGE = the refusal the target service returned for the unauthorized send, and RULE_ARN / TARGET_ARN = the failing delivery's rule and target ARNs taken from state (per-run values, template slots, not part of the requirement). That the queue exists throughout is proved by the check's own repair leg: after SetQueueAttributes grants that rule `sqs:SendMessage` on the same queue, an identical event is delivered to that very queue. Smithy (sqs) SendMessage models QueueDoesNotExist with awsQueryError code `AWS.SimpleQueueService.NonExistentQueue` and httpError 400 — the not-found class — so attributing this failure to that code reports an existing, correctly addressed queue as missing.

Emulator: the dead letter does arrive on the DLQ and carries the right body and the right RULE_ARN, but its ERROR_CODE attribute is the string `NO_RESOURCE` where AWS has `NO_PERMISSIONS`, and the accompanying ERROR_MESSAGE is SQS's NonExistentQueue refusal (`The specified queue does not exist or you do not have access to it.`, whose every word plus the parenthesised Service / Status Code / Error Code / Proxy fields are fixed text and only the request id is per-run) rather than the unauthorized-send refusal. The check's assertion `error_code == "NO_PERMISSIONS"` fails with `got 'NO_RESOURCE'`.

Note: open issue 20261204T231231Z-elbv2-events-sqs-the-dead-letter-for-an.md describes the same misclassification for a CloudTrail-sourced event under `elbv2__events__sqs`, but it does not carry this check's replay key and does not cover this shape — a plain custom-source PutEvents on the default bus with a single unpermitted target created with no resource policy at all. That issue also records a CONFLICT a fixer must resolve: two other open issues (20261127T024328Z-events-an-sqs-target-whose-queue-policy-does.md and 20261115T165311Z-events-the-eventbridge-sqs-target-dead-letter-error.md) assert the OPPOSITE pair for other checks of the same misconfiguration, so the classifier must discriminate rather than be flipped globally.

Why: ERROR_CODE / ERROR_MESSAGE are the only fields that tell an operator or an automated redrive tool why a delivery failed. A consumer branching on `NO_PERMISSIONS` — the signal meaning "grant the target queue's policy" — never fires, and one branching on `NO_RESOURCE` is sent to recreate a queue that exists and was addressed correctly, so triage, alarming and redrive all take the wrong branch for the commonest EventBridge→SQS misconfiguration.

Fix: EventBridge's rule-target delivery failure path — the classifier that turns a failed target send into the dead letter's ERROR_CODE / ERROR_MESSAGE attributes — together with the SQS SendMessage authorization refusal it records (an unauthorized send must surface as an authorization refusal, not as QueueDoesNotExist). The DLQ transport itself, the body and RULE_ARN / TARGET_ARN are already right.

Traces: redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive (assertion at check line 61).

## Evidence
Failing check redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive, line 61:
  assert error_code == "NO_PERMISSIONS", (
      f"expected ERROR_CODE=NO_PERMISSIONS (missing SQS resource policy), got {error_code!r}")
  AssertionError: expected ERROR_CODE=NO_PERMISSIONS (missing SQS resource policy), got 'NO_RESOURCE'

The preceding assertions passed, so the dead letter was produced, its body carried the published event's detail token, and its RULE_ARN attribute equalled the rule's ARN; only the failure classification diverges.

Expected dead-letter message attributes for a rule target queue that exists and whose policy grants events.amazonaws.com nothing:
  ERROR_CODE    = 'NO_PERMISSIONS'   (fixed token)
  ERROR_MESSAGE = the refusal the unauthorized sqs:SendMessage produced
  RULE_ARN / TARGET_ARN = the failing rule's and target's ARNs from state (per-run values)
Actual:
  ERROR_CODE    = 'NO_RESOURCE'
  ERROR_MESSAGE = SQS's NonExistentQueue refusal ('The specified queue does not exist or you do not have access to it. (Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)' — all fixed text except the per-run request id)
  RULE_ARN      = correct

The queue is not missing: the check's repair leg grants it the queue policy and an identical event is then delivered to that same queue.

Smithy (eventbridge) Target$DeadLetterConfig: "The DeadLetterConfig that defines the target queue to send dead-letter queue events to."; DeadLetterConfig$Arn: "The ARN of the SQS queue specified as the target for the dead-letter queue." The DLQ message attributes are unmodelled — recorded behavior only.
Smithy (sqs) SendMessage errors include QueueDoesNotExist (httpError 400, awsQueryError 'AWS.SimpleQueueService.NonExistentQueue') — the not-found class, which is not the class of an authorization failure.

## Steps to Reproduce
1. CreateQueue twice: a DLQ and a target queue; leave the TARGET queue with no resource policy at all.
2. SetQueueAttributes on the DLQ with a Policy allowing Principal {"Service": "events.amazonaws.com"} to sqs:SendMessage on the DLQ ARN, conditioned on aws:SourceArn = the rule ARN.
3. PutRule on the default bus with EventPattern {"source": ["sim2real.dlqtest"], "detail-type": ["DLQ Capture Test"]}, State=ENABLED.
4. PutTargets with one target: {Id: "1", Arn: <target queue arn>, DeadLetterConfig: {Arn: <dlq arn>}, RetryPolicy: {MaximumRetryAttempts: 0, MaximumEventAgeInSeconds: 60}}.
5. PutEvents one entry with Source=sim2real.dlqtest, DetailType="DLQ Capture Test", Detail={"token": <token>}.
6. ReceiveMessage the DLQ with MessageAttributeNames=["All"] and read the dead letter's attributes.
   Expected: ERROR_CODE='NO_PERMISSIONS' with the unauthorized-send refusal in ERROR_MESSAGE, RULE_ARN/TARGET_ARN naming the rule and the unpermitted target.
   Emulator: ERROR_CODE='NO_RESOURCE' with SQS's 'The specified queue does not exist or you do not have access to it. ...' NonExistentQueue sentence.
7. Confirm the unpermitted target received nothing, then SetQueueAttributes granting that rule sqs:SendMessage and PutEvents the same kind of event again — it is now delivered to the same queue, proving the queue existed and was addressed correctly all along.
