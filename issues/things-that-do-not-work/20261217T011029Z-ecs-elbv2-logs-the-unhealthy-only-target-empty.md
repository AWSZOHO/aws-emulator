Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# ecs__elbv2__logs: the unhealthy-only-target / empty-group 503 check never completes — the run exhausts its budget

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1: the ALB's fail-open and empty-group behaviour never resolves.
  AWS:      recorded behavior only. When every target in a group is unhealthy an ALB fails open and still forwards to them; when the group holds no target at all the ALB answers its own HTTP 503. Both verdicts are reached inside the recorded run's budget.
  Emulator: the check's process outlives its 60 s budget and is killed — neither the fail-open forward nor the empty-group 503 is ever observed.
  Why:      two documented, load-bearing ALB routing behaviours cannot be observed; a caller cannot tell a fail-open forward from an empty-group refusal, which are the two cases every ALB availability design depends on.
  Fix:      the ALB routing path for an all-unhealthy group (fail open) and for an empty group (serve the balancer's own 503), plus whatever in the ECS-behind-ALB setup fails to converge in budget.
  Traces:   ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503

## Evidence
Error: the check timed out: its process outlived its 60s budget and was killed. Expected: with all targets unhealthy the listener still forwards to them; with no targets registered the listener answers HTTP 503 from the load balancer itself.

## Steps to Reproduce
Run an ECS service behind an ALB, make the only target unhealthy and send requests through the listener (expect a fail-open forward), then deregister it and send requests again (expect the balancer's own 503).
