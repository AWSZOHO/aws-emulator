Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503
Issue-Key: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503|_assert_stays#30|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# ecs__elbv2__logs: the ALB fail-open / empty-target-group 503 differential reaches no verdict — the check is killed at its 60s budget

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
One net-new root cause, grounded in a failing behavioral check the replay report marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: the three-stage ALB routing differential (only target unhealthy -> fail open with 200; target group emptied -> 503; health-check path corrected -> healthy 200) never reaches any of its assertions — the run is killed at the harness cap with nothing graded.
Failing check: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503

AWS: Smithy (com-amazonaws-elasticloadbalancingv2) models DescribeTargetHealth -> TargetHealthDescriptions[].TargetHealth{State, Reason, Description}. AWS's documented behavior (target-group-health-checks) is: an ip target whose health-check path returns 404 goes State="unhealthy" with Reason="Target.ResponseCodeMismatch" and Description="Health checks failed with these codes: [404]" — the Description's fixed text is "Health checks failed with these codes: " and its variable part is the list of observed status codes from the request; with ALL targets of a group unhealthy the load balancer FAILS OPEN and still forwards (HTTP 200 from the container), while a group with NO registered targets answers HTTP 503 from the load balancer itself with none of the container's bytes in the body; correcting HealthCheckPath and re-registering returns the target to State="healthy" and 200s. The standalone RunTask task stays RUNNING throughout, so the 503 can only come from the routing decision.
Emulator: no assertion and no traceback is produced — `Error: Check timed out after 60.0s`. The check is killed while still polling, so none of the three routing verdicts (fail-open 200, empty-group 503, restored 200) nor the unhealthy Reason/Description pair is ever answered. Hypothesis (the replay output does not say which poll stalled): either the Fargate task never settles to RUNNING with a private IP, or DescribeTargetHealth never reports an unhealthy state for a target whose health-check path 404s, so the first `_poll_until` never converges.
Why: a client cannot distinguish "still converging" from "never will". Everything that depends on ELBv2 target health — a deploy gate that waits for healthy targets, an operator diagnosing a 503, a rollout that keys on Target.ResponseCodeMismatch — hangs instead of getting an answer, and the fail-open vs empty-group distinction (the single most load-bearing ALB routing rule) cannot be observed at all.
Fix: the ELBv2 target-health evaluation and the ALB request-routing path in the elasticloadbalancingv2 crate — health state must be derived from actually probing the registered target's HealthCheckPath (producing unhealthy + Target.ResponseCodeMismatch + the codes Description for a 404), the forwarding decision must fail open when every target of the group is unhealthy, and a group with no registered targets must answer 503 from the load balancer without reaching any backend; ECS RunTask/awsvpc task settlement in the ecs crate is the upstream dependency that supplies the ip target. Related OPEN issues describing this same scenario that do NOT carry this check's replay key, so they do not cover it: 20261217T011029Z-ecs-elbv2-logs-the-unhealthy-only-target-empty.md, 20261217T032104Z-ecs-elbv2-logs-an-alb-target-group-whose.md, 20261216T161935Z-ecs-elbv2-logs-an-alb-whose-only-ip.md, 20261209T114320Z-ecs-elbv2-logs-the-alb-fail-open-empty--r3.md.
Traces: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503.

## Evidence
Replay report (suite simparity-behavioral-aws-v1), service ecs__elbv2__logs 3/6 (50%), 1 failed (2 unloadable):

  [mismatch] ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503
  Error: Check timed out after 60.0s

No frame, no assertion text — the process was killed while polling, so no step was graded.

Expected (AWS), in order:
  1. DescribeTargetHealth for the registered ip target with HealthCheckPath="/sim2real-no-such-path": TargetHealth.State == "unhealthy", Reason == "Target.ResponseCodeMismatch", Description == "Health checks failed with these codes: [404]".
  2. GET http://<alb-dns>/ repeatedly for 60s: HTTP 200 carrying the container's marker WHILE DescribeTargetHealth still reports unhealthy (fail open).
  3. After DeregisterTargets: DescribeTargetHealth returns no descriptions at all, and GET / answers HTTP 503 with the marker absent from the body, while DescribeTasks still reports lastStatus RUNNING.
  4. After ModifyTargetGroup(HealthCheckPath="/") + RegisterTargets: State == "healthy" and GET / answers 200 with the marker.
Actual:   none of the four observed — the run is terminated at the 60s cap with nothing answered.

## Steps to Reproduce
Boot the emulator from this checkout and replay ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503.

1. Create a log group, an ECS cluster, a task-execution role allowing logs:CreateLogStream/logs:PutLogEvents, and two security groups (ALB open on 80 to the ingress CIDRs, task SG open on 80 from the ALB SG).
2. RegisterTaskDefinition with one essential container serving httpd on :80 and an awslogs logConfiguration; RunTask it in one subnet with awsvpc networking; wait for lastStatus RUNNING and take the task's private IP.
3. CreateTargetGroup(HealthCheckPath="/sim2real-no-such-path"), CreateLoadBalancer across 2 subnets, CreateListener forwarding to it; RegisterTargets(Id=<task-ip>, Port=80).
4. Poll DescribeTargetHealth -> expect State unhealthy, Reason Target.ResponseCodeMismatch, Description "Health checks failed with these codes: [404]".
5. For 60s, read GET http://<DNSName>/ and DescribeTargetHealth together -> expect HTTP 200 with the container marker while health stays unhealthy.
6. DeregisterTargets -> expect DescribeTargetHealth to drain to no descriptions and GET / to answer 503 with no marker in the body, while DescribeTasks still reports RUNNING.
7. ModifyTargetGroup(HealthCheckPath="/") + RegisterTargets -> expect healthy and 200 with the marker.
Observed: the replay never reaches step 4's verdict; the check is killed at 60s.
