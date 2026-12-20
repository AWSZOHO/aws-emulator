Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ec2__elbv2.elb-target-health-change-event-not-delivered-without-eventbridge-rule
Issue-Key: autoscaling__ec2__elbv2.elb-target-health-change-event-not-delivered-without-eventbridge-rule|_receive_matching_message#24|Timeout|resp = sqs.receive_message(
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: fcdbebb63cb6de39ddd0afea76076189a2765dc4

# autoscaling__ec2__elbv2: a CloudWatch alarm state transition is never delivered to a matching EventBridge rule's SQS target, so the target-health eventing differential reaches no verdict

> _Note: this issue was identified against the code base at commit `fcdbebb63cb6de39ddd0afea76076189a2765dc4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetAlarmState

## Description
Cause 1 of 1: a forced CloudWatch alarm state transition produces no "CloudWatch Alarm State Change" event on the default EventBridge bus, so an EventBridge rule whose pattern matches that alarm never delivers anything to its SQS target. Failing check id: autoscaling__ec2__elbv2.elb-target-health-change-event-not-delivered-without-eventbridge-rule.

AWS: every state transition of a CloudWatch metric alarm — including one forced with SetAlarmState — is published to the account's default EventBridge event bus as an event with source "aws.cloudwatch", detail-type "CloudWatch Alarm State Change", and a detail document carrying at least detail.alarmName (the alarm named in the request), detail.state.value (the new state) and detail.previousState.value (the state it left). Smithy: cloudwatch SetAlarmState documents that "Temporarily sets the state of an alarm for testing purposes. When the updated state differs from the previous value, the action configured for the appropriate state is invoked" — the EventBridge emission itself is not modeled in Smithy, so for the event envelope this is documented/recorded behavior only. A rule whose EventPattern matches {"source":["aws.cloudwatch"],"detail-type":["CloudWatch Alarm State Change"],"detail":{"alarmName":[<that alarm>]}} with an SQS queue target must therefore receive one message per transition within seconds; with no such rule in place the transition is delivered nowhere (the negative half of the differential).

Emulator: the check drives the alarm to ALARM, confirms nothing is delivered without a rule, then creates the matching rule plus SQS target and re-drives the alarm ALARM -> OK, re-driving the transition in a loop until a matching message arrives. No message ever arrives: the check consumes its entire 60 s budget and is killed with "Check timed out after 60.0s", so neither half of the differential is graded. The negative half (no rule -> no delivery) alone costs 40 s of waiting, so the budget is only exceeded because the positive control — the transition that must be delivered once the rule exists — produces no message at all.

Why: a client that wires alarm-driven automation off EventBridge (an alarm on a target group's AWS/ApplicationELB UnHealthyHostCount routed to a queue, a Lambda or a runbook) sees its rule match nothing against this emulator. Every consumer of "CloudWatch Alarm State Change" is silently dead, and because the emulator also never emits the event, a test cannot distinguish "no rule, correctly nothing delivered" from "rule present and broken" — the emulator answers the same way in both cases, which is exactly the distinction this differential exists to make.

Fix: the cloudwatch alarm state-transition path (the SetAlarmState handler and whatever shared code applies an alarm state change) must publish the "CloudWatch Alarm State Change" event to the default event bus on every state change, and the eventbridge rule-matching/target-delivery path must fan it out to the rule's SQS target. The event envelope (source, detail-type) and the detail members alarmName, state.value and previousState.value are the requirement; the alarm name, the state values and timestamps are taken from the request and the alarm's stored state, never fixed text.

Traces: autoscaling__ec2__elbv2.elb-target-health-change-event-not-delivered-without-eventbridge-rule.

Related but NOT covering this: 20261219T133234Z-cloudwatch-a-metric-alarm-s-alarmactions-never-deliver.md and 20261219T100044Z-cloudwatch-sns-a-cfn-deployed-alarm-driven-to--r3.md concern the alarm's own AlarmActions (SNS) delivery, not the EventBridge event an alarm transition must emit; 20261217T011029Z-autoscaling-ec2-elbv2-2-net-new-causes-createautoscalinggroup.md and 20261102T085002Z-autoscaling-ec2-elbv2-2-net-new-root-causes.md are unrelated Auto Scaling/ELB causes.

## Evidence
Expected (AWS): after put_metric_alarm on AWS/ApplicationELB UnHealthyHostCount and set_alarm_state(StateValue="ALARM"), with no EventBridge rule present nothing is delivered to the test queue; once a rule with pattern {"source":["aws.cloudwatch"],"detail-type":["CloudWatch Alarm State Change"],"detail":{"alarmName":[<alarm>]}} and an SQS target is created, the next set_alarm_state(StateValue="OK") puts exactly one message on the queue whose body has detail-type == "CloudWatch Alarm State Change", detail.state.value == "OK" and detail.previousState.value == "ALARM".

Actual (emulator): no message with detail.alarmName == <alarm> is ever received on the queue. The positive control re-drives the ALARM -> OK transition repeatedly and receives nothing, and the check is killed by its budget: "[mismatch] autoscaling__ec2__elbv2.elb-target-health-change-event-not-delivered-without-eventbridge-rule — Error: Check timed out after 60.0s". The assertions on detail-type, detail.state.value and detail.previousState.value are therefore never reached.

## Steps to Reproduce
1. Create a VPC with two subnets and a security group; create an internal application load balancer and an instance-type target group in it (elbv2 CreateLoadBalancer / CreateTargetGroup).
2. cloudwatch PutMetricAlarm on Namespace=AWS/ApplicationELB, MetricName=UnHealthyHostCount with dimensions TargetGroup=<tg suffix>, LoadBalancer=<lb suffix>, Statistic=Maximum, Period=60, EvaluationPeriods=1, Threshold=1, ComparisonOperator=GreaterThanOrEqualToThreshold.
3. cloudwatch SetAlarmState(AlarmName=<alarm>, StateValue=ALARM) and poll DescribeAlarms until StateValue == ALARM.
4. Create an SQS queue and confirm no message mentioning the alarm arrives (correct: nothing is delivered, no rule exists).
5. events PutRule with pattern {"source":["aws.cloudwatch"],"detail-type":["CloudWatch Alarm State Change"],"detail":{"alarmName":[<alarm>]}} and PutTargets naming the queue (with the matching queue policy).
6. cloudwatch SetAlarmState(AlarmName=<alarm>, StateValue=OK) and poll ReceiveMessage. Observed: no message ever arrives, however many times the ALARM -> OK transition is re-driven.
