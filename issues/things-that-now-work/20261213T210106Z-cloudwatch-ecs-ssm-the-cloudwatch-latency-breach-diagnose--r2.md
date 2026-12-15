Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#13|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 8adc569ad4617e2ff6201f7761fbec4bb5466b44

# cloudwatch__ecs__ssm: the CloudWatch latency-breach diagnose lifecycle AGAIN reaches no verdict — the deployed p90-alarm / metric / SSM-flag estate never produces the state its bounded waits block on

## Resolution (cause 1 of 1 DECLINED: a per-run budget — the estate converges, and the one leg nothing pinned is now pinned)

Driven end to end against this checkout, the whole six-phase trajectory grades: the stack settles
CREATE_COMPLETE with every declared output, `DescribeAlarms` reports the declared high-resolution
p90 alarm member for member, the deployed service reaches 1/1 with the container's first `awslogs`
stream under the declared prefix, two publishes of one window accumulate at either storage
resolution and at every read period, the live series stands above the threshold on the `degraded`
flag and under it on `healthy`, the alarm's own verdict follows its series into `ALARM` and back
out, the hierarchy read reports both flags, the service drains and the stack deletes. Every read
the lifecycle blocks on answers from the state its owning service holds, so none of the remedies
the report proposes is missing.

What is left is clock the alarm's OWN declaration asks for, which is the same on AWS: `Period` 30 x
`EvaluationPeriods` 3 is 90 s of CLOSED breaching windows before the alarm may report `ALARM`, and
a further period before it may leave it — longer, on their own, than the whole 60 s the replay is
given, while the lifecycle's own phase waits are 180 s and 300 s and its round deadline is 600 s.
The report itself lists that budget among the values that "are per-run values and are not
themselves requirements", so the cause is declined rather than implemented: compressing a period
the caller declared would make a correct answer wrong.

What the resolution ADDS is the half of the alarm-verdict rule nothing pinned — the RE-crossing the
report names. `core/router/tests/all/cloudwatch_latency_breach_diagnose_estate.rs` now also asserts
that the deployed alarm leaves `ALARM` once a period it evaluates no longer breaches, with the
configuration the stack declared unchanged by either transition, so an automation keyed on the
transition arms again instead of latching on the breach it saw.

> _Note: this issue was identified against the code base at commit `8adc569ad4617e2ff6201f7761fbec4bb5466b44`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Re-report of a known estate stall, not a new defect class. It is the single failing check the suite lists under `### cloudwatch__ecs__ssm` (2/3, 1 failed) and it is marked neither ALREADY FILED nor OWNED, so no open issue carries its replay key for this run. Open issues that name this same check but do NOT carry its replay key, and therefore do not cover it — dedupe against them before writing code: 20261212T053613Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnose-30156d.md, 20261211T180610Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnose-262ecf.md and 20261201T180812Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnose.md. Several issues claiming this lifecycle have already been marked fixed (20261211T155149Z-...-b22ef9.md, 20261208T144416Z-...-b8783c.md, 20261207T131118Z-...-f3b4f0.md, 20261204T205410Z-...-b039dc.md, 20261202T191841Z-...-4a9558.md, 20261201T180812Z-...) and it still does not grade. The X-Ray siblings 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md and 20261104T034544Z-cloudwatch-ecs-ssm-xray-a-launched-fargate-task.md describe the same suspected never-running-Fargate-publisher leg under a different service token.

Cause 1 of 1: the six-phase latency-breach diagnose lifecycle (deploy, setup, pre_invoke, solve, cleanup, destroy) never reaches a graded verdict — the replay is killed on its budget while blocked on a read of the deployed estate, with no phase assertion reported at all.

AWS: recorded behavior only for the end-to-end timing; every read the lifecycle blocks on is modelled and answers as soon as the estate exists. Smithy (com.amazonaws.cloudwatch#GraniteServiceVersion20100801): DescribeAlarms returns MetricAlarms/CompositeAlarms and models only InvalidNextToken — an alarm that exists is returned and echoes its declared Namespace, MetricName, ExtendedStatistic, Period, EvaluationPeriods, Threshold, ComparisonOperator, TreatMissingData and Unit, with StateValue in {OK, ALARM, INSUFFICIENT_DATA}. GetMetricStatistics(Namespace, MetricName, Dimensions, StartTime, EndTime, Period, Statistics/ExtendedStatistics) returns Label + the Datapoints written into the queried window, and repeated PutMetricData writes over one window ACCUMULATE rather than replace. ecs DescribeServices reports runningCount == desiredCount for a service whose task is running, and the container's awslogs stream appears under the task's declared prefix. ssm PutParameter/GetParameter/GetParametersByPath round-trip the latency-mode and publish-dependency-metrics flags. On AWS the scenario finishes well inside its own declared 600 s round deadline and grades.

Emulator: the check ends with `Error: Check timed out after 60.0s` — no assertion reached and none of the six phases reported. One of its bounded waits is never satisfied. In order, those waits are: the ECS service reaching 1/1 running; the container's first log stream under the task's declared prefix; the backfilled component samples becoming readable AND accumulating across two PutMetricData writes covering the same window; and the live high-resolution p90 series crossing and then re-crossing the alarm threshold as the SSM latency-mode flag flips between 'degraded' and 'healthy'. Hypothesis: the CloudFormation-deployed publisher task never actually runs, so no metric data is ever published, the alarm never transitions, and each of those waits is unsatisfiable. The sibling check e2e-diagnose-cloudwatch-alarm-firing-lifecycle under the same heading PASSES in this run and other estate checks complete inside the same budget, so the kill is specific to this estate and is emulator-side, not a runner limitation.

Why: a client driving exactly this diagnosis — read the deployed p90 alarm's configuration, read the component metrics behind it, read the SSM flag that drives the workload, then decompose end-to-end latency into internal versus dependency time — never gets an answer. The alarm is either absent from DescribeAlarms or never shows datapoints for the metric it is defined over, so no latency breach can be attributed and no automation keyed on the alarm transition ever fires.

Fix: the CloudFormation AWS::CloudWatch::Alarm resource handler (register the deployed alarm into the state DescribeAlarms reads, echoing its declared configuration); the ECS task data plane (actually run the deployed service's container so its metric and log side effects exist); the CloudWatch metric store's PutMetricData accumulation and high-resolution (Period=30) handling; and the alarm evaluator that drives StateValue from the published datapoints. All of those legs must land for this lifecycle to grade.

Traces: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the booted emulator (overall 762/897, 84.9%). Service heading `cloudwatch__ecs__ssm` 2/3 (67%), 1 failed, carrying no OWNED / ALREADY FILED marker:

### cloudwatch__ecs__ssm
#### [mismatch] cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Error: Check timed out after 60.0s      (no assertion reached, none of the six phases reported)

Expected (AWS): the lifecycle completes its six phases — DescribeAlarms echoes the template's high-resolution p90 alarm (ExtendedStatistic p90, Period 30, EvaluationPeriods 3, ComparisonOperator GreaterThanThreshold); ecs DescribeServices reads 1/1 with the container's log stream present under its declared prefix; two backfills over the same window ACCUMULATE their PutMetricData samples as read back by GetMetricStatistics; the live series crosses the threshold while the SSM latency-mode flag reads 'degraded' and drops back on 'healthy'; the read-only trajectory fires exactly cloudwatch DescribeAlarms, cloudwatch GetMetricStatistics, cloudformation DescribeStacks, ecs DescribeServices, ssm GetParametersByPath, ssm GetParameter; then the estate drains to 0 running tasks and the stack deletes cleanly.

Actual (emulator): the replay is killed on its budget with no verdict at all. The 60 s budget, the minted estate names, the generated namespaces and the threshold magnitude are per-run values and are not themselves requirements; the requirement is that each read the lifecycle makes answers with the state AWS would have, so the replay reaches a verdict instead of exhausting its budget.

## Steps to Reproduce
1. Clone the repo and replay the behavioral suite; cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle reproduces it.
2. Deploy the lifecycle's CloudFormation estate (ECS cluster + Fargate publisher service, SSM latency-mode and publish-dependency-metrics parameters, a backfill Lambda, and an AWS::CloudWatch::Alarm on the p90 of the service's latency metric with Period=30, EvaluationPeriods=3, ComparisonOperator=GreaterThanThreshold, TreatMissingData=notBreaching) and wait for CREATE_COMPLETE.
3. cloudwatch DescribeAlarms on the stack's alarm-name output and compare Namespace / MetricName / ExtendedStatistic / Period / EvaluationPeriods / Threshold / ComparisonOperator / TreatMissingData / Unit with the template's declaration.
4. Poll ecs DescribeServices until runningCount == desiredCount == 1, then poll the task log group for the container's first stream under its declared prefix.
5. Backfill component samples with PutMetricData over a window, poll GetMetricStatistics until readable, then backfill the SAME window again and confirm the sample counts ACCUMULATE rather than replace.
6. ssm PutParameter the latency mode to 'degraded' and poll the newest minute of the alarmed series for values above the threshold (and the alarm for StateValue ALARM), then set it back to 'healthy' and poll for values below it.
7. Observed: the replay never reaches a verdict and is killed on its budget with no phase reported.
