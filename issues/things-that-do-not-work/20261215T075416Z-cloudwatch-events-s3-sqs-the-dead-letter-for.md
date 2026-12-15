Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__events__s3__sqs.xsvc-s3-2-eventbridge-target-without-queue-policy-dead-letters-and-counts-failures-until-fixed
Issue-Key: cloudwatch__events__s3__sqs.xsvc-s3-2-eventbridge-target-without-queue-policy-dead-letters-and-counts-failures-until-fixed|run#32|AssertionError|assert attrs.get("ERROR_CODE") == "NO_RESOURCE", (
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.eventbridge#AWSEvents com.amazonaws.s3#AmazonS3 com.amazonaws.sqs#AmazonSQS
Issue-Commit: aa2eccf705b86361bdeb94c2f2e35059750b710b

# cloudwatch__events__s3__sqs: the dead letter for a rule target queue without a policy is stamped ERROR_CODE=NO_PERMISSIONS instead of NO_RESOURCE

> _Note: this issue was identified against the code base at commit `aa2eccf705b86361bdeb94c2f2e35059750b710b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
One net-new root cause, grounded in one failing check the suite lists under `cloudwatch__events__s3__sqs`.

Cause 1 of 1: an S3-sourced event whose rule target queue has no resource policy is dead-lettered with the PERMISSION classification instead of the MISSING-RESOURCE classification AWS records. Failing check: cloudwatch__events__s3__sqs.xsvc-s3-2-eventbridge-target-without-queue-policy-dead-letters-and-counts-failures-until-fixed (assertion at check line 123).

AWS: EventBridge assumes no role for an SQS rule target — the send is authorized solely by the destination queue's resource policy — and stamps the dead letter it writes to the target's DeadLetterConfig queue with ERROR_CODE, ERROR_MESSAGE, RULE_ARN and TARGET_ARN. Smithy (eventbridge): Target$DeadLetterConfig -> DeadLetterConfig — "Configuration details of the Amazon SQS queue for EventBridge to use as a dead-letter queue (DLQ)"; DeadLetterConfig$Arn — "The ARN of the SQS queue specified as the target for the dead-letter queue." The dead-letter message attributes themselves are NOT modelled, so their values are recorded behavior only. Smithy (sqs): SendMessage models QueueDoesNotExist (httpError 400, awsQueryError `AWS.SimpleQueueService.NonExistentQueue`) and no AccessDenied at all, so a 403/AccessDenied in SQS's name is not a refusal SQS can return. For a target queue that exists but authorizes events.amazonaws.com nothing, the recording requires ERROR_CODE = the fixed token `NO_RESOURCE` and ERROR_MESSAGE = SQS's fixed NonExistentQueue sentence `The specified queue does not exist or you do not have access to it. (Service: AmazonSQS; Status Code: 400; Error Code: AWS.SimpleQueueService.NonExistentQueue; Request ID: <id>; Proxy: null)` (every word plus the parenthesised Service / Status Code / Error Code / Proxy fields fixed; only `<id>` per-run), with RULE_ARN / TARGET_ARN from the failing delivery's rule and target in state. The check proves the queue exists by granting the policy afterwards and seeing the same event class delivered.

Emulator: the dead letter arrives with correct RULE_ARN and TARGET_ARN, but ERROR_CODE='NO_PERMISSIONS' and ERROR_MESSAGE='User: events.amazonaws.com is not authorized to perform: sqs:sendmessage on resource: <target queue ARN> because no resource-based policy allows the sqs:sendmessage action (Service: AmazonSQS; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)'.

Why: ERROR_CODE/ERROR_MESSAGE are the only fields telling an operator or an automated redrive tool why the delivery failed; a consumer branching on NO_RESOURCE never fires and one parsing the status/code pair reads 403/AccessDenied where AWS reports 400/AWS.SimpleQueueService.NonExistentQueue, so triage and alarming on the failure path take the wrong branch.

Fix: the EventBridge rule-target delivery failure path that classifies a failed send and fills the dead-letter ERROR_CODE/ERROR_MESSAGE attributes, together with the SQS SendMessage authorization refusal it records.

CONFLICT a fixer MUST resolve — do NOT flip the classifier globally: elbv2__events__sqs.xsvc-elbv2-1-unpermitted-queue-target-routes-event-to-dead-letter-queue and redshift__sqs.sqs-dead-letter-queue-captures-failed-eventbridge-delivery-positive currently PASS and require ERROR_CODE='NO_PERMISSIONS' for the same shape (open issues 20261204T231231Z-elbv2-events-sqs-the-dead-letter-for-an.md, 20261213T210549Z-redshift-sqs-a-custom-putevents-dead-lettered-for.md). A discriminator is needed, not a second global flip.

Traces: cloudwatch__events__s3__sqs.xsvc-s3-2-eventbridge-target-without-queue-policy-dead-letters-and-counts-failures-until-fixed (line 123).

## Evidence
Failing check cloudwatch__events__s3__sqs.xsvc-s3-2-eventbridge-target-without-queue-policy-dead-letters-and-counts-failures-until-fixed, line 123:
  assert attrs.get("ERROR_CODE") == "NO_RESOURCE", (...)
  AssertionError: dead letter carries ERROR_CODE='NO_PERMISSIONS', expected 'NO_RESOURCE' (all attributes: {'ERROR_CODE': 'NO_PERMISSIONS', 'ERROR_MESSAGE': 'User: events.amazonaws.com is not authorized to perform: sqs:sendmessage on resource: <target queue ARN> because no resource-based policy allows the sqs:sendmessage action (Service: AmazonSQS; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)', 'RULE_ARN': 'arn:aws:events:<region>:<account>:rule/<rule>', 'TARGET_ARN': '<target queue ARN>'})

Expected: ERROR_CODE='NO_RESOURCE' with SQS's NonExistentQueue sentence (Status Code 400 / AWS.SimpleQueueService.NonExistentQueue) — all fixed text except the per-run Request ID; RULE_ARN/TARGET_ARN already correct.
Actual: ERROR_CODE='NO_PERMISSIONS' with the 403 AccessDenied sentence.

Smithy (sqs) SendMessage errors: InvalidAddress(404), InvalidMessageContents(400), InvalidSecurity(403), KMS.*(400/403), QueueDoesNotExist(400, awsQueryError 'AWS.SimpleQueueService.NonExistentQueue'), RequestThrottled(403), UnsupportedOperation(400) — no AccessDenied.

## Steps to Reproduce
1. CreateBucket and PutBucketNotificationConfiguration so PutObject publishes to EventBridge.
2. CreateQueue for rule A's permitted target (policy allows events.amazonaws.com), CreateQueue for rule B's target with NO policy, and CreateQueue for B's DLQ (policy allows events.amazonaws.com).
3. PutRule A and PutRule B on the default bus matching the S3 Object Created event; PutTargets B with {Arn: <no-policy queue arn>, DeadLetterConfig: {Arn: <dlq arn>}}.
4. PutObject the key so one event is published; confirm A's permitted queue receives it and B's queue does not.
5. ReceiveMessage B's DLQ with MessageAttributeNames=['All'] and read the dead letter's attributes.
   Expected: ERROR_CODE='NO_RESOURCE' with SQS's NonExistentQueue sentence.
   Emulator: ERROR_CODE='NO_PERMISSIONS' with the 403 AccessDenied sentence.
6. SetQueueAttributes granting B's queue the policy and PutObject again — delivery now succeeds to that queue.
