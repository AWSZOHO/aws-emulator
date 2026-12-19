Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 13c6b13b154b7bb758a8888d1c844db07719aa0a

# ec2__ecs__elbv2: scaling the isolated-subnet service up reaches no verdict — the no-egress pull failure and its public twin are never observed before the 60 s budget

> _Note: this issue was identified against the code base at commit `13c6b13b154b7bb758a8888d1c844db07719aa0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateService

## Description
One cause.

Cause 1 of 1: the isolated-subnet scale-up differential produces no gradable answer. Failing check id: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.

AWS: recorded behaviour only (the ECS model declares no error or status wording for this path). UpdateService(desiredCount=1) on a service whose tasks run in subnets with no egress starts a task that cannot pull its image: ListTasks(desiredStatus=STOPPED)+DescribeTasks report a task with lastStatus 'STOPPED', stopCode 'TaskFailedToStart' and a stoppedReason beginning with 'CannotPullContainerError' (the fixed prefix; its remainder names the image and the pull failure). DescribeServices then reports desiredCount 1 and runningCount 0, and DescribeTargetHealth for the service's target group never reports a target in state 'healthy', because nothing ever ran. The identical task definition launched by RunTask into a public subnet (IGW + 0.0.0.0/0 route) reaches lastStatus 'RUNNING'.

Emulator: the check reaches no assertion. The replay reports only "the check timed out: its process outlived its 60s budget and was killed" — no STOPPED task, no stopCode/stoppedReason, no desired/running counts and no target-health states were captured.

Why: a client cannot distinguish 'my task failed to start because the subnet has no egress' from 'my task is still coming up'. The whole negative/positive differential — an isolated service that never serves and a public twin that does — is unobservable, so no deployment-health logic built on stopCode/stoppedReason or on target health can be exercised.

Hypothesis: a task placed in the isolated subnets never becomes terminal (no STOPPED task with a pull failure is ever produced) and/or the public twin never reaches RUNNING, so the first poll runs until the process is killed.

Fix: the ECS task lifecycle/state machine behind UpdateService and RunTask (the path that must drive a task that cannot pull its image to STOPPED with stopCode TaskFailedToStart and a CannotPullContainerError stoppedReason, and a task with egress to RUNNING), plus the ELBv2 target-health read for the service's target group.

Related open issue (similar, but it does NOT carry this check's replay key, so it does not cover it): 20261218T111255Z-ec2-ecs-elbv2-scaling-the-isolated-subnet-service.md.

Traces: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.

## Evidence
Expected: after UpdateService(desiredCount=1) on the isolated-subnet service, DescribeTasks reports lastStatus 'STOPPED', stopCode 'TaskFailedToStart' and stoppedReason starting 'CannotPullContainerError'; DescribeServices reports (desiredCount, runningCount) == (1, 0); DescribeTargetHealth never reports 'healthy'; the public-subnet twin reaches lastStatus 'RUNNING'.
Actual: nothing was captured — the suite reports '[mismatch] ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers / Error: the check timed out: its process outlived its 60s budget and was killed'.

## Steps to Reproduce
1. Stand up the ECS estate: cluster, rolling service in isolated (no-egress) subnets behind an ALB target group, desiredCount 0.
2. Create a public subnet in the same VPC: CreateInternetGateway, AttachInternetGateway, CreateRouteTable, CreateRoute(0.0.0.0/0 -> igw), CreateSubnet, AssociateRouteTable.
3. RunTask the same task definition into the public subnet (the twin).
4. UpdateService(cluster, service=rolling, desiredCount=1).
5. Poll ListTasks(desiredStatus=STOPPED)+DescribeTasks for the service's task and DescribeTargetHealth for its target group; then DescribeServices; then DescribeTasks for the twin.
Replay: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.
