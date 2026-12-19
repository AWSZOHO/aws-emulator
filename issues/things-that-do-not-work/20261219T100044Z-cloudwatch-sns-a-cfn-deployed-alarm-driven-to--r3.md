Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery
Issue-Key: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery|_poll_for_notification#21|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: 24cc10a71abceb75e08f4c31e5a161f482dd3db6

# cloudwatch__sns: a CFN-deployed alarm driven to ALARM by SetAlarmState delivers nothing through its AlarmActions SNS topic to SQS, so the topic-policy publish boundary is never graded (1 cause)

> _Note: this issue was identified against the code base at commit `24cc10a71abceb75e08f4c31e5a161f482dd3db6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetAlarmState

## Description
Cause 1 of 1: a CloudFormation-deployed AWS::CloudWatch::Alarm whose AlarmActions name an SNS topic with an SQS subscriber never delivers a notification when the alarm is driven to ALARM with SetAlarmState, on either the control stack (default topic policy) or the twin stack whose AWS::SNS::TopicPolicy omits Publish. Failing check: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery.

NOTE: open issue 20261126T150900Z-cloudwatch-sns-the-cfn-deployed-alarm-sns-sqs.md describes this same behavior and names this check in its Issue-Trace-Ids, but the replay did not mark the check as OWNED (its recorded Issue-Key no longer matches the failure's current frame), so it is re-filed here and that issue is named rather than duplicated silently; a fixer should treat the two as one work item.

AWS: Smithy (com.amazonaws.cloudwatch) SetAlarmState — input AlarmName (required, @length 1-255), StateValue (required, enum), StateReason (required, @length 0-1023), optional StateReasonData (@length 0-4000); output is Unit (HTTP 200, empty body); only modeled errors are InvalidFormatFault (400, awsQueryError InvalidFormat) and ResourceNotFound (404). Its documentation states that it "temporarily sets the state of an alarm for testing purposes. When the updated state differs from the previous value, the action configured for the appropriate state is invoked", explicitly giving an SNS message as the example. So on AWS the control stack delivers, within seconds, one SQS message whose Body is the SNS envelope and whose envelope Message parses to alarm JSON with AlarmName = the alarm's name and NewStateValue = "ALARM"; the twin stack, whose topic policy grants only SNS:Subscribe/SNS:Receive/SNS:GetTopicAttributes and omits Publish, delivers nothing because CloudWatch's publish to that topic is refused by the resource policy.

Emulator: SetAlarmState is accepted with 200 for both alarms, but no message ever appears on either queue. The positive-control poll (90 s budget, 5 s long-poll receives) never returns an envelope, so the check is still polling when the harness kills it: the replay reports, under ### cloudwatch__sns, '[mismatch] cfn-alarm-missing-sns-topic-policy-no-delivery — Error: Check timed out after 60.0s'. Neither the required delivery nor the required absence is ever produced, so the emulator also cannot be shown to honour or ignore the restrictive topic policy that this scenario exists to grade.

Why: a client wiring an alarm's AlarmActions to an SNS topic with an SQS subscriber — the standard CloudWatch alerting path — gets nothing at all: alerting looks configured (CREATE_COMPLETE stack, 200 from SetAlarmState) and is silently inert, and no monitoring built on it ever fires. A client relying on a topic policy that omits Publish to block alerting likewise gets no evidence either way, so an overly-permissive publish is indistinguishable from a working deny.

Fix: the CloudWatch alarm state-transition / action-invocation path (SetAlarmState must invoke the actions configured for the new state and publish to each ARN in AlarmActions), the SNS publish path's topic-policy authorization for the cloudwatch service principal, and the CloudFormation AWS::CloudWatch::Alarm and AWS::SNS::TopicPolicy handlers that must make the deployed alarm's actions and the deployed policy effective.

Traces: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery.

## Evidence
Expected (AWS): after cloudwatch.SetAlarmState(AlarmName=<control alarm>, StateValue='ALARM', StateReason=<text>), sqs.ReceiveMessage on the control stack's queue returns, within seconds, one message whose Body is the SNS envelope and whose envelope["Message"] parses to JSON with AlarmName = <control alarm> and NewStateValue = 'ALARM'. The twin stack's queue, whose AWS::SNS::TopicPolicy grants only SNS:Subscribe/SNS:Receive/SNS:GetTopicAttributes, stays empty for the whole absence window.

Actual (emulator): both SetAlarmState calls answer 200, and neither queue ever yields a message. The suite reports under '### cloudwatch__sns': '[mismatch] cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery — Error: Check timed out after 60.0s'. The positive-control assertion 'positive control: expected the notification to be delivered' is never reached and the negative assertion 'expected NO delivery when the SNS topic's access policy omits Publish permission' is never graded.

No value in this report is environment-specific: the requirement is that the delivery happens at all and that its envelope carries the request's own alarm name and the new state 'ALARM'; queue URLs, topic ARNs, generated names and timestamps vary per run and are not part of it.

## Steps to Reproduce
1. cloudformation.CreateStack with a template containing AWS::SQS::Queue, AWS::SNS::Topic, AWS::SNS::Subscription (Protocol 'sqs', Endpoint = Fn::GetAtt Queue.Arn), an AWS::SQS::QueuePolicy allowing sqs:SendMessage from Service sns.amazonaws.com with Condition ArnEquals aws:SourceArn = the topic, and an AWS::CloudWatch::Alarm (Namespace 'sim2real/behavioral', MetricName 'check', Statistic Average, Period 60, EvaluationPeriods 1, Threshold 1, ComparisonOperator GreaterThanThreshold, TreatMissingData notBreaching) whose AlarmActions = [{Ref: Topic}]; Outputs expose the queue URL. Wait for CREATE_COMPLETE.
2. Deploy a second, identical stack that additionally declares an AWS::SNS::TopicPolicy on its topic granting only SNS:Subscribe, SNS:Receive and SNS:GetTopicAttributes (no Publish). Wait for CREATE_COMPLETE.
3. cloudwatch.SetAlarmState(AlarmName=<restricted stack's alarm>, StateValue='ALARM', StateReason='negative: no publish permission').
4. cloudwatch.SetAlarmState(AlarmName=<control stack's alarm>, StateValue='ALARM', StateReason='positive control').
5. sqs.ReceiveMessage(QueueUrl=<control stack's queue>, MaxNumberOfMessages=10, WaitTimeSeconds=5) repeatedly: expect one SNS envelope whose Message has AlarmName = <control alarm> and NewStateValue='ALARM'. Observed: no message on the control queue (nor on the restricted queue) for the whole run.
