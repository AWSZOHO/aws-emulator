Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ec2__ecs__elbv2.step-scaling-continuing-alarm-adds-nothing-until-the-cooldown-ends application-autoscaling__cloudwatch__ec2__ecs__elbv2.step-scaling-suspended-scale-in-holds-while-scale-out-still-fires
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 1e6403c2010f417837fa8b1ea9a49cfb11221d58

# application-autoscaling__cloudwatch__ec2__ecs__elbv2: a step policy driven by an alarm that STAYS in ALARM never adds the next step after its cooldown, so the continuing-alarm check reaches no verdict inside its budget

> _Note: this issue was identified against the code base at commit `1e6403c2010f417837fa8b1ea9a49cfb11221d58`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
1 net-new root cause in the alarm-driven execution of an Application Auto Scaling StepScaling policy on an ECS scalable target (ecs:service:DesiredCount): a CloudWatch alarm that remains in ALARM across a policy's cooldown never produces the SECOND capacity movement once that cooldown has elapsed, so the check burns its whole 600 s wall budget in bounded polls and is killed with no verdict.

Cause 1 of 1: a sustained ALARM re-invokes the step policy for the whole cooldown and must add exactly one more step once the cooldown measured from the first activity's EndTime has elapsed; against the emulator that second movement never arrives inside the check's budget.
  AWS:      Smithy (com.amazonaws.applicationautoscaling#PutScalingPolicy): PolicyType=StepScaling with StepScalingPolicyConfiguration{AdjustmentType=ChangeInCapacity, MetricAggregationType, Cooldown, StepAdjustments}; the response carries PolicyARN and Alarms, and that PolicyARN is what the alarm's AlarmActions names. DescribeScalingActivities returns ScalingActivities whose StartTime/EndTime bound each movement. AWS's step-scaling documentation (https://docs.aws.amazon.com/autoscaling/application/userguide/step-scaling-policy-overview.html) states the rule the check encodes: while an alarm stays in ALARM the policy keeps being invoked, those invocations add nothing while the cooldown is in effect, and the cooldown runs from the END of the preceding scaling activity — after which the same continuing alarm applies the next step adjustment. Recorded behavior: on real AWS the full sequence (alarm -> first activity -> 120 s cooldown -> second activity) completes inside the check's 600 s budget.
  Emulator: the check process outlives its 600 s budget and is killed ("the check timed out: its process outlived its 600s budget and was killed") — no assertion is reached, so one of its bounded polls (the alarm reaching ALARM, desiredCount rising above the start count, the first activity acquiring an EndTime, or the continuing alarm adding the next step after the cooldown) ran to its own deadline instead of converging. Hypothesis: the emulator applies a step policy only on an alarm's TRANSITION into ALARM, so an alarm that never leaves ALARM is never re-evaluated against the policy and the post-cooldown movement never happens; the emulator additionally stamps a fulfilled activity's EndTime equal to its StartTime (open issue 20261214T090036Z-application-autoscaling-ecs-2-net-new-causes-an--r3.md, Cause 2), which shifts the cooldown window a client derives but does not by itself explain a non-terminating poll.
  Why:      a client that relies on sustained-breach step scaling (the normal production shape: an alarm sits in ALARM while load persists) sees capacity move once and then stop forever. Autoscaling stalls at the first step, the service is left under-provisioned, and nothing in DescribeScalingActivities explains why.
  Emulator-side note: no part of this failure is runner-attributable — no tool is missing, no TLS/DNS failure is reported, and no assertion on an account-specific or per-run value is involved; the check is simply never served a converging answer.
  Fix:      the alarm-driven step-scaling execution path of this service's state (the component that consumes alarm state and appends capacity changes / scaling activities), not the reporting handlers: a policy whose alarm is CURRENTLY in ALARM must be re-invoked while the alarm stays there, suppressed while the cooldown measured from the previous activity's EndTime is in effect, and must apply the next StepAdjustment once that window has passed.
  Traces:   failing check application-autoscaling__cloudwatch__ec2__ecs__elbv2.step-scaling-continuing-alarm-adds-nothing-until-the-cooldown-ends.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 1259/1343 passed, 58 mismatched, 26 errored, bootstrap_signal false.

Service heading `### application-autoscaling__cloudwatch__ec2__ecs__elbv2`: 0/2 (0%), 2 failed. The check below is NOT marked ALREADY FILED and NOT marked OWNED by any open issue.

[mismatch] application-autoscaling__cloudwatch__ec2__ecs__elbv2.step-scaling-continuing-alarm-adds-nothing-until-the-cooldown-ends
  Error: the check timed out: its process outlived its 600s budget and was killed

Expected (AWS): the check completes inside its 600 s budget with a verdict, having observed (a) the alarm in ALARM on a sustained breach, (b) desiredCount moving START -> START+STEP, (c) that activity acquiring an EndTime, (d) no movement of desiredCount inside EndTime + Cooldown, and (e) one further step applied by the SAME still-in-ALARM alarm after that window, with a scaling activity whose StartTime is at or after it and whose Cause names the alarm and the policy.
Actual: the process is killed at the 600 s budget before any of the check's own assertions fire, i.e. at least one of its bounded polls never converged. The concrete alarm name, policy name, cluster/service names and desiredCount values are per-run and are not part of the requirement; the requirement is that a continuing ALARM yields exactly one further step adjustment after the cooldown elapses.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create an ECS Fargate cluster and a service with desiredCount 1; wait until ECS reports desiredCount 1.
3. RegisterScalableTarget ServiceNamespace=ecs, ResourceId=service/<cluster>/<service>, ScalableDimension=ecs:service:DesiredCount, MinCapacity=1, MaxCapacity=3.
4. PutScalingPolicy PolicyType=StepScaling with AdjustmentType=ChangeInCapacity, MetricAggregationType=Maximum, Cooldown=120 and one StepAdjustment {MetricIntervalLowerBound: 0.0, ScalingAdjustment: 1}; keep its PolicyARN.
5. PutMetricAlarm on a high-resolution custom metric (Period=10, EvaluationPeriods=1, DatapointsToAlarm=1, ComparisonOperator=GreaterThanThreshold, Threshold=50) with AlarmActions=[that PolicyARN].
6. PutMetricData a breaching value (75) every few seconds and KEEP publishing for the rest of the run, so the alarm never leaves ALARM.
7. Poll ECS DescribeServices until desiredCount rises to 2, then DescribeScalingActivities until the activity 'Setting desired count to 2.' carries an EndTime.
8. Keep publishing and keep polling desiredCount. Expected (AWS): it stays 2 until EndTime + 120 s and then becomes 3, with a second activity whose Cause names the alarm and the policy. Observed: no second movement arrives; the check exhausts its 600 s budget and is killed with no verdict.
