Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled
Issue-Key: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled|_wait_for#29|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 89e7ae535ab64a06c01b32aac3343303780c75dc

# application-autoscaling__cloudwatch__ecs: the actions-disabled alarm scenario reaches no verdict — a muted alarm's step scaling and its post-EnableAlarmActions firing are never observable

> _Note: this issue was identified against the code base at commit `89e7ae535ab64a06c01b32aac3343303780c75dc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutMetricAlarm

## Description
Cause 1 of 1 — the ActionsEnabled=false withholding and the firing after EnableAlarmActions never settle.
AWS: an alarm created with ActionsEnabled=false transitions to ALARM but runs no action — no scaling activity appears on the Application Auto Scaling target, DescribeAlarmHistory HistoryItemType=Action is empty, and the ECS service's desiredCount is unchanged. After EnableAlarmActions and a re-armed transition, the step policy runs: one Successful scaling activity whose Description is "Setting desired count to <N>." (fixed text, <N> the capacity the step resolves to), desiredCount moves to it, and the alarm history gains exactly one Action item with HistorySummary "Successfully executed action <policyARN>" (fixed text with the policy ARN from the request) (recorded behavior).
Emulator: the check is killed at its budget ("Check timed out after 60.0s") with no verdict — neither the muted leg nor the enabled leg ever settles, so the emulator never demonstrates that a muted alarm withholds the action or that enabling it delivers one.
Why: a client that mutes an alarm and later enables its actions gets no observable behavior either way — no activity, no alarm-history Action item, no capacity movement to poll for.
Fix: the alarm action dispatch path (honouring ActionsEnabled, re-arming on SetAlarmState, writing the Action alarm-history item) and the step-policy execution it triggers; also whichever call in the scenario does not settle.
Traces: the failing check below.

## Evidence
Error: Check timed out after 60.0s — no verdict. Expected while muted: no new scaling activity over a 30 s hold, DescribeAlarmHistory(HistoryItemType='Action') == [], desiredCount [1]. Expected after EnableAlarmActions + re-arm: activities' Descriptions == ['Setting desired count to 0.'], desiredCount [0], and alarm-history HistorySummary == ['Successfully executed action <policyARN>'].

## Steps to Reproduce
Replay check application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled: create the ECS service with desiredCount 1, register ecs:service:DesiredCount, put a scale-in StepScaling policy, PutMetricAlarm with ActionsEnabled=False and AlarmActions=[policyARN], publish a breaching datapoint, hold; then EnableAlarmActions, SetAlarmState OK, breach again and poll activities, desiredCount and DescribeAlarmHistory.
