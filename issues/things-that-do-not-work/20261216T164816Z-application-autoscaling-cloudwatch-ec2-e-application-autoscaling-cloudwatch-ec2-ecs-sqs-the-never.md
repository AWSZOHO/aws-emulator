Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ec2__ecs__sqs.step-scaling-never-fed-alarm-stays-insufficient-while-fed-twin-scales
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 1e6403c2010f417837fa8b1ea9a49cfb11221d58

# application-autoscaling__cloudwatch__ec2__ecs__sqs: the never-fed-alarm vs fed-twin step-scaling differential reaches no verdict — the scenario never converges inside its 600s budget

> _Note: this issue was identified against the code base at commit `1e6403c2010f417837fa8b1ea9a49cfb11221d58`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
1 net-new root cause in the alarm-driven execution of Application Auto Scaling StepScaling policies on an ECS scalable target (ecs:service:DesiredCount): the differential between an alarm whose metric is never fed (which must stay INSUFFICIENT_DATA and scale nothing) and a twin alarm on a fed series (which must scale), including the repair leg where the SAME alarm is repointed at the fed series and must then scale, never converges — the check process is killed at its 600 s wall budget with no verdict.

Cause 1 of 1: the alarm -> step-policy -> ECS desiredCount chain does not settle for this differential within the budget; at least one of the check's bounded polls (the control alarm reaching ALARM, desiredCount rising from the control policy, or — after the subject alarm is repointed at the fed series with a second PutMetricAlarm — desiredCount rising again and a scaling activity naming the repaired alarm) runs to its own deadline instead of converging.
  AWS:      Smithy (com.amazonaws.applicationautoscaling#PutScalingPolicy): PolicyType=StepScaling returns PolicyARN plus Alarms, and that PolicyARN is what a CloudWatch alarm's AlarmActions names; DescribeScalingActivities returns ScalingActivities whose @required Cause "describes what caused the scaling activity to happen" (so it names the alarm and the policy that acted). CloudWatch's alarm documentation (https://docs.aws.amazon.com/AmazonCloudWatch/latest/monitoring/AlarmThatSendsEmail.html) gives the other half: with TreatMissingData=missing and no datapoint ever published, an alarm stays INSUFFICIENT_DATA, records no StateUpdate and invokes no action; an alarm UPDATED by a subsequent PutMetricAlarm to point at a fed series is re-evaluated and then does invoke its action. Recorded behavior: on real AWS the whole three-leg sequence (control scales, hold proves the unfed alarm inert, repair scales) completes inside the check's 600 s budget.
  Emulator: the check process outlives its 600 s budget and is killed ("the check timed out: its process outlived its 600s budget and was killed"), so no assertion in it is ever reached. Hypothesis: the repair leg is the non-converging one — an alarm MUTATED in place by a second PutMetricAlarm (same AlarmName, new Dimensions, same AlarmActions) is not re-evaluated against the series it now points at, so it never transitions to ALARM / never invokes the subject policy, and both the desiredCount poll and the "activity naming the repaired alarm" poll run to their deadlines.
  Why:      a client cannot distinguish an alarm that is inert because its metric has no data from one that is inert because the emulator never wires alarm state to the scaling policy, and an alarm repaired by repointing it at a live series silently never scales again. Autoscaling that is reconfigured in place (the normal remediation for a mis-dimensioned alarm) stays dead.
  Emulator-side note: nothing here is runner-attributable — no missing tool, no TLS/name-resolution failure, no assertion on an account-specific or per-run value.
  Fix:      the alarm-driven step-scaling execution path in this service's state (the component that consumes alarm state and appends capacity changes/scaling activities) together with the alarm-update path that must re-evaluate a mutated alarm against its new metric/dimensions before deciding whether to invoke its AlarmActions.
  Traces:   failing check application-autoscaling__cloudwatch__ec2__ecs__sqs.step-scaling-never-fed-alarm-stays-insufficient-while-fed-twin-scales.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 1259/1343 passed, 58 mismatched, 26 errored, bootstrap_signal false.

Service heading `### application-autoscaling__cloudwatch__ec2__ecs__sqs`: 1/2 (50%), 1 failed. The check below is NOT marked ALREADY FILED and NOT marked OWNED by any open issue.

[mismatch] application-autoscaling__cloudwatch__ec2__ecs__sqs.step-scaling-never-fed-alarm-stays-insufficient-while-fed-twin-scales
  Error: the check timed out: its process outlived its 600s budget and was killed

Expected (AWS): within the 600 s budget the check reaches a verdict after observing — (a) the control alarm on the fed Driver dimension going to ALARM and its +1 policy moving desiredCount 1 -> 2; (b) for a 60 s hold, the subject alarm on the never-published Driver dimension staying INSUFFICIENT_DATA, desiredCount staying 2, no StateUpdate history for it, no scaling activity naming it, and ListMetrics listing no series for that dimension; (c) after the subject alarm is repointed at the fed dimension by a second PutMetricAlarm, that same alarm going to ALARM and its +2 policy moving desiredCount above 2, with a scaling activity whose Cause names the repaired alarm and its policy.
Actual: the process is killed at the 600 s budget before any assertion fires. Alarm/policy/cluster/service names and the concrete desiredCount readings are per-run values, not part of the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create an ECS Fargate cluster and service with desiredCount 1; wait until ECS reports desiredCount 1.
3. RegisterScalableTarget ServiceNamespace=ecs, ScalableDimension=ecs:service:DesiredCount, MinCapacity=1, MaxCapacity=6.
4. PutScalingPolicy twice: a control StepScaling policy (+1, Cooldown=3600) and a subject StepScaling policy (+2, Cooldown=0); keep both PolicyARNs.
5. PutMetricAlarm twice on the same namespace/metric with Period=10, EvaluationPeriods=1, DatapointsToAlarm=1, ComparisonOperator=GreaterThanThreshold, Threshold=50, TreatMissingData=missing: the control alarm on Dimensions=[{Driver: <fed>}] with AlarmActions=[control ARN], the subject alarm on Dimensions=[{Driver: <never-published>}] with AlarmActions=[subject ARN].
6. PutMetricData a breaching value (75) on the fed dimension until the control alarm reads ALARM, then poll DescribeServices until desiredCount becomes 2.
7. For 60 s keep publishing on the fed dimension and assert each round that the subject alarm reads INSUFFICIENT_DATA, desiredCount stays 2, DescribeAlarmHistory(StateUpdate) for the subject alarm is empty, DescribeScalingActivities names it in no Cause, and ListMetrics for the never-published dimension is empty.
8. Repair: PutMetricAlarm the SAME subject alarm name with Dimensions=[{Driver: <fed>}] and the same AlarmActions, publish the breaching value until it reads ALARM, and poll for desiredCount above 2 and for a scaling activity whose Cause names it. Observed: the run never gets this far — the process exhausts its 600 s budget and is killed with no verdict.
