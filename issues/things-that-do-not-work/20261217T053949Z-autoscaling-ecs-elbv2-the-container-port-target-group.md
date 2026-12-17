Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ecs__elbv2.target-group-port-mismatch-container-port-no-healthy-targets
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# autoscaling__ecs__elbv2: the container-port/target-group-port mismatch differential reaches no verdict — the check is killed at its 60 s cap with no target health ever reported

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1 — the ECS-behind-ALB target-health differential never settles.
AWS: when an ECS service's task definition publishes a container port that does not match the port its registered target group health-checks, the target registered for that task never becomes healthy: DescribeTargetHealth reports the target with a non-`healthy` state (and a reason naming the failed check) while the matching-port control case reaches `healthy`. The differential is observable within the service's normal registration/health-check window.
Emulator: the scenario never reaches a verdict — the check's process outlives its 60 s budget and is killed, so no target-health reading is ever produced. Nothing in the flow converges: either the ECS task/target registration or the target-group health evaluation never progresses.
Why: a client cannot tell a port-misconfigured service from a working one — the single most common ECS/ALB wiring mistake is undetectable, and any client polling DescribeTargetHealth for this group waits forever.
Fix: the target registration and health evaluation path for ECS-backed target groups (elbv2 target-health state machine and the ECS service's target registration), which must reach a terminal healthy/unhealthy verdict rather than never settling.
Traces: autoscaling__ecs__elbv2.target-group-port-mismatch-container-port-no-healthy-targets.

Note on attribution: this failure is a timeout rather than a wrong answer, so the exact divergent value cannot be quoted; it is filed because the flow never produces any target-health state at all, which is the emulator's own non-convergence, not a runner defect (no tool, TLS or name-resolution failure was reported). Related resolved issues 20261125T215426Z-autoscaling-ecs-elbv2-an-ecs-service-reaching-steady.md and 20261206T202659Z-autoscaling-ecs-elbv2-the-alb-in-front-of.md concern ECS steady-state events and the ALB DNSName and do not cover this check.

## Evidence
Suite report: '[mismatch] autoscaling__ecs__elbv2.target-group-port-mismatch-container-port-no-healthy-targets — Error: the check timed out: its process outlived its 60s budget and was killed'. Expected: DescribeTargetHealth reports the mismatched-port target in a non-healthy TargetHealth.State while the matched-port control target reaches 'healthy'. Actual: no target-health reading was ever produced before the process was killed.

## Steps to Reproduce
1. Boot the emulator from this checkout; use the ecs, elbv2, ec2 and autoscaling clients.
2. Create a target group whose health check uses port P, and an ECS service whose task definition publishes a container port other than P, registered into that target group behind an ALB.
3. Poll DescribeTargetHealth for the target group and observe whether any target ever reports a TargetHealth.State; compare with an otherwise identical service whose container port equals P.
4. Observe that neither reading converges within the check's budget.
