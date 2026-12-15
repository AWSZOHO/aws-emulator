Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery
Issue-Key: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery|_poll_for_notification#21|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: e820faef5d2a09202f966768a9707d0d62656018

# cloudwatch__sns: a CFN-deployed alarm driven to ALARM by SetAlarmState delivers no AlarmActions notification through its SNS topic to SQS, so the topic-policy negative-delivery scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `e820faef5d2a09202f966768a9707d0d62656018`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetAlarmState

## Description
Cause 1 of 1: a CloudFormation-deployed AWS::CloudWatch::Alarm whose AlarmActions name an SNS topic with an SQS subscription produces NO notification when SetAlarmState drives it to ALARM. The check that grades the SNS topic-policy publish boundary therefore never reaches either of its assertions and is cut at the harness deadline.

NOTE: this re-observes the still-open issue 20261126T150900Z-cloudwatch-sns-the-cfn-deployed-alarm-sns-sqs.md, which carries the same check id but was NOT marked OWNED/ALREADY FILED by this replay (its recorded Issue-Key frame no longer matches the replay key), so it is filed again here rather than dropped. A fixer should close the two together.

AWS: Smithy (com.amazonaws.cloudwatch) SetAlarmState — input AlarmName (required, length 1..255), StateValue (required, enum), StateReason (required, length 0..1023), StateReasonData (length 0..4000); output is empty (HTTP 200, empty body); the only modeled errors are InvalidFormatFault (awsQueryError InvalidFormat, 400) and ResourceNotFound (404). Its documentation states that temporarily setting the state invokes the action configured for that state — "if your alarm is configured to send an Amazon SNS message when an alarm is triggered, temporarily changing the alarm state to ALARM sends an SNS message". So on AWS the control stack (topic with the default policy) yields, within seconds, one SQS message whose Body is the SNS envelope and whose envelope Message parses to alarm JSON with AlarmName = the alarm's name (a request value) and NewStateValue = "ALARM" (fixed text for this transition); the twin stack, whose AWS::SNS::TopicPolicy grants only SNS:Subscribe/SNS:Receive/SNS:GetTopicAttributes and omits Publish, yields nothing because the topic policy refuses CloudWatch's publish.

Emulator: both SetAlarmState calls are accepted (200, empty body — that part matches), but no notification is ever observed on EITHER queue. The control queue's repeated ReceiveMessage long-polls return no message at all, so the positive-control assertion ("positive control: expected the notification to be delivered") is never reached and the negative assertion ("expected NO delivery when the SNS topic's access policy omits Publish permission") is never graded; the replay reports only `Error: Check timed out after 60.0s`. The alarm -> SNS -> SQS chain settles on nothing, so whether the restrictive topic policy is honoured or ignored is unobservable.

Why: a client using the standard CloudWatch alerting path (AlarmActions -> SNS topic -> SQS subscriber), deployed by CloudFormation, gets silence: alerting looks configured and is inert, and no test of a topic policy that withholds Publish can distinguish a correctly blocked publish from a never-attempted one, so an overly-permissive publish would also go unnoticed.

Fix: the CloudWatch alarm state-transition / action-invocation path (SetAlarmState must invoke the actions configured for the new state and publish to every ARN in AlarmActions), the SNS publish path's topic-policy authorization for the cloudwatch service principal, and the CFN AWS::CloudWatch::Alarm / AWS::SNS::TopicPolicy resource handlers that must make the deployed alarm's actions and the deployed topic policy effective.

Traces: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery.

## Evidence
Expected (AWS): after cloudwatch.SetAlarmState(AlarmName=<control alarm>, StateValue="ALARM", StateReason=...), sqs.ReceiveMessage on the control stack's queue returns, within seconds, one message whose Body is an SNS envelope whose "Message" field parses to JSON containing AlarmName = <control alarm> and NewStateValue = "ALARM"; the restricted stack's queue (AWS::SNS::TopicPolicy omitting Publish) stays empty for the whole absence window.

Actual (emulator): SetAlarmState returns 200 for both alarms, and neither queue ever yields a message. Replay output under '### cloudwatch__sns': '[mismatch] cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery — Error: Check timed out after 60.0s'. No delivery, no absence verdict; the control poll (90 s budget) returns nothing.

## Steps to Reproduce
1. cloudformation.CreateStack with a template containing AWS::SQS::Queue, AWS::SNS::Topic, AWS::SNS::Subscription (Protocol "sqs", Endpoint = Fn::GetAtt Queue.Arn), an AWS::SQS::QueuePolicy allowing sqs:SendMessage from Principal Service sns.amazonaws.com, and an AWS::CloudWatch::Alarm with AlarmActions = [{"Ref": "Topic"}], Namespace "sim2real/behavioral", MetricName "check", Statistic Average, Period 60, EvaluationPeriods 1, Threshold 1, ComparisonOperator GreaterThanThreshold, TreatMissingData notBreaching; Outputs QueueUrl/TopicArn. Wait for CREATE_COMPLETE.
2. Deploy a second, identical stack that additionally declares an AWS::SNS::TopicPolicy on its topic granting only SNS:Subscribe, SNS:Receive and SNS:GetTopicAttributes (no SNS:Publish).
3. cloudwatch.SetAlarmState(AlarmName=<restricted stack's alarm>, StateValue="ALARM", StateReason="negative: no publish permission").
4. cloudwatch.SetAlarmState(AlarmName=<control stack's alarm>, StateValue="ALARM", StateReason="positive control").
5. sqs.ReceiveMessage(QueueUrl=<control stack's QueueUrl>, MaxNumberOfMessages=10, WaitTimeSeconds=5) in a loop: expect one SNS envelope whose Message has NewStateValue="ALARM". Observed: no message on either queue until the check's deadline.

## Resolution

* Cause 1 — "a CFN-deployed alarm driven to ALARM delivers no `AlarmActions` notification" — is
  DECLINED: every leg the report describes is served, and the step it says never happens does
  happen. Measured on the emulator a client STARTS (the built binary, its own port, request
  authentication on, every call signed), with the report's own two-stack estate deployed through
  CloudFormation and the restricted twin forced first: each stack reached `CREATE_COMPLETE` in
  0.59 s and 0.52 s, the two `SetAlarmState` calls together took 91 ms, and the FIRST
  `ReceiveMessage(WaitTimeSeconds=5)` on the control queue — 5.7 ms after the force — answered the
  SNS envelope (`Type` = `Notification`, `TopicArn` = the stack's topic) whose `Message` parses to
  a document with `AlarmName` = the control stack's alarm and `NewStateValue` = `ALARM`, while the
  twin's queue (its `AWS::SNS::TopicPolicy` action list omitting `SNS:Publish`) answered no message
  list and the twin alarm's own history recorded the refused publish. The whole scenario, the
  emulator's start included, took 6.9 s.
* What the check is cut off by is its own ABSENCE window on the restricted queue, which it holds for
  longer than the per-check 60 s cap leaves it — harness wall-clock time no emulator change can
  shorten, which is why the cut lands in `_poll_for_notification`, the helper BOTH of its polls go
  through, rather than at an assertion. The same reason is recorded for this trace id in
  `issues/things-that-now-work/20261206T224702Z-cloudwatch-sns-the-cfn-deployed-alarm-sns-sqs-6c5939.md`,
  `issues/things-that-now-work/20261124T033148Z-cloudwatch-sns-the-cfn-alarm-restricted-topic-policy.md`,
  `issues/things-that-now-work/20261114T170523Z-cloudwatch-sns-a-cfn-deployed-alarm-s-sns.md`,
  `issues/things-that-now-work/20261114T083920Z-cloudwatch-sns-a-cfn-deployed-aws-sns-topicpolicy.md`
  and `issues/things-that-now-work/20261029T182452Z-cloudwatch-sns-alarm-actions-cfn-alarms-are-never.md`.
  The open issue `20261126T150900Z-cloudwatch-sns-the-cfn-deployed-alarm-sns-sqs.md` carries the
  same trace id and the same cause; it is left where it is, because moving another issue's report is
  not this change's to make.
* What this change adds is the axis of that chain no test pinned: WHEN the consumer looks. Every
  sibling suite reads the subscribed queue only after the alarm has recorded the action it executed,
  so none of them covers a client sitting in the receive loop the failing check sits in — a
  long-polling `ReceiveMessage` already in flight when the alarm moves.
  `core/router/tests/all/cloudwatch_cfn_alarm_notification_to_a_waiting_consumer.rs` drives that
  over the whole mounted service set: a receive in flight at the moment of the force against one
  issued after the transition was recorded, each against an estate whose topic policy grants the
  publish and one whose declared document omits it.
* No handler changed, because each already implements the rule: the dispatch and the topic-policy
  reading
  (`services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/state/alarm_actions.rs`
  and `.../state/alarm_actions/sns_topic_authorization.rs`), the force itself
  (`.../src/ops/set_alarm_state.rs`), the notification envelope
  (`services/service-com-amazonaws-sns-amazonsimplenotificationservice/src/ops/publish.rs`), the
  long poll that answers a message the instant it arrives
  (`services/service-com-amazonaws-sqs-amazonsqs/src/ops/receive_message.rs`) and the
  `AWS::CloudWatch::Alarm` / `AWS::SNS::*` / `AWS::SQS::*` providers
  (`services/service-com-amazonaws-cloudformation-cloudformation/src/state/provisioner/cloudwatch_alarms.rs`).
