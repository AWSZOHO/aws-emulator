Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery
Issue-Key: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery|_poll_for_notification#21|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.sns#AmazonSimpleNotificationService
Issue-Commit: a32f948afc90d47aa7afdf32746503337ccc1e1b

# cloudwatch__sns: a CFN-deployed alarm driven to ALARM by SetAlarmState still publishes nothing to its AlarmActions SNS topic, so the topic-policy negative-delivery scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `a32f948afc90d47aa7afdf32746503337ccc1e1b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetAlarmState

## Description
Cause 1 of 1: a CloudFormation-deployed AWS::CloudWatch::Alarm whose AlarmActions name an AWS::SNS::Topic with an SQS subscription does not publish any notification when SetAlarmState drives it to ALARM, so neither the required delivery on the control stack nor the required absence on the restricted-topic-policy stack can be observed and the check is still polling when its deadline arrives. The open issue 20261126T150900Z-cloudwatch-sns-the-cfn-deployed-alarm-sns-sqs.md describes this same scenario but does not carry this run's replay key (the suite did not mark the check as owned), so it is re-reported here against the current build; the two should be closed together.

AWS: Smithy (com.amazonaws.cloudwatch) SetAlarmState — "Temporarily sets the state of an alarm for testing purposes. When the updated state differs from the previous value, the action configured for the appropriate state is invoked. For example, if your alarm is configured to send an Amazon SNS message when an alarm is triggered, temporarily changing the alarm state to ALARM sends an SNS message." Its modeled errors are InvalidFormatFault (400) and ResourceNotFound (404); a successful call is 200 with an empty body. So on AWS the control stack — default topic policy — yields, within seconds, one SQS message whose Body is the SNS envelope and whose envelope Message parses to the alarm JSON with AlarmName = the alarm's name and NewStateValue = 'ALARM'. The twin stack, whose AWS::SNS::TopicPolicy grants only SNS:Subscribe, SNS:Receive and SNS:GetTopicAttributes and omits Publish, delivers nothing, because CloudWatch's publish to that topic is refused by the topic's access policy.

Emulator: both SetAlarmState calls are accepted with 200, but no message ever arrives on either queue — not on the restricted one and not on the control one. The alarm -> SNS -> SQS chain never settles at all, so the positive control ("positive control: expected the notification to be delivered") is never satisfied and the negative assertion ("expected NO delivery when the SNS topic's access policy omits Publish permission") is never graded; the run ends with 'Check timed out after 60.0s'. Because the control never delivers, an emulator that ignores the restrictive topic policy is indistinguishable from one that honours it.

Why: a client that wires an alarm's AlarmActions to an SNS topic with an SQS subscriber — the standard CloudWatch alerting path, and exactly what SetAlarmState exists to let an operator test — receives nothing, so alerting looks configured and is silently inert. A client that relies on a topic policy omitting Publish as a permission boundary gets no evidence either way, so an overly permissive publish would go unnoticed.

Fix: the CloudWatch alarm state-transition/action-invocation path (SetAlarmState must invoke the actions configured for the new state and publish to every ARN in AlarmActions), the SNS publish path's topic-policy authorization for the cloudwatch service principal, and the CFN AWS::CloudWatch::Alarm / AWS::SNS::TopicPolicy handlers that must make the deployed alarm's actions and the deployed topic policy effective.

Traces: cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery.

## Evidence
Expected (AWS): after SetAlarmState(AlarmName=<control alarm>, StateValue='ALARM', StateReason=<any>), ReceiveMessage on the control stack's queue returns, within seconds, an SNS envelope whose Message parses to JSON with AlarmName = <control alarm> and NewStateValue = 'ALARM'; the twin queue, whose topic policy omits Publish, stays empty for the entire absence window.

Actual (emulator): SetAlarmState returns 200 for both alarms, and neither queue ever yields a message. The suite reports, under '### cloudwatch__sns', '[mismatch] cloudwatch__sns.cfn-alarm-missing-sns-topic-policy-no-delivery — Error: Check timed out after 60.0s'. No error code or non-2xx status is involved: the publish simply never happens, so both the delivery and the absence legs are ungraded.

## Steps to Reproduce
1. CreateStack with a template containing AWS::SQS::Queue, AWS::SNS::Topic, AWS::SNS::Subscription (Protocol 'sqs', Endpoint = {Fn::GetAtt: [Queue, Arn]}), an AWS::SQS::QueuePolicy allowing sqs:SendMessage for Principal Service sns.amazonaws.com, and an AWS::CloudWatch::Alarm whose AlarmActions = [{Ref: Topic}]; wait for CREATE_COMPLETE and read Outputs QueueUrl/TopicArn.
2. Deploy a second, identical stack that additionally declares an AWS::SNS::TopicPolicy on that stack's topic granting only SNS:Subscribe, SNS:Receive and SNS:GetTopicAttributes (no Publish).
3. cloudwatch.set_alarm_state(AlarmName=<restricted stack's alarm>, StateValue='ALARM', StateReason='negative: no publish permission').
4. cloudwatch.set_alarm_state(AlarmName=<control stack's alarm>, StateValue='ALARM', StateReason='positive control').
5. sqs.receive_message(QueueUrl=<control stack queue>, MaxNumberOfMessages=10, WaitTimeSeconds=5) repeatedly: expect one SNS envelope whose Message has NewStateValue='ALARM' and AlarmName = <control stack's alarm>. Observed: no message on either queue until the check's deadline.
