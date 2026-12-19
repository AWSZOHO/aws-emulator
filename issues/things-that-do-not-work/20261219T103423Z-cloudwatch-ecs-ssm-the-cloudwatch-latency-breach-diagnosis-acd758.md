Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#13|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: d19dad91d5dd56cb70c0395bf55107b93f63d1ca

# cloudwatch__ecs__ssm: the CloudWatch latency-breach diagnosis lifecycle again reaches no verdict — the whole 60 s budget is spent with nothing graded

> _Note: this issue was identified against the code base at commit `d19dad91d5dd56cb70c0395bf55107b93f63d1ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeServices

## Description
Cause 1 of 1: the deploy→seed→reset→diagnose→quiesce→destroy latency-breach lifecycle never reaches any of its graded phases — the scenario is killed at the replay budget with no phase verdict, so none of the alarm configuration, metric series or diagnosis behavior it measures is observable.

AWS:      recorded behavior only (the lifecycle spans CloudFormation, ECS, CloudWatch and SSM; no single Smithy member constrains it). The recording shows every phase settling: the CFN estate reaches CREATE_COMPLETE and publishes its five outputs; DescribeAlarms reports the deployed p90 alarm echoing its declared configuration (ExtendedStatistic p90, MetricName Time, Period 30, EvaluationPeriods 3, ComparisonOperator GreaterThanThreshold, TreatMissingData notBreaching, Unit Milliseconds); DescribeServices reports the service at runningCount 1 of desiredCount 1 and the container's log streams appear under the declared prefix; PutMetricData backfills are read back by GetMetricStatistics at their written sample counts; the live alarmed series crosses the threshold when the SSM latency-mode flag is 'degraded' and falls back under it when it is 'healthy'; UpdateService to desiredCount 0 drains to zero running tasks; and DeleteStack reaches DELETE_COMPLETE, after which DescribeStackResources answers ValidationError 'Stack with id <stack> does not exist' (fixed text with the stack name from the request).

Emulator: replay reports 'Error: Check timed out after 60.0s' — the process is killed with no phase graded, so nothing in the sequence above is served. The scenario's own first graded waits are `_poll(..., timeout_s=300, description='the ECS service running its desired task')` and `_poll(..., timeout_s=180, description="the container's first log stream")`, preceded by the stack-create poll; at least one of those never converges, and the suite's budget expires before any verdict is recorded. Hypothesis (not stated by the model or the recording): the lifecycle stalls on the ECS service never reaching runningCount 1 or on the deployed estate never reaching CREATE_COMPLETE, the same class of non-convergence this sweep's other ECS data-plane headings show. Open issues 20261219T084254Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnosis-d5741c.md and 20261216T215252Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnosis.md describe this same scenario but do not carry this check's current replay key (the suite marked it neither OWNED nor ALREADY FILED); a triager may merge this with them.

Why:     a client cannot run an observability workflow end to end against this emulator: the estate it deploys never becomes live enough to publish or read the metric series the diagnosis depends on, so every downstream read (alarm configuration echo, GetMetricStatistics windows, the SSM flag that explains the breach) is unreachable and the workflow hangs instead of answering.

Fix:     whichever stage of the lifecycle fails to settle, in order of the scenario's waits — the CloudFormation apply of the estate, then the ECS service's task placement and runningCount bookkeeping, then the container's log-stream creation; the metric and SSM reads after them cannot be graded until one of those converges.

Traces:  failing check cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle (verdict mismatch, 'Check timed out after 60.0s').

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 875/1109 passed, 172 mismatched, 62 errored, bootstrap_signal false. Service heading `### cloudwatch__ecs__ssm`: 2/3 (67%), 1 failed; this check carries no OWNED / ALREADY FILED marker.

[mismatch] cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
  Expected (AWS): all six phases reach a verdict — deploy (stack CREATE_COMPLETE, five outputs, the p90 alarm echoing ExtendedStatistic p90 / Period 30 / EvaluationPeriods 3 / GreaterThanThreshold / notBreaching / Milliseconds, the SSM flags reading ('healthy','true')), setup, pre_invoke, solve, quiesce (drain to 0 running tasks) and destroy (DELETE_COMPLETE, then ValidationError 'Stack with id <stack> does not exist').
  Actual (emulator): 'Error: Check timed out after 60.0s' — the process is killed before any phase is graded; the journal registered to print on cleanup records no completed phase.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateStack with the lifecycle's estate template (ECS cluster/service with a latency publisher, a CloudWatch p90 metric alarm on MetricName Time with Period 30 / EvaluationPeriods 3, a backfill Lambda and two SSM parameters) and poll DescribeStacks for CREATE_COMPLETE.
3. DescribeAlarms the stack's ServiceLatencyAlarmName and compare it with the declared configuration.
4. Poll DescribeServices for the stack's cluster/service until runningCount >= desiredCount > 0, then DescribeLogStreams the task log group for the container's first stream.
5. PutMetricData the backfill windows, read them back with GetMetricStatistics, flip the SSM latency-mode flag to 'degraded' and poll the alarmed series over the threshold.
6. UpdateService desiredCount 0, drain, then DeleteStack and confirm DescribeStackResources answers ValidationError 'Stack with id <stack> does not exist'. Observed: the run never gets past its early waits — the whole budget is consumed and the scenario is killed with no phase verdict.
