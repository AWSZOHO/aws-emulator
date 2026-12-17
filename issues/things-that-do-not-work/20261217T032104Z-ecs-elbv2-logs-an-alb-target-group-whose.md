Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# ecs__elbv2__logs: an ALB target group whose only target is unhealthy never answers 503 — the fail-open scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Application Load Balancer request routing with no healthy target

## Description
Cause 1 of 1: a load balancer whose target group holds no healthy target does not produce the empty-group response.
AWS: recorded behavior only — when every target in the forwarded target group is unhealthy (or the group is empty), the ALB answers the viewer with HTTP 503 from the balancer itself rather than forwarding; the check drives a target to unhealthy and then reads that 503.
Emulator: no verdict is ever reached — the check's process outlived its 60s budget and was killed, so the balancer neither forwarded to the unhealthy target nor produced the 503 the empty group requires (the target health transition or the no-healthy-target response path never completes).
Why: a client that relies on the balancer to fail closed with a 503 (health-check driven rollout gates, synthetic probes, alarm on HTTPCode_ELB_5XX_Count) observes nothing at all; the request hangs instead of being refused, which no AWS client is written to handle.
Fix: the elbv2 request-routing path for a target group with no healthy target (and the target-health state transition that feeds it).
Traces: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503

## Evidence
ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503:
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected: once the group's only target is unhealthy, a viewer request through the balancer is answered HTTP 503 by the load balancer.
  Actual: no response/verdict inside the budget.

## Steps to Reproduce
1. Create an ALB with one target group holding a single ECS target and confirm it is healthy and served.
2. Make that target fail its health check (stop the task / break the health path) and wait for DescribeTargetHealth to report it unhealthy.
3. Send a viewer request through the balancer — no HTTP 503 is produced and the scenario runs out its budget.
