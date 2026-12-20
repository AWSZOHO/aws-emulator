Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__cloudwatch__ec2__ecs__sqs.step-scaling-never-fed-alarm-stays-insufficient-while-fed-twin-scales
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.sqs#AmazonSQS
Issue-Commit: 658e182e3126e10a1e0cbbf9630ec7cc642d4d0d

# application-autoscaling__cloudwatch__ec2__ecs__sqs: the never-fed-alarm vs fed-twin step-scaling differential reaches no verdict — the scenario never settles inside its budget

> _Note: this issue was identified against the code base at commit `658e182e3126e10a1e0cbbf9630ec7cc642d4d0d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
1 net-new root cause in the alarm-driven execution of StepScaling policies on an ECS scalable target (ecs:service:DesiredCount), exercised as a negative/positive differential between an alarm on a never-published metric series and a twin alarm on a fed series.

Cause 1 of 1: the scenario never reaches any of its assertions — the positive control (a fed series breaching and its +1 StepScaling policy taking ECS desiredCount 1 -> 2) and/or the repair leg (the same alarm repointed at the fed series applying its +2 step) never converge, so the whole differential is killed at its 600 s wall budget with nothing graded.
  AWS:      Smithy (com.amazonaws.applicationautoscaling#PutScalingPolicy): PolicyType=StepScaling with StepScalingPolicyConfiguration{AdjustmentType=ChangeInCapacity, MetricAggregationType, Cooldown, StepAdjustments}; the response's PolicyARN is what a CloudWatch alarm's AlarmActions names. DescribeScalingActivities (IncludeNotScaledActivities=true) returns ScalingActivities whose Cause names the invoking alarm and policy. AWS's alarm documentation (https://docs.aws.amazon.com/AmazonCloudWatch/latest/monitoring/AlarmThatSendsEmail.html) gives the negative half: an alarm whose metric never receives a datapoint, with TreatMissingData=missing, stays INSUFFICIENT_DATA, records no StateUpdate history and invokes no action. Recorded behavior: on real AWS the control scale-out, the held absence, and the repaired scale-out all complete inside the check's budget.
  Emulator: the check process outlives its 600 s budget and is killed ("the check timed out: its process outlived its 600s budget and was killed"). No assertion fires, so one of the bounded polls — the fed alarm reaching ALARM, desiredCount rising above the start count from the control policy, or a scaling activity naming the repaired alarm — ran to its own deadline instead of converging. Hypothesis: the alarm-driven policy execution path does not deliver a capacity movement for a breaching alarm within the check's apply window, so the positive control never establishes and the differential cannot be graded.
  Why:      a client cannot distinguish "the metric never breached" from "the service never acted": the negative half of the contract (a never-fed alarm is inert) is unverifiable because the positive half never happens, and a real workload wired exactly this way gets no scaling at all.
  Fix:      the alarm-driven step-scaling execution path in this service's state (the component that consumes CloudWatch alarm state and appends capacity changes / scaling activities to the target), plus whatever gates that movement reaching the ECS target's desiredCount — not the reporting handlers.
  Related: open issue 20261216T164816Z-application-autoscaling-cloudwatch-ec2-e-application-autoscaling-cloudwatch-ec2-ecs-sqs-the-never.md describes the same scenario; the replay report does NOT mark this check as OWNED by it or ALREADY FILED, so it is filed here and that issue is named rather than assumed to cover it.
  Traces:   failing check application-autoscaling__cloudwatch__ec2__ecs__sqs.step-scaling-never-fed-alarm-stays-insufficient-while-fed-twin-scales.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 138/150 passed, 12 mismatched, 0 errored, 0 skipped, bootstrap_signal false.

Service heading `### application-autoscaling__cloudwatch__ec2__ecs__sqs`: 1/2 (50%), 1 failed.

[mismatch] application-autoscaling__cloudwatch__ec2__ecs__sqs.step-scaling-never-fed-alarm-stays-insufficient-while-fed-twin-scales
  Error: the check timed out: its process outlived its 600s budget and was killed

Expected (AWS): the scenario completes inside its budget with a verdict, having observed (a) the control alarm on the FED series reaching ALARM and its +1 policy taking desiredCount from the start count to start+1, (b) the twin alarm on the never-published dimension holding INSUFFICIENT_DATA with no StateUpdate history, no scaling activity naming it, and no metric listed for that dimension, and (c) the SAME alarm and policy, once repointed at the fed series, delivering the +2 step with an activity whose Cause names both the alarm and the policy.
Actual: the process is killed at the 600 s budget before any assertion fires, so no part of the differential is graded.

The queue/cluster/service names, alarm and policy names and the concrete capacity numbers are per-run values, not requirements; the requirement is that a fed breaching alarm delivers its step adjustment while a never-fed alarm stays INSUFFICIENT_DATA and delivers nothing.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create an ECS Fargate cluster and a service with desiredCount 1; wait until ECS reports desiredCount 1.
3. RegisterScalableTarget ServiceNamespace=ecs, ResourceId=service/<cluster>/<service>, ScalableDimension=ecs:service:DesiredCount with MinCapacity/MaxCapacity spanning the moves below.
4. PutScalingPolicy twice (StepScaling, ChangeInCapacity): a control policy with ScalingAdjustment 1 and a long Cooldown, and a subject policy with ScalingAdjustment 2 and Cooldown 0.
5. PutMetricAlarm twice on the same high-resolution custom metric (Period=10, EvaluationPeriods=1, DatapointsToAlarm=1, GreaterThanThreshold, TreatMissingData=missing): the control alarm on a dimension that will be fed, pointing at the control PolicyARN; the subject alarm on a dimension that is NEVER published, pointing at the subject PolicyARN.
6. PutMetricData a breaching value on the FED dimension every few seconds; poll DescribeAlarms until the control alarm is ALARM and ECS DescribeServices until desiredCount becomes 2. Expected (AWS): both happen promptly. Observed: the run never gets past its bounded polls and is killed at the 600 s budget.
7. (Unreached) hold and sample: the subject alarm must stay INSUFFICIENT_DATA, desiredCount must stay 2, DescribeAlarmHistory(HistoryItemType=StateUpdate) for it must be empty, and no scaling activity may name it.
8. (Unreached) repoint the subject alarm at the fed dimension and confirm desiredCount rises again with an activity whose Cause names that alarm and the subject policy.
