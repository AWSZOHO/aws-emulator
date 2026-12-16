Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: f13c9ffd9ac688682750734e00fb598299bd77e1

# ecs__elbv2__logs: an ALB whose only ip target is unhealthy never reports unhealthy/Target.ResponseCodeMismatch, so fail-open and the empty-group 503 reach no verdict

> _Note: this issue was identified against the code base at commit `f13c9ffd9ac688682750734e00fb598299bd77e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTargetHealth

## Description
Cause 1 of 1 — the fail-open differential never reaches its first observable: a standalone awsvpc task serving on :80 that is registered as an ip target behind a target group whose HealthCheckPath is deliberately wrong is never reported unhealthy with Reason Target.ResponseCodeMismatch, and the check is killed at its budget before any assertion evaluates. Failing check: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503.

AWS: recorded behavior only for the data-plane leg, plus AWS's documented target-group health rules (https://docs.aws.amazon.com/elasticloadbalancing/latest/application/target-group-health-checks.html). On AWS the recording completes: RunTask reaches lastStatus RUNNING with a private IP on its attachment, the container's awslogs stream carries its start line, DescribeTargetHealth for the registered ip target settles at TargetHealth.State == "unhealthy" with Reason == "Target.ResponseCodeMismatch" and Description == "Health checks failed with these codes: [404]" (fixed wording; the bracketed code list is the variable part taken from the observed health-check responses), the ALB then fails open and still serves that single unhealthy target with 200, and an empty target group answers HTTP 503.

Emulator: the process is killed at its 60 s harness budget with no assertion result — neither the task-RUNNING/private-IP leg, nor the awslogs start line, nor the unhealthy transition is observed. Nothing is refused; the registered target's reported health simply never changes and the ALB never answers at the DNSName it publishes.

Why: fail-open is the behavior a client depends on to keep serving during a bad health-check deployment, and the 503 of an empty group is how it detects the opposite. With neither observable, a client cannot distinguish "healthy", "unhealthy but still served" and "nothing registered" at all, and health-check configuration errors are invisible.

Fix: the ELBv2 target-health evaluator (it must actually probe the registered target's HealthCheckPath and record State/Reason/Description) and the listener forwarder that must answer on the published DNSName, together with the ECS awsvpc task placement that must give the task a RUNNING status and a private IP on its attachment.

Related already-open issues on this heading, which the replay report does not record as carrying this check's replay key: 20261209T114320Z-ecs-elbv2-logs-the-alb-fail-open-empty--r3.md, 20261111T010150Z-ecs-elbv2-logs-alb-fail-open-with-a-single-unhealthy-ecs.md and 20261108T200250Z-ecs-elbv2-logs-an-alb-fronted-awsvpc-fargate.md.

Traces: ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503.

## Evidence
[mismatch] ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503
Error: the check timed out: its process outlived its 60s budget and was killed

Scenario order: RunTask -> _await_task(..., {"RUNNING","STOPPED"}, timeout_s=720) and assert lastStatus == RUNNING -> private IP from the attachment -> awslogs stream and "<marker> httpd-start" line -> CreateTargetGroup(HealthCheckPath="/sim2real-no-such-path") + ALB + listener -> RegisterTargets(ip, 80) -> _poll_until(DescribeTargetHealth, State == "unhealthy", timeout_s=420) -> assert Reason == "Target.ResponseCodeMismatch" and Description == "Health checks failed with these codes: [404]" -> the ALB must still answer 200, and an empty group 503.

Expected (AWS): the unhealthy state with exactly that Reason and Description appears, the ALB fails open with 200, and the empty target group returns 503.
Actual (emulator): the check is killed at its budget; none of those observables is produced.

The task ARN, IP, marker and generated names in the recording are per-run values and are not requirements.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. RunTask a standalone awsvpc task serving HTTP on :80 with an awslogs log configuration; poll DescribeTasks until lastStatus RUNNING and read the private IP from its attachment.
3. CreateTargetGroup (target-type ip) with HealthCheckPath="/sim2real-no-such-path", CreateLoadBalancer (application) and CreateListener forwarding to it, then RegisterTargets with that IP on port 80.
4. Poll DescribeTargetHealth for the target.
   -> AWS: State becomes "unhealthy" with Reason "Target.ResponseCodeMismatch" and Description "Health checks failed with these codes: [404]"; a GET at the ALB DNSName still returns 200 (fail open), and the same ALB with an empty target group returns 503.
   -> Emulator: the state never changes and the DNSName serves nothing; the check is killed with no verdict.
5. Re-replay ecs__elbv2__logs.alb-unhealthy-only-target-fails-open-empty-group-returns-503.
