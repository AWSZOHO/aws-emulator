Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#12|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 2b1bd61057dadadb9118e925d61a5bed7507526a

# cloudwatch__ecs__ssm: the CloudWatch latency-breach diagnose lifecycle STILL reaches no verdict — the deployed p90-alarm / metric / SSM-flag estate never produces the state its bounded waits block on

## Resolution (cause 1 of 1 DECLINED: a per-run budget — the estate converges, and the one input nothing drove is now driven)

Driven end to end against this checkout, every read the lifecycle blocks on answers from the state
its owning service holds: the stack settles `CREATE_COMPLETE` with all eight declared outputs,
`DescribeAlarms` reports the declared high-resolution p90 alarm member for member, the deployed
service reaches 1/1 with the container's first `awslogs` stream under the declared prefix, two
publishes of one window accumulate at either storage resolution and at every read period, the live
series stands above the threshold while the latency-mode flag reads `degraded` and under it on
`healthy`, the alarm's own verdict follows its series into `ALARM` and back out, the hierarchy read
reports both flags, the service drains and the stack deletes. None of the remedies the report
proposes is missing.

What is left is the clock the alarm's OWN declaration asks for, which is the same on AWS: `Period`
30 × `EvaluationPeriods` 3 is 90 s of CLOSED breaching windows before the alarm may report `ALARM`
and a further period before it may leave it — longer on their own than the whole 60 s the replay
gives the check, while the lifecycle's own phase waits are 180 s and 300 s and its round deadline is
600 s. The report itself lists that budget among the values that "are per-run values and are not
themselves requirements", so the cause is declined rather than implemented: compressing a period the
caller declared would make a correct answer wrong. The replay key also names the kill site inside the
harness's poll helper rather than a particular wait — two replays of one unchanged emulator reported
`_poll#13` and `_poll#12`.

What the resolution ADDS is the one input of the deployed estate nothing drove: the second flag,
`publish-dep-metrics`, which decides whether the workload also reports the DEPENDENCY share of the
reading — the other half of the decomposition this diagnosis makes.
`core/router/tests/all/cloudwatch_latency_breach_diagnose_estate.rs` now runs a publisher that reads
both flags each pass and asserts, over a table of four components of one namespace and metric, that a
component series exists exactly where the workload really published it: the dependency component
holds no datapoint and is listed by nothing while the flag holds the value the stack deployed it
with, is published with the reading the program decided once a client writes the flag, and a
component the program never publishes is answered for with an empty `Datapoints` rather than with a
refusal or with data.

> _Note: this issue was identified against the code base at commit `2b1bd61057dadadb9118e925d61a5bed7507526a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
One root cause, grounded in the single failing check the suite lists under `### cloudwatch__ecs__ssm` (2/3, 1 failed) that is marked neither ALREADY FILED nor OWNED, so no open issue carries its replay key for this run.

Re-report, not a new defect class. The same lifecycle has been filed before and the latest claimed fix did not make it grade: FIXED 20261211T155149Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnose-b22ef9.md (and the earlier fixed 20261202T191841Z-...-4a9558.md, 20261204T205410Z-...-b039dc.md, 20261207T131118Z-...-f3b4f0.md, 20261208T144416Z-...-b8783c.md) all claimed this lifecycle; it still reaches no verdict. OPEN issues that name this check but do NOT carry its replay key for this run, and therefore do not cover it (dedupe against them before writing code): 20261201T180812Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnose.md and 20261211T180610Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnose-262ecf.md. The X-Ray siblings 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md and 20261104T034544Z-cloudwatch-ecs-ssm-xray-a-launched-fargate-task.md describe the same suspected never-running-Fargate-task leg for a different service token.

Cause 1 of 1: the six-phase latency-breach diagnose lifecycle (deploy, setup, pre_invoke, solve, cleanup, destroy) never reaches a graded verdict — the replay is killed on its budget while blocked on the deployed estate, with no phase assertion and no phase journal reported.
AWS: recorded behavior only for the end-to-end timing; every read the lifecycle blocks on is modelled and answers as soon as the estate exists. Smithy (com.amazonaws.cloudwatch#GraniteServiceVersion20100801): DescribeAlarms -> output MetricAlarms/CompositeAlarms/LogAlarms, only error InvalidNextToken (400, awsQueryError InvalidNextToken) — an alarm that exists is returned and echoes the template's Namespace, MetricName, ExtendedStatistic, Period, EvaluationPeriods, Threshold, ComparisonOperator, TreatMissingData and Unit, with StateValue in {OK, ALARM, INSUFFICIENT_DATA}. GetMetricStatistics(Namespace, MetricName, Dimensions, StartTime, EndTime, Period @range min 1, Statistics/ExtendedStatistics) -> output Label + Datapoints returns the datapoints written into the queried window; PutMetricData (output Unit, i.e. an empty 200 body) ACCUMULATES repeated writes over one window rather than replacing them. ecs DescribeServices reports runningCount == desiredCount for a service whose task is running, and the container's awslogs stream appears under the task's declared prefix. ssm PutParameter/GetParameter/GetParametersByPath round-trip the latency-mode and publish-dependency-metrics flags. On AWS the scenario finishes inside its own declared 600 s round deadline and grades.
Emulator: the check ends with `Error: Check timed out after 60.0s` — no assertion reached, no phase of the six reported. The emulator never produces the state one of the bounded waits requires. Those waits, in order, are: the ECS service reaching 1/1 running; the container's first log stream under the task's declared prefix; the backfilled component samples becoming readable AND accumulating across two PutMetricData writes of the same window; and the live high-resolution p90 series crossing then re-crossing the alarm threshold as the SSM latency-mode flag flips between 'degraded' and 'healthy'. Hypothesis: the CloudFormation-deployed publisher task never actually runs, so no metric data is ever published, the alarm never transitions, and every one of those waits is unsatisfiable. The same 60 s-budget kill is how 13 other already-filed estate scenarios in this run manifest, so the symptom class is emulator-side, not a runner limitation.
Why: a client driving exactly this diagnosis — read the deployed p90 alarm's configuration, read the component metrics behind it, read the SSM flag that drives the workload, then decompose end-to-end latency into internal versus dependency time — never gets an answer. The alarm is either absent from DescribeAlarms or never shows datapoints for the metric it is defined over, so no latency breach can be attributed and no automation keyed on the alarm transition ever fires.
Fix: the CloudFormation AWS::CloudWatch::Alarm resource handler (register the deployed alarm in the state DescribeAlarms reads, echoing the declared configuration); the ECS task data plane (actually run the deployed service's container so its metric and log side effects exist); the CloudWatch metric store's PutMetricData accumulation and high-resolution (Period=30) handling; and the alarm evaluator that must drive StateValue from the published datapoints. All legs must land for this lifecycle to grade.
Traces: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the booted emulator (overall 754/897, 84.1%). Service heading `cloudwatch__ecs__ssm` 2/3 (67%), 1 failed, listed with no OWNED / ALREADY FILED marker:

### cloudwatch__ecs__ssm
#### [mismatch] cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Error: Check timed out after 60.0s      (no assertion reached, none of the six phases reported, journal never dumped)

Expected (AWS): the lifecycle completes its six phases — the stack exposes exactly the outputs ClusterName, ServiceName, TaskLogGroupName, TaskDefinitionArn, QuartzLatencyModeParamName, PublishDepMetricsParamName, QuartzBackfillFunctionName, ServiceLatencyAlarmName; DescribeAlarms echoes the template's high-resolution p90 alarm (MetricName Time, ExtendedStatistic p90, Period 30, EvaluationPeriods 3, ComparisonOperator GreaterThanThreshold, TreatMissingData notBreaching, Unit Milliseconds); ecs DescribeServices reads 1/1 with the container's log stream under its declared prefix; two backfills ACCUMULATE their PutMetricData samples over the overlapping window as read back by GetMetricStatistics SampleCount; the live series crosses the threshold while the SSM latency-mode flag reads 'degraded' and drops back on 'healthy'; the read-only trajectory fires exactly cloudwatch DescribeAlarms, cloudwatch GetMetricStatistics, cloudformation DescribeStacks, ecs DescribeServices, ssm GetParametersByPath, ssm GetParameter; then a clean drain to 0 running tasks and a stack delete whose second destroy is a no-op and after which DescribeStackResources answers ValidationError "Stack with id <stack> does not exist".

Actual (emulator): the replay is killed on its budget with no verdict at all. The 60 s budget, the minted `sim2real-flint-*` names, the generated namespaces and the threshold magnitude are per-run values and are not themselves requirements; the requirement is that each read the lifecycle makes answers with the state AWS would have, so the replay reaches a verdict instead of exhausting its budget. The sibling check cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-alarm-firing-lifecycle passes in this run, so the stall is specific to this deployed alarm/latency estate.

## Steps to Reproduce
1. Clone the repo and replay the behavioral suite; check cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle reproduces it.
2. Deploy the lifecycle's CloudFormation estate (ECS cluster + Fargate publisher service, SSM latency-mode and publish-dependency-metrics parameters, a backfill Lambda, and an AWS::CloudWatch::Alarm on the p90 of the service's Time metric with Period=30, EvaluationPeriods=3, ComparisonOperator=GreaterThanThreshold, TreatMissingData=notBreaching, Unit=Milliseconds) and wait for CREATE_COMPLETE.
3. cloudwatch DescribeAlarms on the stack's ServiceLatencyAlarmName output and compare Namespace / MetricName / ExtendedStatistic / Period / EvaluationPeriods / Threshold / ComparisonOperator / TreatMissingData / Unit with the template's declaration.
4. Poll ecs DescribeServices until runningCount == desiredCount == 1, then poll the task log group for the container's first stream under its declared prefix.
5. Backfill component samples with PutMetricData over a window, poll GetMetricStatistics SampleCount until readable, then backfill the SAME window again and confirm the counts ACCUMULATE rather than replace.
6. ssm PutParameter the latency mode to 'degraded' and poll the newest minute of the alarmed series for values above the threshold (and the alarm for StateValue ALARM), then set it back to 'healthy' and poll for values below it.
7. Observed: the replay never reaches a verdict and is killed on its budget with no phase reported.
