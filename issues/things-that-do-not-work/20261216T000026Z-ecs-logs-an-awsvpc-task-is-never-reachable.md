Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs.deep-ecs-guest-identity-awsvpc-task-reachable-on-its-eni-ip-only-while-its-sg-allows-it
Issue-Key: ecs__logs.deep-ecs-guest-identity-awsvpc-task-reachable-on-its-eni-ip-only-while-its-sg-allows-it|_poll#3|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: b68b44f8776c6c980f73bdfded705ce8f60fdeca

# ecs__logs: an awsvpc task is never reachable on its ENI address — the guest-identity/security-group reachability check never converges and is killed at the 60s cap (1 cause)

> _Note: this issue was identified against the code base at commit `b68b44f8776c6c980f73bdfded705ce8f60fdeca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: an awsvpc-mode ECS task neither answers on its own ENI address nor has its security group enforced against other tasks, so the whole reachability workflow (server task serving a nonce on its ENI IP, client tasks probing it, ingress revoke/re-authorize changing delivery) never produces an observable effect.

AWS: tasks in awsvpc network mode each get their own elastic network interface. Smithy: Attachment of type ElasticNetworkInterface carries the task's NetworkInterface{attachmentId, privateIpv4Address} — "An object representing the elastic network interface for tasks that use the awsvpc network mode" — and the container's own ECS_CONTAINER_METADATA_URI_V4 document reports that same address under Networks[].IPv4Addresses. A container listening on containerPort is reachable at that private IPv4 address from another task in the VPC exactly when the server task's security group permits it: with an ingress rule referencing the client's group the TCP connection completes, and after RevokeSecurityGroupIngress of that one rule the client's SYNs are silently DROPPED (connections time out, they are not refused), while a second client whose rule was untouched keeps getting through; AuthorizeSecurityGroupIngress restores delivery. Recorded behavior only for the per-probe log lines, which are the check's observation channel.

Emulator: the check is killed by the harness at the 60s cap with "Check timed out after 60.0s". One of the bounded waits early in the body never converges — the server task reaching RUNNING with a usable per-task privateIPv4Address, its metadata/serving output reaching the awslogs stream, or the client tasks' probes ever succeeding against that address — so the body never reaches the security-group revoke/re-authorize legs at all and no reachability transition is ever observed.

Why: a client that relies on task-to-task networking gets an emulator where an awsvpc task is never actually reachable and its security group never decides anything. Network-dependent workloads hang instead of failing, over-permissive and under-permissive security groups are indistinguishable (a revoked rule can neither be shown to drop traffic nor be shown to refuse it), and the per-task ENI address a guest reports about itself cannot be trusted.

Fix: the awsvpc task lifecycle and ENI attachment in the RunTask/DescribeTasks handler and task state (a real, distinct privateIpv4Address per task), the container runtime's listening-socket data plane for that address, and the EC2 security-group enforcement path that must gate task-to-task TCP and react to AuthorizeSecurityGroupIngress / RevokeSecurityGroupIngress. Related open issues name adjacent causes but do not cover this check: 20261104T062603Z-ecs-logs-the-awslogs-driver-never-delivers-awsvpc.md, 20261105T143800Z-ec2-ecs-an-awsvpc-task-s-attachment-names.md (synthetic eni- ids), 20261111T010150Z-ecs-logs-service-connect-discovery-is-never-reachable.md and 20261108T200250Z-ecs-elbv2-logs-an-alb-fronted-awsvpc-fargate.md (the same never-converges shape for ALB-fronted services).

Traces: ecs__logs.deep-ecs-guest-identity-awsvpc-task-reachable-on-its-eni-ip-only-while-its-sg-allows-it.

## Evidence
Expected (AWS): a server task launched in awsvpc mode with security group sg_srv (ingress on the container port from sg_a and sg_b) reaches RUNNING with its own Attachment.NetworkInterface.privateIpv4Address; the guest's ECS_CONTAINER_METADATA_URI_V4 Networks[].IPv4Addresses equals that address; two client tasks on sg_a and sg_b both fetch the nonce from <srv_ip>:8080 and the server logs their distinct ENI addresses; after RevokeSecurityGroupIngress of sg_a's rule, client A's probes fail as timeouts (dropped SYNs, never a refusal) while client B keeps succeeding; re-authorizing sg_a restores A's successes.

Actual (emulator): "Error: Check timed out after 60.0s". The check is killed before any reachability observation: no server metadata line, no successful client probe, and the revoke/re-authorize legs never execute, so neither the drop-vs-refuse distinction nor the untouched-client control is ever exercised.

## Steps to Reproduce
1. Create a VPC with an IGW and a public subnet, and three security groups sg_a, sg_b, sg_srv; AuthorizeSecurityGroupIngress on sg_srv for tcp/8080 from sg_a and sg_b.
2. Create an ECS cluster and a CloudWatch Logs group; RegisterTaskDefinition for a server container that serves a nonce on 0.0.0.0:8080 and for a client container that GETs http://$SERVER_IP:8080/ every 2s, both with awslogs logConfiguration.
3. RunTask the server with awsvpcConfiguration (subnet, sg_srv); read its privateIPv4Address from the task's ElasticNetworkInterface attachment.
4. RunTask two clients with sg_a and sg_b, passing SERVER_IP as a container override.
5. Poll the awslogs streams for the server's metadata line and for client probe results; observe nothing converges and the check is killed at the 60s harness cap, so the subsequent RevokeSecurityGroupIngress / AuthorizeSecurityGroupIngress legs never run.
