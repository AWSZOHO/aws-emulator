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

## How it was answered

Both verdicts this report says are never observed ARE produced by this checkout, each within a span
of the call that owes it: a registration whose health check is pointed at a path the target answers
`404` for settles `unhealthy` with `Target.ResponseCodeMismatch` described by the status the checks
got back, the listener then still forwards to that rejected registration and answers the client with
the target's own `200`, and a listener pointed at a group holding no registration is answered with
the load balancer's own `503` carrying none of the target's bytes. That chain is pinned, row for
row, by `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/alb_fail_open_and_response_code_mismatch.rs`
(2.1 s), by the Amazon ECS crate's `tests/all/alb_published_address_dialled_by_a_client.rs` for the
`awsvpc` task shape (7.9 s for its three tests) and, on the STARTED binary, by
`core/router/tests/all/ecs_started_fargate_task_settles.rs` (6.0 s for two tests, process start
included).

What the routing did NOT yet implement is the general form of that fail-open: the load balancer
routed to its unhealthy targets only when the group held NO target it could send a request to —
the case the attribute's own default requirement of one healthy target names — and never read the
`target_group_health.unhealthy_state_routing.minimum_healthy_targets.count` / `.percentage` the
group already stores and reports. A group configured to require more healthy targets than it holds
was therefore still sent requests to its healthy ones alone, where AWS "send[s] traffic to all
targets, including unhealthy targets". That is what this change fixes, in
`src/service/data_plane.rs`'s `sent_the_request`, with the rule read through the group's own
collection so the plane performs what `DescribeTargetGroupAttributes` reports.

What remains in the replay is the recorded check's own budget: the run is killed at 60 s while
sleeping inside its fail-open observation loop (`_assert_stays`), with every probe answered and no
assertion graded.
