Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: events.disabled-rule-with-a-dead-letter-configured-target-drops-the-event-instead-of-dead-lettering-it events.put-events-entries-over-ten-rejected-whole-and-exactly-ten-delivers
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events.disabled-rule-with-a-dead-letter-configured-target-drops-the-event-instead-of-dead-lettering-it|_receive#21|Timeout|for m in sqs.receive_message(QueueUrl=url, MaxNumberOfMessages=10, WaitTimeSeconds=5,
Issue-Key: events.put-events-entries-over-ten-rejected-whole-and-exactly-ten-delivers|_drain#39|Timeout|resp = sqs.receive_message(QueueUrl=queue_url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: b19f83f365394b0707732ccb779dab0a1cd4fcd2

# events: 2 net-new causes — a DISABLED rule's dead-letter-configured SQS target reaches no dead-letter verdict, and the PutEvents 11-entry whole-request refusal / 10-entry delivery control never completes

> _Note: this issue was identified against the code base at commit `b19f83f365394b0707732ccb779dab0a1cd4fcd2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutEvents

## Description
Two net-new root causes in the EventBridge (`events`) emulator. Both are grounded in behavioral checks that are killed at the suite's 60s per-check budget without ever producing the asserted observation, i.e. the emulator never reaches the state the recording reaches.

Cause 1 of 2: a DISABLED rule whose SQS target carries a DeadLetterConfig produces no dead-letter observation at all, so neither the disabled-period silence nor the post-EnableRule dead letter can be verified.
Failing check id: events.disabled-rule-with-a-dead-letter-configured-target-drops-the-event-instead-of-dead-lettering-it
AWS: recorded behavior only — the Smithy model carries DeadLetterConfig/RetryPolicy as Target members but models no delivery semantics. The recording shows: while a rule is DISABLED, EventBridge does not evaluate it, so an event matching its EventPattern is neither delivered to the target nor written to the target's DeadLetterConfig.Arn, now or later. After EnableRule (DescribeRule then reports State="ENABLED"), the next matching event, whose SQS target queue grants events.amazonaws.com nothing, IS dead-lettered to DeadLetterConfig.Arn as an SQS message whose message attributes are ERROR_CODE="NO_PERMISSIONS", RULE_ARN=<the rule's ARN>, and ERROR_MESSAGE="User: events.amazonaws.com is not authorized to perform: sqs:sendmessage on resource: <target queue ARN> because no resource-based policy allows the sqs:sendmessage action (Service: AmazonSQS; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)". In that message every word is fixed text except the target queue ARN (taken from the Target.Arn of the request) and the request id (per-call, not a requirement). The message body is the original event envelope, so its `id` equals the EventId PutEvents returned.
Emulator: the replay output for this check is only `Error: Check timed out after 60.0s` — the check is killed inside its disabled-period drain / post-enable dead-letter wait, so no dead letter and no silence verdict is ever produced. Nothing distinguishes "evaluated late" from "never dead-lettered" from the emulator side, which is itself the defect: the observable the recording produces is absent.
Why: a client that configures DeadLetterConfig and relies on EventBridge to (a) stay silent while the rule is DISABLED and (b) dead-letter with NO_PERMISSIONS/RULE_ARN once ENABLED cannot distinguish a dropped event from a mis-permissioned one, and operational alarms keyed on ERROR_CODE never fire. A disabled rule that evaluates late would also replay traffic a client believes was suppressed.
Fix: the rule-evaluation path and the target dead-letter writer of the events crate — the rule State gate must short-circuit evaluation before any target/DLQ work, and the dead-letter writer must stamp ERROR_CODE / ERROR_MESSAGE / RULE_ARN message attributes on the DLQ send. Note: open issue 20261215T075416Z-events-a-dead-letter-for-an-sqs-target.md concerns the ERROR_CODE value chosen for an unpermitted SQS target; it does NOT carry this check's replay key and does not cover the DISABLED-state gate.

Cause 2 of 2: the PutEvents entry-count boundary — an 11-entry request refused whole with none of the 11 delivered, and a 10-entry request fully accepted and fully delivered — never completes.
Failing check id: events.put-events-entries-over-ten-rejected-whole-and-exactly-ten-delivers
AWS: Smithy: PutEvents.Entries is @required with @length min 1, max 10 (target PutEventsRequestEntryList). A request of 11 entries is refused whole with HTTP 400, error code "ValidationException", message "1 validation error detected: Value '[<entries>]' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 10", where the fixed text is "1 validation error detected: Value '", "' at 'entries' failed to satisfy constraint: Member must have length less than or equal to " and the limit 10 (the modeled max), and the variable part is the echo of every rejected entry rendered as a Java object dump of the form PutEventsRequestEntry(time=..., source=..., resources=..., detailType=..., eventGroupId=..., detail=..., eventBusName=..., traceHeader=..., kmsKeyIdentifier=..., internalMetadata=...) built from the values the caller sent. No entry of the refused request is ever delivered to a matching rule's target, then or later. A request of exactly 10 entries is accepted with FailedEntryCount=0 and 10 result entries each carrying its own distinct non-empty EventId, and all 10 reach the rule's SQS target.
Emulator: the replay output for this check is only `Error: Check timed out after 60.0s`. The check is killed before its boundary verdicts are produced, so neither the whole-request refusal, its message, nor the exactly-10 delivery control is observable.
Why: a client batching PutEvents up to the documented limit cannot tell a refused over-limit batch from a partially-accepted one, and cannot rely on "refused whole" semantics — an entry leaking through from a refused batch (or the control batch not arriving) silently changes at-least-once delivery guarantees.
Fix: PutEvents input validation (the @length max 10 on Entries, enforced before any entry is enqueued, with the ValidationException message built from the echoed entries) and the rule→SQS-target delivery path in the events crate.

## Evidence
Suite report, service heading `### events`:

#### [mismatch] events.disabled-rule-with-a-dead-letter-configured-target-drops-the-event-instead-of-dead-lettering-it
Error: Check timed out after 60.0s
Expected (from the recording): no DLQ message at all while the rule is DISABLED; after EnableRule, one DLQ message for the next matching event with ERROR_CODE="NO_PERMISSIONS", RULE_ARN=<rule ARN>, ERROR_MESSAGE="User: events.amazonaws.com is not authorized to perform: sqs:sendmessage on resource: <queue ARN> because no resource-based policy allows the sqs:sendmessage action (Service: AmazonSQS; Status Code: 403; Error Code: AccessDenied; Request ID: <id>; Proxy: null)"; and the disabled-period event never appearing afterwards.
Actual: the check is killed at the 60s budget — no dead letter and no silence verdict produced.

#### [mismatch] events.put-events-entries-over-ten-rejected-whole-and-exactly-ten-delivers
Error: Check timed out after 60.0s
Expected (Smithy PutEvents.Entries @length min 1 max 10): HTTP 400 ValidationException "1 validation error detected: Value '[<PutEventsRequestEntry(...) dumps of all 11 entries>]' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 10", none of the 11 entries delivered; then a 10-entry request accepted with FailedEntryCount=0, 10 distinct EventIds, and all 10 markers arriving at the rule's SQS target.
Actual: the check is killed at the 60s budget — the liveness/boundary legs never complete, so neither the refusal nor the 10-entry delivery control is observable.

## Steps to Reproduce
Cause 1: CreateEventBus; PutRule on it with EventPattern {"source":["<source>"]}; create two SQS queues (a bare target queue with no policy, and a DLQ whose policy allows events.amazonaws.com sqs:SendMessage with ArnEquals aws:SourceArn = the rule ARN); PutTargets with the bare queue plus RetryPolicy {MaximumRetryAttempts:185, MaximumEventAgeInSeconds:86400} and DeadLetterConfig {Arn: <dlq arn>}; DisableRule and confirm DescribeRule State=DISABLED; PutEvents one matching entry and drain the DLQ — expect nothing; EnableRule and confirm State=ENABLED; PutEvents a second matching entry and await its dead letter — expect ERROR_CODE=NO_PERMISSIONS, RULE_ARN=<rule ARN> and the AccessDenied ERROR_MESSAGE above; keep draining — the disabled-period event must never appear.

Cause 2: CreateEventBus; PutRule (State=ENABLED) with EventPattern {"source":["<source>"]}; create an SQS queue whose policy allows events.amazonaws.com sqs:SendMessage for the rule ARN; PutTargets the queue; prove routing is live with a throwaway PutEvents; then PutEvents with 11 entries on that bus/source and assert HTTP 400 ValidationException with the over-limit message and that no marker from those 11 ever reaches the queue; then PutEvents with exactly 10 entries and assert FailedEntryCount=0, 10 distinct EventIds, and all 10 markers arriving.
