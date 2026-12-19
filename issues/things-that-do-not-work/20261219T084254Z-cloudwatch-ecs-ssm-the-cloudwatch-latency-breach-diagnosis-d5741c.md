Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
Issue-Key: cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle|_poll#12|Timeout|return last
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 7c08729e3dca9dde43489c6d64b6509d8ab77f7e

# cloudwatch__ecs__ssm: the CloudWatch latency-breach diagnosis lifecycle still reaches no verdict — the whole 60 s budget is consumed with nothing graded

> _Note: this issue was identified against the code base at commit `7c08729e3dca9dde43489c6d64b6509d8ab77f7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: the six-phase latency-breach diagnosis lifecycle (deploy, setup, pre_invoke, solve, cleanup, destroy) never completes, so none of its observables is ever graded.
AWS:      recorded behavior only. The recording deploys the estate from its CloudFormation template (ECS cluster + Fargate publisher service, two SSM String parameters driving the simulated dependency latency, a backfill Lambda and a p90 CloudWatch alarm over the published Time/FrameQuartzLag metric), then: DescribeAlarms echoes the declared alarm configuration (ExtendedStatistic p90, Period as declared, EvaluationPeriods 3, Threshold as declared, ComparisonOperator GreaterThanThreshold, TreatMissingData notBreaching, Unit Milliseconds); the ECS service reaches runningCount == desiredCount; the container's awslogs streams appear under the declared stream prefix; PutMetricData backfilled samples become readable through GetMetricStatistics; flipping the SSM latency flag to `degraded` drives the live series above the threshold and back; and the read-only diagnosis trajectory (DescribeAlarms, GetMetricStatistics, DescribeStacks, DescribeServices, GetParametersByPath, GetParameter) pins the breach on the dependency.
Emulator: the check produces no assertion at all and is cut off — `Error: Check timed out after 60.0s`. The replay emits no per-phase detail, so the stalling step is not identified in this output; the check is still inside one of its bounded waits (the stack-terminal-state poll with a 600 s cap, the service runningCount poll with a 300 s cap, the first-log-stream poll with a 180 s cap, or the newest-minute series poll) when the runner kills the process.
Why:      a client driving the diagnose-a-latency-breach flow waits on state the emulator never reaches, so the alarm configuration read-back, the live metric series and the diagnosis are all unavailable, and no error is ever returned to act on.
Fix:      needs bisecting on replay with a larger budget; the components in the chain are the CloudFormation deploy of the estate, the ECS Fargate service reaching its desired count with its container producing awslogs output and PutMetricData frames, and CloudWatch alarm state evaluation over that published data. The sibling X-Ray variants of this scenario stall on the same Fargate-publisher side effects.
Traces:   cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle.
Related but not covering: open issue 20261216T215252Z-cloudwatch-ecs-ssm-the-cloudwatch-latency-breach-diagnosis.md names this same check, but its replay key was recorded from a traceback frame (_poll#12) that this run's bare timeout does not produce, so the replay did not mark this check OWNED and it is still failing; 20261104T034544Z-cloudwatch-ecs-ssm-xray-a-launched-fargate-task.md and 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md carry the X-Ray siblings, not this CloudWatch-only variant.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 875/1109 passed (78.9%), bootstrap_signal false. Heading `### cloudwatch__ecs__ssm`: 2/3 (67%), 1 failed, with no ALREADY FILED or OWNED marker.

[mismatch] cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle
  Error: Check timed out after 60.0s
  Expected (recording): every phase completes — the deployed alarm reads back {Namespace: <estate namespace>, MetricName: 'Time', ExtendedStatistic: 'p90', Period: <declared>, EvaluationPeriods: 3, Threshold: <declared>, ComparisonOperator: 'GreaterThanThreshold', TreatMissingData: 'notBreaching', Unit: 'Milliseconds'}; the service runs desiredCount tasks; log streams appear under the declared awslogs prefix; backfilled samples are readable; the live p90 series crosses the threshold on the `degraded` flag and returns.
  Actual (emulator): no assertion was reached — the process was killed inside a bounded wait, so not one of those observables was served. The replay prints no journal/phase output for this check.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Re-replay cloudwatch__ecs__ssm.e2e-diagnose-cloudwatch-latency-breach-from-alarm-config-lifecycle with a budget larger than 60 s and record which phase stalls: the CloudFormation create of the estate reaching CREATE_COMPLETE, the ECS service reaching runningCount == desiredCount == 1, the container's first awslogs stream appearing under the declared prefix, the backfilled PutMetricData samples becoming readable through GetMetricStatistics, or the live series crossing the alarm threshold after the SSM latency flag is set to `degraded`.
3. The first of those that never becomes true is the component to fix.
