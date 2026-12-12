Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#12|Timeout|return last
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 25ddfa1de29a1786f0516c92b2a1f2a4e9851c68

# cloudwatch__ecs__ssm: the CloudWatch latency-breach diagnose lifecycle AGAIN reaches no verdict — the deployed p90-alarm/latency estate never produces the state its bounded waits block on

## Resolution (cause 1 of 1 DECLINED: a per-run budget; the estate converges and every read answers)

The one cause is DECLINED, not implemented. The deployed estate converges and every read the
lifecycle blocks on answers from the state its owning service holds, driven end to end against this
checkout through the real operation of each owning service on one shared engine:

* `core/router/tests/all/cloudwatch_latency_breach_diagnose_estate.rs` deploys the estate as one
  CloudFormation stack (the task's network, its log group, the execution and task roles, the
  cluster, the Fargate publisher's revision and service, both Systems Manager flags, the backfill
  function and the `AWS::CloudWatch::Alarm` on the p90 of `Time` at Period 30, EvaluationPeriods 3,
  TreatMissingData notBreaching, Unit Milliseconds) and grades the whole six-phase trajectory —
  CREATE_COMPLETE with all eight declared outputs, `DescribeAlarms` echoing the declaration member
  for member, the service at 1/1 with the container's first `awslogs` stream under the declared
  prefix, two backfills of the same window ACCUMULATING at both storage resolutions and at every
  read period, the newest p90 window above the threshold on the `degraded` flag and under it on
  `healthy`, the hierarchy read reporting both flags, a clean drain, a stack delete whose second
  destroy is a no-op and a resource read of the deleted stack refused naming the stack. It passes in
  about 12 seconds of wall clock.
* The resolution ADDS the one leg of that trajectory nothing pinned: the read-only diagnosis —
  cloudwatch `DescribeAlarms`, cloudwatch `GetMetricStatistics`, cloudformation `DescribeStacks`,
  ecs `DescribeServices`, ssm `GetParametersByPath`, ssm `GetParameter` — answers from the deployed
  estate, and performing the whole trajectory a second time reports the same configuration, stored
  window, outputs and parameter versions, in every one of those services.

What remains is the replay's own per-run budget, which the report itself lists among the values that
"are per-run values and are not themselves requirements". The check is killed after 60 s, while the
lifecycle's own phase waits are declared at 180 s and 300 s each and the scenario's round deadline
is 600 s. The alarm the estate declares cannot be in `ALARM` sooner than its own declaration allows:
`Period` 30 × `EvaluationPeriods` 3 is 90 s of CLOSED breaching windows, and the solve phase's two
consecutive degraded minutes are 120 s — both longer than the whole budget, on AWS as much as here.
So no emulator change can move this replay key, and the remedies the report proposes (register the
stack's alarm in the CloudWatch state, run the deployed container, accumulate repeated
`PutMetricData`, drive `StateValue` from the datapoints) are each already implemented and exercised
above: changing them would make a correct answer wrong.

> _Note: this issue was identified against the code base at commit `25ddfa1de29a1786f0516c92b2a1f2a4e9851c68`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
One root cause, grounded in the single failing check the suite lists under `### cloudwatch__ecs__ssm` (2/3, 1 failed) that is marked neither ALREADY FILED nor OWNED, so no open issue carries its replay key for this run.

Related OPEN issues that do NOT carry this check's replay key and therefore do not cover it (a fixer should dedupe against them before writing new code): 20261211T155149Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnose-b22ef9.md and 20261201T180812Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnose.md both name this check in their Issue-Trace-Ids but carry `_poll#12`/`_poll#13` Timeout keys, while this run dies with no assertion reached at all; 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md and 20261104T034544Z-cloudwatch-ecs-ssm-xray-a-launched-fargate-task.md are the X-Ray siblings whose never-running-Fargate-task leg is the same suspected mechanism. The divergence is re-reported because it is still live: nothing those issues describe has made this lifecycle grade.

Cause 1 of 1: the six-phase latency-breach diagnose lifecycle (deploy, setup, pre_invoke, solve, cleanup, destroy) never reaches a graded verdict — the replay is killed on its budget while blocked on the deployed estate, and not a single phase assertion is reported.
AWS: recorded behavior only for the end-to-end timing; every read the lifecycle blocks on is modelled and answers as soon as the estate exists. Smithy (cloudwatch): DescribeAlarms -> output MetricAlarms (list), errors InvalidNextToken(400) only — an alarm that exists is returned, echoing the template's Namespace, MetricName, ExtendedStatistic, Period, EvaluationPeriods, Threshold, ComparisonOperator, TreatMissingData and Unit, with StateValue in {OK, ALARM, INSUFFICIENT_DATA}; GetMetricStatistics(Namespace, MetricName, Dimensions, StartTime, EndTime, Period>=1, Statistics/ExtendedStatistics) -> output Datapoints returns the datapoints written into the queried window, and repeated PutMetricData over one window ACCUMULATES rather than replaces. ecs DescribeServices reports runningCount == desiredCount for a service whose task is running, and the container's awslogs stream appears under the declared prefix. ssm PutParameter/GetParameter and GetParametersByPath round-trip the latency-mode and publish-dependency-metrics flags. On AWS the scenario finishes inside its own declared 600 s round deadline and grades.
Emulator: the check ends with `Error: Check timed out after 60.0s`, with no assertion reported and no phase journal emitted — the emulator never produces the state one of the bounded waits requires. Those waits, in order, are: the ECS service reaching 1/1 running; the container's first log stream under the task's declared prefix; the backfilled component samples becoming readable AND accumulating across two writes of the same window; and the live high-resolution p90 series crossing then re-crossing the alarm threshold as the SSM latency-mode flag flips. Hypothesis: the CloudFormation-deployed publisher task never actually runs, so no metric data is ever published, the alarm never transitions, and every one of those waits is unsatisfiable.
Why: a client driving exactly this diagnosis — read the deployed p90 alarm's configuration, read the component metrics behind it, read the SSM flag that drives the workload, then decompose end-to-end latency into internal versus dependency time — never gets an answer. The alarm is either absent from DescribeAlarms or never shows the datapoints it is defined over, so no latency breach can be attributed and no automation keyed on the alarm transition ever fires.
Fix: the CloudFormation AWS::CloudWatch::Alarm resource handler (register the deployed alarm in the state DescribeAlarms reads, echoing the declared configuration), the ECS task data plane (actually run the deployed service's container so its metric and log side effects exist), the CloudWatch metric store's PutMetricData accumulation and high-resolution (Period=30) handling, and the alarm evaluator that must drive StateValue from the published datapoints. All legs must land for this lifecycle to grade.
Traces: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the booted emulator (overall 749/897). Service heading `cloudwatch__ecs__ssm` 2/3 (67%), 1 failed, listed with no OWNED / ALREADY FILED marker:

### cloudwatch__ecs__ssm
#### [mismatch] cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Error: Check timed out after 60.0s      (no assertion reached, no phase of the six reported)

Expected (AWS): the lifecycle completes its six phases — the stack's eight outputs present (ClusterName, ServiceName, TaskLogGroupName, TaskDefinitionArn, QuartzLatencyModeParamName, PublishDepMetricsParamName, QuartzBackfillFunctionName, ServiceLatencyAlarmName); DescribeAlarms echoing the template's high-resolution p90 alarm (MetricName Time, ExtendedStatistic p90, Period 30, EvaluationPeriods 3, ComparisonOperator GreaterThanThreshold, TreatMissingData notBreaching, Unit Milliseconds); ecs DescribeServices at 1/1 with the container's log stream; two backfills ACCUMULATING their PutMetricData samples over the overlapping window; the live series crossing the threshold while the SSM latency-mode flag reads 'degraded' and dropping back on 'healthy'; the read-only trajectory firing exactly cloudwatch DescribeAlarms, cloudwatch GetMetricStatistics, cloudformation DescribeStacks, ecs DescribeServices, ssm GetParametersByPath, ssm GetParameter; then a clean drain and a stack delete whose second destroy is a no-op.

Actual (emulator): the replay is killed on its budget with no verdict. The 60 s budget, the minted `sim2real-flint-*` names, the namespaces and the threshold value are per-run values and are not themselves requirements; the requirement is that each read the lifecycle makes answers with the state AWS would have, so the replay reaches a verdict instead of exhausting its budget. The sibling check cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-alarm-firing-lifecycle passes in this run, so the stall is specific to this deployed alarm/latency estate.

## Steps to Reproduce
1. Clone the repo and replay the behavioral suite; check cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle reproduces it.
2. Deploy the lifecycle's CloudFormation estate (ECS cluster + Fargate publisher service, SSM latency-mode and publish-dependency-metrics parameters, a backfill function, and an AWS::CloudWatch::Alarm on the p90 of the service's Time metric with Period=30, EvaluationPeriods=3, TreatMissingData=notBreaching, Unit=Milliseconds) and wait for CREATE_COMPLETE.
3. cloudwatch DescribeAlarms on the stack's ServiceLatencyAlarmName output and compare Namespace / MetricName / ExtendedStatistic / Period / EvaluationPeriods / Threshold / ComparisonOperator / TreatMissingData / Unit with the template's declaration.
4. Poll ecs DescribeServices until runningCount == desiredCount == 1, then poll the task log group for the container's first stream under its declared prefix.
5. Backfill component samples with PutMetricData over a window, poll GetMetricStatistics SampleCount until readable, then backfill the SAME window again and confirm the counts ACCUMULATE.
6. ssm PutParameter the latency mode to 'degraded' and poll the newest minute of the alarmed series for values above the threshold (and the alarm for StateValue ALARM), then set it back to 'healthy' and poll for values below it.
7. Observed: the replay never reaches a verdict and is killed on its budget with no phase reported.
