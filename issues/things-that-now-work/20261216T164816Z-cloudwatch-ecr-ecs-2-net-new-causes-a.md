Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr__ecs.ecr-ecs-fargate-task-runs cloudwatch__ecr__ecs.ecs-service-stabilizes-and-logs-to-cloudwatch cloudwatch__ecr__ecs.cloudwatch-alarm-on-ecs-service-running-task-count cloudwatch__ecr__ecs.ecs-cluster-container-insights-metrics-visible-in-cloudwatch cloudwatch__ecr__ecs.ecs-metrics-absent-without-container-insights-enabled cloudwatch__ecr__ecs.ecs-service-cpu-utilization-published-to-cloudwatch cloudwatch__ecr__ecs.ecs-service-memory-utilization-published-to-cloudwatch
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 1e6403c2010f417837fa8b1ea9a49cfb11221d58

# cloudwatch__ecr__ecs: 2 net-new causes — a Fargate RunTask task never settles to RUNNING, and an ECS/ContainerInsights RunningTaskCount alarm never follows a service's real task count, so both checks are killed at their budgets

> _Note: this issue was identified against the code base at commit `1e6403c2010f417837fa8b1ea9a49cfb11221d58`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
2 net-new root causes in the ECS Fargate task lifecycle and the Container Insights metrics it must feed, reproduced by 2 failing behavioral checks under this heading. Neither check reaches a verdict: both processes are killed at their wall budgets. Both causes must be closed before this issue is submitted.

Cause 1 of 2: a Fargate task started with RunTask on a public image never settles to lastStatus RUNNING inside the check's budget, so the ECR+ECS task-run scenario reaches no verdict.
  AWS:      Smithy (com.amazonaws.ecs#RunTask): returns tasks/failures; a task that is accepted appears in `tasks`, and DescribeTasks (readonly) reports its `lastStatus` progressing PROVISIONING -> PENDING -> RUNNING for a FARGATE launch with an awsvpc networkConfiguration, or STOPPED with a `stoppedReason` if placement/pull fails. A task that is neither going to run nor stopped is not a state AWS leaves a caller in. Recorded behavior: on real AWS this check reaches a verdict inside its budget.
  Emulator: "the check timed out: its process outlived its 60s budget and was killed" — the check's DescribeTasks poll (which accepts RUNNING or STOPPED as terminal) never sees either, so no assertion fires and no stoppedReason is ever produced to explain it.
  Why:      a client cannot run a container at all: RunTask appears to succeed but the task never becomes RUNNING and never fails with a reason, so every wait-for-running workflow hangs instead of succeeding or erroring. This is the primitive every ECS data-plane workflow builds on.
  Fix:      the ECS task lifecycle in this service's state (the component that advances a task's lastStatus after RunTask and stamps stoppedReason on failure), not the RunTask or DescribeTasks serializers.
  Traces:   failing check cloudwatch__ecr__ecs.ecr-ecs-fargate-task-runs. Related open issues on neighbouring headings, none of which carries this check's replay key: 20261104T062603Z-ecs-containers-never-execute-no-in-container-behaviour.md, 20261207T081619Z-ecs-a-service-whose-capacity-provider-strategy-can.md.

Cause 2 of 2: an alarm on ECS/ContainerInsights RunningTaskCount, created before the metric has data on a containerInsights=enabled cluster, never follows the service's real running task count, so the alarm-on-task-count scenario reaches no verdict.
  AWS:      Smithy (com.amazonaws.cloudwatch#PutMetricAlarm/DescribeAlarms/DescribeAlarmHistory) plus AWS's Container Insights metric reference (https://docs.aws.amazon.com/AmazonCloudWatch/latest/monitoring/Container-Insights-metrics-ECS.html): on a cluster with containerInsights enabled, ECS publishes RunningTaskCount in the ECS/ContainerInsights namespace dimensioned by ServiceName+ClusterName at 1-minute resolution. An alarm with Statistic=Maximum, Period=60, EvaluationPeriods=1, Threshold=1, ComparisonOperator=LessThanThreshold and TreatMissingData=breaching therefore starts in ALARM and must transition to OK once the service actually runs one task, recording that transition as a StateUpdate history item whose HistorySummary names the move into OK.
  Emulator: "the check timed out: its process outlived its 600s budget and was killed" — the check is killed with no assertion fired, so neither the service's tasks reaching runningCount 1 nor the alarm reaching OK is ever observed, and no alarm-history StateUpdate for the transition is produced.
  Why:      a client cannot alarm on how many tasks its ECS service is actually running: a Container-Insights alarm created ahead of the data stays wherever it started and never reflects reality, so capacity and availability alarming built on ECS/ContainerInsights is silently dead.
  Fix:      the ECS Container Insights metric publication path (the state that emits ECS/ContainerInsights RunningTaskCount for a service on an insights-enabled cluster) and the CloudWatch alarm evaluation that must re-evaluate an alarm when the first datapoint for its series arrives and append the StateUpdate history item.
  Traces:   failing check cloudwatch__ecr__ecs.cloudwatch-alarm-on-ecs-service-running-task-count.

Emulator-side note for both causes: nothing runner-attributable is involved — no missing tool, no TLS/name-resolution failure of the runner, and no assertion on an account-specific or live-only value.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 1259/1343 passed, 58 mismatched, 26 errored, bootstrap_signal false.

Service heading `### cloudwatch__ecr__ecs`: 11/27 (41%), 11 failed (5 unloadable). Four of the listed failures are OWNED by open issues; the two below are NOT marked ALREADY FILED and NOT marked OWNED.

Cause 1 —
[mismatch] cloudwatch__ecr__ecs.ecr-ecs-fargate-task-runs
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected (AWS): after CreateRepository/CreateCluster/RegisterTaskDefinition(FARGATE, awsvpc) and RunTask with an awsvpcConfiguration, DescribeTasks reports lastStatus RUNNING (or STOPPED with a stoppedReason explaining the failure) and the check reaches a verdict.
  Actual: no verdict — the poll that accepts lastStatus in (RUNNING, STOPPED) never converges and the process is killed at its budget. Task ARNs, repository/cluster names and the family are per-run values and are not part of the requirement.

Cause 2 —
[mismatch] cloudwatch__ecr__ecs.cloudwatch-alarm-on-ecs-service-running-task-count
  Error: the check timed out: its process outlived its 600s budget and was killed
  Expected (AWS): with an ECS/ContainerInsights RunningTaskCount alarm (Statistic=Maximum, Period=60, EvaluationPeriods=1, Threshold=1, ComparisonOperator=LessThanThreshold, TreatMissingData=breaching, Dimensions ServiceName+ClusterName) created BEFORE the service exists, the service's one task becomes RUNNING, the metric is published, DescribeAlarms reports StateValue 'OK', and DescribeAlarmHistory(HistoryItemType='StateUpdate') contains at least one item whose HistorySummary records the transition into OK.
  Actual: no verdict — the process is killed at its 600 s budget with neither the running task nor the OK state observed. Alarm, cluster and service names are per-run values.

## Steps to Reproduce
Cause 1:
1. Boot the emulator from this checkout.
2. CreateRepository (ECR), CreateCluster (ECS), RegisterTaskDefinition with requiresCompatibilities=[FARGATE], networkMode=awsvpc, cpu=256, memory=512 and a public busybox image.
3. RunTask with launchType=FARGATE and awsvpcConfiguration {subnets, securityGroups, assignPublicIp=ENABLED}; take the taskArn from `tasks`.
4. Poll DescribeTasks for that task. Expected: lastStatus reaches RUNNING (or STOPPED with a stoppedReason). Observed: neither; the check is killed at its 60 s budget.

Cause 2:
1. CreateCluster with settings=[{name: containerInsights, value: enabled}].
2. PutMetricAlarm Namespace=ECS/ContainerInsights, MetricName=RunningTaskCount, Dimensions=[{ServiceName: <name to be created>}, {ClusterName: <cluster>}], Statistic=Maximum, Period=60, EvaluationPeriods=1, Threshold=1, ComparisonOperator=LessThanThreshold, TreatMissingData=breaching — i.e. before any datapoint exists.
3. RegisterTaskDefinition (FARGATE/awsvpc, a long-running command) and CreateService with that exact service name and desiredCount=1.
4. Poll DescribeTasks/DescribeServices until one task is RUNNING, then poll DescribeAlarms for StateValue. Expected: 'OK'. Then DescribeAlarmHistory(HistoryItemType='StateUpdate') must contain the transition into OK. Observed: the check is killed at its 600 s budget before either is observed.
