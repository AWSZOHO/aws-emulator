Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling__ecs__elbv2.target-group-port-mismatch-container-port-no-healthy-targets
Issue-Finder-Service: com.amazonaws.autoscaling#AutoScaling_2011_01_01
Issue-Trace-Services: com.amazonaws.autoscaling#AutoScaling_2011_01_01 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 54d76be746d1d9d3ea09ef7d237f5ee6df80e75f

# autoscaling__ecs__elbv2: the HealthCheckPort-mismatch scenario reaches no verdict — ELBv2 target health is derived from registration bookkeeping, never from probing the target group's HealthCheckPort

> _Note: this issue was identified against the code base at commit `54d76be746d1d9d3ea09ef7d237f5ee6df80e75f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
1 net-new cause. The failing check below is marked neither ALREADY FILED nor OWNED in this replay report, so no existing issue gates it.

Cause 1 of 1: a target group whose health check points at a port the target does not listen on is not distinguished from one whose health check uses the traffic port — the emulator never probes the configured HealthCheckPort, and the scenario that depends on that distinction produces no verdict at all before its process is killed at the replay cap. Failing check: autoscaling__ecs__elbv2.target-group-port-mismatch-container-port-no-healthy-targets.

AWS: Smithy com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 — CreateTargetGroup.HealthCheckPort: "The port the load balancer uses when performing health checks on targets. If the protocol is HTTP, HTTPS, TCP, TLS, UDP, TCP_UDP, QUIC, or TCP_QUIC the default is traffic-port, which is the port on which each target receives traffic from the load balancer." DescribeTargetHealth reports TargetHealth {State in [initial, healthy, unhealthy, unhealthy.draining, unused, draining, unavailable], Reason in [Elb.RegistrationInProgress, Elb.InitialHealthChecking, Target.ResponseCodeMismatch, Target.Timeout, Target.FailedHealthChecks, Target.NotRegistered, ...], Description}. State is the OUTCOME of probing the target at HealthCheckPath on HealthCheckPort: a registered ip target whose container serves HTTP on the traffic port (80) and whose group health-checks the traffic port reaches State='healthy' after HealthyThresholdCount consecutive successes, with no Reason and no Description (both are documented as omitted when the state is healthy). An otherwise identical group whose HealthCheckPort is an explicit 8888 that nothing listens on NEVER reaches 'healthy': the probes fail, so after UnhealthyThresholdCount the target reads State='unhealthy' with Reason='Target.Timeout' or 'Target.FailedHealthChecks' ('Target.Timeout' — "The health check requests timed out"; 'Target.FailedHealthChecks' — "The load balancer received an error while establishing a connection to the target or the target response was malformed"); the reason codes and those sentences are AWS's fixed text, while the target id and port come from the registration.

Emulator: the check reports no assertion value whatsoever — 'the check timed out: its process outlived its 60s budget and was killed' — so every leg was still inside one of its own bounded polls (_poll_until on the IAM execution-role policy attachment 60s, ALB State='active' 300s, ECS service runningCount 420s, _poll_pair on DescribeTargetHealth 300s), all of whose deadlines exceed the 60s replay cap. The health states the emulator can answer with are not the outcome of any probe: the DescribeTargetHealth handler documents its own derivation as "the health state follows from whether a load balancer forwards to the group, whether its health checks are on, and how long ago the target was registered", and the handler only calls group.settle_draining(now) plus group.health_description_of(registered, now, included) — the stored HealthCheckPort is read by nothing on the health path. Hypothesis: with health decided by registration bookkeeping alone, the two target groups in this scenario are indistinguishable, so whichever settled state the emulator produces, the pair of predicates ('control must become healthy' AND 'mismatch must never be healthy') can never both hold, and the pair-poll runs to its 300s deadline — which the 60s cap cuts off with no verdict.

Why: a client cannot detect a misconfigured health-check port, which is one of the most common container-deployment faults. A deploy gate that waits for 'healthy' before shifting traffic either blocks forever or, worse, is told a target is healthy on a port nothing serves and shifts traffic to a service that cannot answer; the unhealthy reason codes (Target.Timeout / Target.FailedHealthChecks) a client reads to diagnose it are never emitted.

Fix: the ELBv2 health evaluation behind DescribeTargetHealth — the per-registration health state in the target-group state must be the result of probing the group's stored HealthCheckProtocol/HealthCheckPort/HealthCheckPath against the registered target (falling back to the traffic port only when HealthCheckPort is absent or 'traffic-port'), and must report unhealthy with Target.Timeout/Target.FailedHealthChecks when that port is not served, instead of being derived from how long ago the target was registered. Code: services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/src/ops/describe_target_health.rs (module docs lines 5-10, handler lines 201-233) and the health derivation it calls in src/state.rs (health_description_of / settle_draining). Open issues in this same service heading that do NOT cover this check (they are grounded in the published-DNSName authority on the HTTP leg, which this check never makes): 20261212T013800Z-autoscaling-ecs-elbv2-reopens-the-alb-in-front.md.

Traces: check autoscaling__ecs__elbv2.target-group-port-mismatch-container-port-no-healthy-targets.

## Evidence
Replay report, service heading ### autoscaling__ecs__elbv2:
  #### [mismatch] autoscaling__ecs__elbv2.target-group-port-mismatch-container-port-no-healthy-targets
  Error: the check timed out: its process outlived its 60s budget and was killed

No assertion value is produced, i.e. no leg of the scenario reached a verdict; the check's own polls (_poll_until: IAM policy attachment 60s/5s, ALB active 300s/10s, ECS runningCount 420s/15s; _poll_pair on DescribeTargetHealth 300s/10s) all have deadlines beyond the 60s cap. The other 32 checks under this heading pass, so the emulator is answering these APIs; this scenario is the one that never settles.

Expected (AWS): two identical Fargate services, each registering its task ip into its own HTTP/80 target group. The control group (no HealthCheckPort, i.e. traffic-port) reports TargetHealth.State='healthy' with no Reason and no Description once HealthyThresholdCount probes succeed; the group created with HealthCheckPort='8888' never reports 'healthy' — it settles at State='unhealthy' with Reason='Target.Timeout' or 'Target.FailedHealthChecks'.
Actual (emulator): no state is ever observed that satisfies the control predicate, and the handler cannot distinguish the two groups: services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/src/ops/describe_target_health.rs states "the health state follows from whether a load balancer forwards to the group, whether its health checks are on, and how long ago the target was registered" — HealthCheckPort is not consulted on the health path.

Model evidence: CreateTargetGroup.HealthCheckPort ("The port the load balancer uses when performing health checks on targets... the default is traffic-port"); TargetHealthStateEnum = [initial, healthy, unhealthy, unhealthy.draining, unused, draining, unavailable]; TargetHealthReasonEnum includes Target.Timeout and Target.FailedHealthChecks; TargetHealth.Reason/Description are documented as absent when State='healthy'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), check autoscaling__ecs__elbv2.target-group-port-mismatch-container-port-no-healthy-targets.
2. Directly: create a VPC with two subnets and a self-referencing security group; create an IAM task-execution role; ecs.CreateCluster; ecs.RegisterTaskDefinition(networkMode=awsvpc, FARGATE, container 'web' with portMappings containerPort=80).
3. elbv2.CreateTargetGroup twice with Protocol=HTTP, Port=80, TargetType=ip, HealthCheckProtocol=HTTP, HealthCheckPath='/', HealthCheckIntervalSeconds=10, HealthyThresholdCount=2, UnhealthyThresholdCount=2 — once with no HealthCheckPort (control) and once with HealthCheckPort='8888' (mismatch).
4. elbv2.CreateLoadBalancer(Type=application) + CreateListener on ports 80 and 8080 forwarding to the two groups; ecs.CreateService for each group with loadBalancers=[{targetGroupArn, containerName:'web', containerPort:80}], desiredCount=1.
5. Poll elbv2.DescribeTargetHealth on both groups: observe that the control group never reports State='healthy' and that the mismatch group's state is not differentiated by its HealthCheckPort, so the scenario makes no progress and the check is killed at the 60s cap with no assertion value.
6. Expected after a fix: the control group's registered task ip reaches State='healthy' (no Reason, no Description), while the group whose HealthCheckPort is 8888 settles at State='unhealthy' with Reason='Target.Timeout' or 'Target.FailedHealthChecks' and never reports healthy.
