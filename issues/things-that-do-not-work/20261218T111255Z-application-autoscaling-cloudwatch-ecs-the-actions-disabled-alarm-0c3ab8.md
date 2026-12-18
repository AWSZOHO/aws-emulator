Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled
Issue-Key: application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled|_wait_for#16|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 25208730feb4a9edc212952d5e0098fe67f1a24d

# application-autoscaling__cloudwatch__ecs: the actions-disabled alarm / EnableAlarmActions step-scaling scenario reaches no verdict — the check is killed at its 60s budget

> _Note: this issue was identified against the code base at commit `25208730feb4a9edc212952d5e0098fe67f1a24d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EnableAlarmActions

## Description
Cause 1 of 1: an alarm created with ActionsEnabled=false and later enabled with EnableAlarmActions never drives its Application Auto Scaling step policy to any observable outcome — the scenario produces no verdict inside its budget.

AWS:      recorded behavior only (no model constraint covers the sequencing; CloudWatch documents the gate at API_DisableAlarmActions and the alarm-actions guide, which the check cites). While ActionsEnabled=false the alarm still evaluates and transitions to ALARM but runs no action: DescribeScalingActivities for the scalable target gains no new activity, DescribeAlarmHistory(HistoryItemType='Action') returns an empty list, and DescribeServices reports the service's desiredCount unchanged. After EnableAlarmActions, DescribeAlarms reports ActionsEnabled true and the next transition into ALARM executes the policy: exactly one new scaling activity whose Description is 'Setting desired count to <N>.' (fixed text 'Setting desired count to ', variable <N> the count the step adjustment lands on) reaching StatusCode 'Successful', DescribeServices reporting that same desiredCount, and exactly one Action history item whose HistorySummary is 'Successfully executed action <policy ARN>' (fixed text 'Successfully executed action ', variable part the PolicyARN returned by PutScalingPolicy).
Emulator: the replay reports 'Error: Check timed out after 60.0s' — no phase of the scenario is served. Neither the muted phase (ALARM reached with no activity, no Action history, unchanged desiredCount) nor the enabled phase (ActionsEnabled true, the single successful activity, the scaled desiredCount, the single Action history item) is ever observable. Hypothesis: the check's completion wait requires every activity added after the breach to read StatusCode 'Successful', and no activity of an `ecs:service:DesiredCount` target ever leaves 'InProgress' in this checkout, so the wait can never be satisfied.
Why:      a client cannot use ActionsEnabled / DisableAlarmActions / EnableAlarmActions to gate scaling: it has no way to confirm that a muted alarm withheld its scaling action or that enabling actions resumed it, so a scaling runbook built on that gate has no verifiable effect and a muted alarm cannot be distinguished from a broken one.
Fix:      the alarm-action dispatch path linking a CloudWatch metric alarm's ActionsEnabled state to Application Auto Scaling step-policy execution, plus the records it must write (the scaling-activity ledger's terminal status for ECS targets and the alarm's Action history item).
Traces:   failing check application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled. The suite did NOT mark this check ALREADY FILED or OWNED. The open issues 20261218T062951Z-application-autoscaling-cloudwatch-ecs-the-muted-alarm-actionsenabled-27109f.md, 20261217T130635Z-application-autoscaling-cloudwatch-ecs-the-muted-alarm-actionsenabled.md and 20261216T235215Z-application-autoscaling-cloudwatch-ecs-the-actions-disabled-alarm.md describe this same scenario but do not carry this check's current replay key; a triager may merge this filing into whichever of those is kept.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 876/1109 passed (79.0%), 171 mismatched, 62 errored, bootstrap_signal false. Service heading `### application-autoscaling__cloudwatch__ecs`: 1/2 (50%), 1 failed — the check below, carrying no ALREADY FILED / OWNED marker.

[mismatch] application-autoscaling__cloudwatch__ecs.alarm-with-actions-disabled-withholds-the-step-scaling-until-enabled
  Error: Check timed out after 60.0s
  Expected (AWS), muted phase: DescribeAlarms reaches StateValue 'ALARM'; DescribeScalingActivities gains no activity beyond those recorded before the breach; DescribeAlarmHistory(AlarmName, HistoryItemType='Action') == []; DescribeServices reports desiredCount [1].
  Expected (AWS), after EnableAlarmActions: DescribeAlarms reports ActionsEnabled [True]; one new activity with Description 'Setting desired count to 0.' and StatusCode 'Successful'; DescribeServices reports desiredCount [0]; one Action history item with HistorySummary 'Successfully executed action <policy ARN>'.
  Actual (emulator): the check never completes, so none of the above is served. Its waits are `_wait_for(lambda: _alarm_state(cw, alarm), 'the muted alarm entering ALARM', 360)` and `_wait_for(_new_activity, 'the step scaling activity after actions were enabled', 360)`, the latter predicated on `bool(new) and all(a['StatusCode'] == 'Successful' for a in new)`.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateCluster, RegisterTaskDefinition and CreateService with desiredCount 1 in a cluster with no container instances to place on.
3. RegisterScalableTarget ServiceNamespace='ecs', ResourceId='service/<cluster>/<service>', ScalableDimension='ecs:service:DesiredCount', MinCapacity 0, MaxCapacity 1.
4. PutScalingPolicy PolicyType='StepScaling' with StepAdjustments [{MetricIntervalLowerBound: 0.0, ScalingAdjustment: -1}], Cooldown 0, MetricAggregationType 'Maximum'; keep the returned PolicyARN.
5. PutMetricAlarm on the driver metric with Period 60, EvaluationPeriods 1, Threshold 1.0, ComparisonOperator GreaterThanOrEqualToThreshold, TreatMissingData 'ignore', ActionsEnabled=False and AlarmActions=[<PolicyARN>].
6. PutMetricData a breaching datapoint; poll DescribeAlarms until StateValue is ALARM; then read DescribeScalingActivities, DescribeAlarmHistory(HistoryItemType='Action') and DescribeServices — nothing must have scaled.
7. EnableAlarmActions, SetAlarmState 'OK', PutMetricData the breaching datapoint again; poll DescribeScalingActivities for one new activity reaching StatusCode 'Successful', DescribeServices for desiredCount 0, and DescribeAlarmHistory for the single 'Successfully executed action <PolicyARN>' item.
8. Observed: the sequence never completes — the check is killed at its 60 s budget with no phase graded.
