Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#13|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: a32f948afc90d47aa7afdf32746503337ccc1e1b

# cloudwatch__ecs__ssm: the CloudWatch latency-breach diagnose lifecycle still reaches no verdict — the deployed alarm/metric/SSM-flag estate never produces the state its phases block on

## Resolution (cause 1 of 1 DECLINED in its BUDGET alone: the estate serves every leg, and the one the alarm's verdict rests on is now driven from the workload's own readings)

Every leg this report proposes as the fix is implemented in this checkout, and the suite
`core/router/tests/all/cloudwatch_latency_breach_diagnose_estate.rs` drives all of them end to end
against one shared engine: the stack settles `CREATE_COMPLETE` with every declared output, the
alarms an `AWS::CloudWatch::Alarm` declares are the alarms `DescribeAlarms` reports member for
member, the deployed service reaches 1/1 with the container's first `awslogs` stream under the
declared prefix, the container really runs and publishes, two publishes of one window accumulate at
either storage resolution and at every read period, and the alarm's own verdict follows its series
into `ALARM` and back out. Nothing is refused, stubbed or absent.

What is left is wall clock the alarm's OWN declaration asks for, which is the same on AWS: a
declaration of `Period` 30 x `EvaluationPeriods` 3 cannot report `ALARM` until 90 s of CLOSED
breaching windows stand behind it, and needs a further period before it may leave it — on their own
longer than the whole 60 s this replay gives the check, while the lifecycle's own phase waits are
180 s and 300 s and its round deadline is 600 s. This report lists that budget among the values that
"are per-run values and are not themselves requirements", so the cause is declined rather than
implemented: compressing a period the caller declared would make a correct answer wrong.

What the resolution ADDS is the half of the verdict rule that only a backfill had driven. The estate
now declares a SECOND alarm over the same series at the other sub-minute cadence (`Period` 10 over
two windows), and nothing backfills a window of it: the suite asserts that it reports `ALARM` once
the running container's own readings breach every window it evaluates while the latency-mode flag
reads `degraded`, and leaves `ALARM` again once a window it evaluates no longer breaches on
`healthy` — so the alarm an automation is keyed on moves on the workload's published data alone, and
the configuration rule is asserted over two cadences rather than one.

> _Note: this issue was identified against the code base at commit `a32f948afc90d47aa7afdf32746503337ccc1e1b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: the six-phase read-only diagnose lifecycle over a deployed latency estate (CloudFormation stack with an ECS Fargate latency publisher, SSM mode flags and a p90 CloudWatch alarm) never reaches any assertion — the replay is killed at its wall budget with no graded verdict.

AWS: Smithy (com.amazonaws.cloudwatch#GraniteServiceVersion20100801, com.amazonaws.ecs, com.amazonaws.ssm): every read the trajectory makes is modelled and answers immediately — cloudwatch DescribeAlarms returns the MetricAlarm a CREATE_COMPLETE stack created, with StateValue in {OK, ALARM, INSUFFICIENT_DATA} and the template's Namespace/MetricName/ExtendedStatistic/Period/EvaluationPeriods/Threshold/ComparisonOperator/TreatMissingData; cloudwatch GetMetricStatistics returns Datapoints inside the queried window for a metric the running workload publishes; cloudformation DescribeStacks returns the stack and its Outputs; ecs DescribeServices returns runningCount/desiredCount for the deployed service; ssm GetParametersByPath/GetParameter return the estate's stored flags. Flipping the latency mode flag to its degraded value and waiting makes the alarm's StateValue reach ALARM, because the published high-resolution datapoints breach the threshold over the configured evaluation periods. The whole scenario therefore completes well inside its declared 600 s round deadline. (Period/threshold/component names are the recording's values; the requirement is that each read answers and that the alarm follows the published data.)

Emulator: the check is killed with `Check timed out after 60.0s` without reaching a single assertion — no alarm state, no datapoint and no verdict is ever served. Hypothesis (neither the model nor the recording states the internal cause): the same two legs the sibling X-Ray lifecycles hit — a CloudFormation-created AWS::CloudWatch::Alarm that DescribeAlarms does not return, and an ECS Fargate container that never executes so no metric data exists — leave the setup/pre-invoke waits unsatisfiable, so each phase polls until the budget is gone.

Why: a client diagnosing a latency breach (read the alarm, read the metric behind it, read the service and the estate's flags, flip a flag, watch the alarm move) gets no answer at all rather than a wrong one. An exhausted budget is worse than a wrong verdict: the user cannot distinguish "the alarm has not converged yet" from "the emulator never registers or evaluates the alarm", and every alarm-driven triage runbook built on this path hangs instead of failing.

Fix: the CloudFormation AWS::CloudWatch::Alarm handler (register the alarm into the CloudWatch state DescribeAlarms reads), the ECS task data-plane (the deployed Fargate task's container must actually run so it publishes metric data), and CloudWatch's alarm evaluation/metric-read path (GetMetricStatistics must return the published datapoints and the alarm must transition on them). Each read must settle promptly rather than block.

Note on existing issues: no open issue carries this check's replay key for this run. The open 20261212T053613Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnose-30156d.md describes the same scenario and the open 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md and 20261104T034544Z-cloudwatch-ecs-ssm-xray-a-launched-fargate-task.md describe the sibling X-Ray estate; they are named here rather than assumed to cover this failure.

Traces: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle (verdict mismatch, whole detail `Check timed out after 60.0s`).

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout; service token `cloudwatch__ecs__ssm` 2/3 (67%), 1 failed — this check, marked neither ALREADY FILED nor OWNED.

Check: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Verdict: mismatch
Detail (the whole of it): `Error: Check timed out after 60.0s`

The check declares SERVICES = ["cloudwatch", "ecs", "ssm"], GROUP "deploy-e2e-lifecycle" and six phases (deploy, setup, pre_invoke, solve, cleanup, destroy) with a 600 s round deadline, driving the read trajectory (cloudwatch DescribeAlarms, cloudwatch GetMetricStatistics, cloudformation DescribeStacks, ecs DescribeServices, ssm GetParametersByPath, ssm GetParameter) over a 15000.0 threshold alarm at a 30 s high-resolution period across 3 evaluation periods.

Expected (AWS): the lifecycle grades — the stack's alarm is describable with its declared configuration, its metric returns datapoints, the estate's SSM flags round-trip, flipping the latency mode to degraded drives StateValue to ALARM, and the per-component latencies are readable.
Actual (emulator): no assertion is reached; the harness kills the check at its budget. The 60 s figure is a harness/per-run value, not a requirement — the requirement is that the reads answer and the alarm follows its data.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Deploy the latency estate template (deployments/flint-latency/template.json: ECS cluster + Fargate latency publisher service, SSM parameters for latency mode and dependency-metric publishing, an AWS::CloudWatch::Alarm on the p90 latency metric at threshold 15000.0, Period 30, 3 evaluation periods) and wait for CREATE_COMPLETE.
3. cloudformation DescribeStacks on the stack and read its Outputs; ecs DescribeServices until runningCount == desiredCount.
4. cloudwatch DescribeAlarms for the stack's alarm. Expected: the MetricAlarm with the template's Namespace/MetricName/ExtendedStatistic/Period/EvaluationPeriods/Threshold/ComparisonOperator/TreatMissingData and a StateValue.
5. cloudwatch GetMetricStatistics (Period=60) for each published component metric over the recent window. Expected: non-empty Datapoints.
6. ssm GetParametersByPath / GetParameter for the estate's flags, then PutParameter the latency mode to its degraded value and poll DescribeAlarms for StateValue 'ALARM'.
7. Actual: steps 4-6 never produce a verdict; the replay exhausts its budget.
8. Re-replay check cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.
