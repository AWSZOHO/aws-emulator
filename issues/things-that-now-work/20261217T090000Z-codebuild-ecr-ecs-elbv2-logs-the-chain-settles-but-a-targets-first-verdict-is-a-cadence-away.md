Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image|_poll_until#2|Timeout|time.sleep(interval_s)
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served|_poll_until#2|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10

# codebuild__ecr__ecs__elbv2__logs: the container CI/CD chain settles, but a target's first health verdict is a configured cadence away, so a polling client never reaches the rollout's end

> _Re-filed from `20261212T114916Z-codebuild-ecr-ecs-elbv2-logs-both-container-ci--r4.md`, whose first cause (ECR publishing `repositoryUri` on an unserved `<registryId>.dkr.ecr.<region>.localhost:<port>` authority) is fixed. This cause is unfixed and is re-filed here with that report's two replay keys so it is not recorded as working._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 2: a registration's FIRST health check is owed one of the group's configured check spacings after checking on it began, and that spacing is up to ten seconds for a group created with any `HealthCheckIntervalSeconds` at the documented default `UnhealthyThresholdCount` — so each rollout of the chain waits out that span for its target's `healthy`, and a client polling the chain (build -> push -> deploy -> serve -> redeploy) spends its whole budget inside one poll.

AWS: `TargetHealth$State` leaves `initial` for a verdict the checks reach, and a client waits on it; `Deployment$rolloutState` "begins in an IN_PROGRESS state. When the service reaches a steady state, the deployment transitions to a COMPLETED state" — each link of the chain advances an observable field a poller reads within seconds. The requirement is structural: every transition this emulator owes a caller is due a transient span after the call that started it, and a chain of them settles inside one polling budget. The spans and thresholds below are this emulator's own; no AWS value is asserted.

Emulator: measured, not guessed. `state::target_health::first_check_due_at` owes the first check one `health_check_interval` after checking began, and that interval is the configured cadence bounded by `VERDICT_WITHIN / UnhealthyThresholdCount` (20 s / 2 = 10 s for a group created with the documented default threshold). Replaying both checks with that first check bounded to one transient span (3 s) instead makes `cicdchain-alb-body-tracks-the-latest-codebuild-image` PASS; with it back at the configured spacing the same replay times out at 60 s. The rollback check needs the same bound applied to the whole failing run (its circuit breaker counts three consecutive task failures, each of which waits out `UnhealthyThresholdCount` of those spacings).

Cause 2 of 2, which the bound above uncovers: a registration whose workload another service's scheduler placed is reported `healthy` when NOTHING is listening behind it. `state::host_counts::observation` treats a check nothing answered as a pass whenever the emulator holds no server for the address (`health_check_answers` answers `None` both for "no server behind the registration" and for "a server whose documents this emulator does not model"), because the only fact about the workload's ports is the one its scheduler DECLARED (`ServedPorts`, the revision's `portMappings`). So an Amazon ECS task whose container runs no server becomes a healthy target, the load balancer round-robins onto it and answers 502, and a rollout of such a revision reaches `COMPLETED` instead of the circuit breaker's `FAILED`. With the first check bounded as above, `core/router/tests/all/cicd_chain_rejected_build_leaves_the_served_bytes_alone.rs` catches exactly that ("expected the published address to answer 200 with the in-service body, it answered 502"). Narrowing the verdict inside Elastic Load Balancing v2 alone contradicts `services/.../elasticloadbalancingv2/tests/all/scheduled_target_health_check_port.rs`, whose rule is that a scheduler-declared port IS the statement about what listens: the missing capability is Amazon ECS declaring, per running task, the ports its containers are actually LISTENING on (it starts their servers, so it holds that fact) rather than the ports the revision declares.

Why: both container CI/CD-chain checks consume their 60 s budget inside a poll and reach no verdict, so a successful roll-forward, a circuit-breaker rollback and a hung deployment are indistinguishable to a polling client; and a deployment of an image that serves nothing is reported as having reached a steady state while the address the load balancer published answers 502.

Fix: the two causes together — `state::target_health::first_check_due_at`/`VERDICT_WITHIN` in `service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10`, so the verdict a client waits on arrives inside a transient span of this emulator; and the ports Amazon ECS declares for a task's registration in `service-com-amazonaws-ecs-amazonec2containerservicev20141113`'s `state::load_balancer_targets::revision_container_ports`, so a task running no server is checked against the ports something behind it really listens on. Neither is useful alone: bounding the verdict without the second makes the chain serve 502 during a rejected rollout.

## Evidence
[mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image
Actual: `Check timed out after 60.0s` — no exception, no AWS error code, no HTTP status. With `first_check_due_at` bounded to a 3 s transient span the same replay PASSES, which is what locates the cause.

[mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Actual: `Check timed out after 60.0s` — the same stall. Its rollout is owed a terminal `FAILED`, which the circuit breaker reaches only after three consecutive task failures, each waiting out `UnhealthyThresholdCount` check spacings; and with the spacing bounded the rollout instead reaches `COMPLETED`, because the revision's container serves nothing and is reported `healthy` (cause 2).

Per-run values — generated repository/project/cluster/service names, build ids, image digests, task addresses and loopback ports — are not part of the requirement; the requirement is that each link reaches an observable state inside a polling budget and that a target nothing answers at is not reported healthy.

## Steps to Reproduce
1. Create an ECR repository, a CodeBuild project whose buildspec builds and pushes a container image, and start a build; poll `BatchGetBuilds` for a terminal `buildStatus` and `DescribeImages` for the pushed tag's digest.
2. Create a VPC, subnets and security groups, an ELBv2 target group (TargetType=ip) with `HealthCheckIntervalSeconds` set, a load balancer and an HTTP:80 listener; `RegisterTaskDefinition` pinning `<repositoryUri>@<digest>` and `CreateService` on Fargate with the deployment circuit breaker.
3. Poll `DescribeTargetHealth` for the task's address: it stays `initial` for one configured check spacing (up to ten seconds) before any verdict, and the rollout waits that out per revision. Poll `DescribeServices` for a terminal `rolloutState` and GET the load balancer's published `DNSName`: the chain settles, but not inside the 60 s a polling client has.
4. `UpdateService` onto a revision whose image runs no server: `DescribeTargetHealth` reports its address `healthy` and the rollout reaches `COMPLETED` — expected `unhealthy` and a circuit-breaker `FAILED` with the previous build's bytes still served.
