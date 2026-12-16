Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: application-autoscaling__ecs.step-scaling-cooldown-nets-the-prior-step-then-adds-the-whole-step-after-it application-autoscaling__ecs.step-scaling-exact-bound-picks-the-step-farther-from-the-threshold-on-both-sides application-autoscaling__ecs.step-scaling-percent-change-with-min-adjustment-magnitude
Issue-Finder-Service: com.amazonaws.applicationautoscaling#AnyScaleFrontendService
Issue-Trace-Services: com.amazonaws.applicationautoscaling#AnyScaleFrontendService com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 658e182e3126e10a1e0cbbf9630ec7cc642d4d0d

# application-autoscaling__ecs: the step-scaling cooldown netting scenario (in-window step adds only the difference, post-window step adds the whole adjustment) reaches no verdict inside its budget

> _Note: this issue was identified against the code base at commit `658e182e3126e10a1e0cbbf9630ec7cc642d4d0d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutScalingPolicy

## Description
1 net-new root cause in the Cooldown arithmetic of an Application Auto Scaling StepScaling policy on an ECS scalable target (ecs:service:DesiredCount).

Cause 1 of 1: a more aggressive step that fires INSIDE a step policy's Cooldown must add only the DIFFERENCE over what the preceding activity already added, and the same breach after the window must add the whole adjustment; against the emulator the scenario never reaches a verdict and the check is killed at its 600 s wall budget.
  AWS:      Smithy (com.amazonaws.applicationautoscaling#PutScalingPolicy): StepScalingPolicyConfiguration carries AdjustmentType=ChangeInCapacity, MetricAggregationType, Cooldown and a StepAdjustments list bounded by MetricIntervalLowerBound/MetricIntervalUpperBound; DescribeScalingPolicies echoes the stored Cooldown; DescribeScalingActivities returns activities with StartTime/EndTime and Description "Setting desired count to <N>." (the sentence is fixed, N comes from the capacity the engine set). AWS's step-scaling documentation (https://docs.aws.amazon.com/autoscaling/application/userguide/step-scaling-policy-overview.html) states the rule: during a scale-out cooldown, a step adjustment larger than the one already applied is honoured for the DIFFERENCE only, and the cooldown runs from the END of the preceding activity — so Cooldown is neither ignored nor a hard block. Recorded behavior: on real AWS the three legs (small step inside the low interval, a bigger step inside the cooldown, the same bigger step after the window) all complete inside the check's 600 s budget.
  Emulator: the check process outlives its 600 s budget and is killed ("the check timed out: its process outlived its 600s budget and was killed"). No assertion fires, so one of its bounded polls — the alarm transitioning to ALARM/OK on each leg, desiredCount moving off the previous value on leg 1, the first activity acquiring an EndTime, the in-window movement, or the post-window movement — ran to its own deadline. Hypothesis: the in-window step adjustment is treated as a hard block (desiredCount frozen for the whole Cooldown) rather than netted, so leg 2's poll for a movement inside the window never converges and the run exhausts its budget.
  Why:      a client sizing a service with graduated StepAdjustments gets neither of the two documented behaviours: a worsening breach inside the cooldown is not escalated to the bigger step's capacity, and the client cannot tell a netted move from a suppressed one. Capacity lags demand for the whole cooldown and nothing in DescribeScalingActivities explains it.
  Fix:      the step-scaling execution path in this service's state — specifically the cooldown arithmetic that computes how much of a selected StepAdjustment is still owed given what the preceding activity (measured from its EndTime) already added — not the describe handlers.
  Related: a previously resolved issue claimed this behaviour (20261111T010150Z-application-autoscaling-ecs-step-scaling-action-inside-the-cooldown-never-nets.md); it is marked fixed and does not cover this recurrence, and this failure is a non-terminating scenario rather than a refusal.
  Traces:   failing check application-autoscaling__ecs.step-scaling-cooldown-nets-the-prior-step-then-adds-the-whole-step-after-it.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 138/150 passed, 12 mismatched, 0 errored, 0 skipped, bootstrap_signal false.

Service heading `### application-autoscaling__ecs`: 14/18 (78%), 4 failed (the other listed failures there are OWNED by an open issue and are not part of this one).

[mismatch] application-autoscaling__ecs.step-scaling-cooldown-nets-the-prior-step-then-adds-the-whole-step-after-it
  Error: the check timed out: its process outlived its 600s budget and was killed

Expected (AWS): the scenario completes inside its budget with a verdict, having observed (a) leg 1: a breach inside the lower step interval taking desiredCount START -> START+SMALL_STEP with an activity Description "Setting desired count to <START+SMALL_STEP>." and an EndTime that starts the cooldown; (b) leg 2: a breach above the step boundary INSIDE that window taking desiredCount to START+BIG_STEP — the already-added small step counts toward the bigger adjustment, so ignoring the cooldown (first+BIG_STEP) and hard-blocking it (unchanged) are both wrong; (c) leg 3: the same breach after the window adding the WHOLE adjustment (second+BIG_STEP), with the newest activity's StartTime at or after the window close.
Actual: the process is killed at the 600 s budget before any assertion fires, so none of the three legs is graded and no netted in-window movement was observed.

The cluster/service names, alarm and policy names and the absolute timestamps are per-run values; the requirement is the netting arithmetic itself (in-window = difference only, post-window = whole adjustment, window measured from the previous activity's EndTime).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Create an ECS Fargate cluster and a service with desiredCount 4; wait until ECS reports desiredCount 4.
3. RegisterScalableTarget ServiceNamespace=ecs, ResourceId=service/<cluster>/<service>, ScalableDimension=ecs:service:DesiredCount, MinCapacity=1, MaxCapacity=20.
4. PutScalingPolicy PolicyType=StepScaling, AdjustmentType=ChangeInCapacity, MetricAggregationType=Maximum, Cooldown=180, StepAdjustments=[{MetricIntervalLowerBound: 0.0, MetricIntervalUpperBound: 20.0, ScalingAdjustment: 2}, {MetricIntervalLowerBound: 20.0, ScalingAdjustment: 3}]; confirm DescribeScalingPolicies echoes Cooldown=180.
5. PutMetricAlarm on a high-resolution custom metric (Period=10, EvaluationPeriods=1, DatapointsToAlarm=1, GreaterThanThreshold, Threshold=50) with AlarmActions=[that PolicyARN].
6. Leg 1: publish 55 until the alarm is ALARM; poll until desiredCount becomes 6 and DescribeScalingActivities shows 'Setting desired count to 6.' with an EndTime.
7. Leg 2: publish 10 until the alarm returns to OK, then publish 80 (above the 20.0 step boundary) until it is ALARM again, still well inside EndTime+180 s. Expected (AWS): desiredCount becomes 7 — the +2 already applied nets against the +3 step. Observed: the run never converges and is killed at the 600 s budget.
8. (Unreached) Leg 3: after the window closes, drive the same breach again; desiredCount must become 10 and the newest activity's StartTime must be at or after the window close.
