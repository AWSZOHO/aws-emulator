Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: d1a844f83008eb0e659bedb46db4223a95e0a375

# ec2__ecs__elbv2: a Fargate service task in isolated subnets never reaches STOPPED with TaskFailedToStart/CannotPullContainerError, so the no-egress differential reaches no verdict

> _Note: this issue was identified against the code base at commit `d1a844f83008eb0e659bedb46db4223a95e0a375`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
Cause 1 of 1: a task placed by a service into subnets with no route to the internet never settles into a terminal pull failure, so the check polls ListTasks/DescribeTasks until the runner kills it.
  AWS: Smithy (ecs) — Task.stopCode targets com.amazonaws.ecs#TaskStopCode, whose values are TaskFailedToStart, EssentialContainerExited, UserInitiated, ServiceSchedulerInitiated, SpotInterruption, TerminationNotice, InfrastructureHealth; Task.stoppedReason is a free-form String. Recorded behavior: when an awsvpc Fargate task whose container image comes from a public registry is placed into subnets with no IGW/NAT route, ECS cannot pull the image and stops the task — ListTasks(desiredStatus='STOPPED') returns it, DescribeTasks reports lastStatus STOPPED with stopCode exactly `TaskFailedToStart` and a stoppedReason whose fixed leading text is `CannotPullContainerError` (the remainder is the variable registry/endpoint detail from the attempted pull); DescribeServices keeps desiredCount/runningCount at 1/0, and DescribeTargetHealth never reports a target in state `healthy`. The identical task definition launched into a public subnet with a 0.0.0.0/0 IGW route reaches lastStatus RUNNING.
  Emulator: none of that sequence is observed. After UpdateService(desiredCount=1) on the isolated service, the check polls for the service's first STOPPED task (its own deadline is 720s at 15s intervals) and is killed: `the check timed out: its process outlived its 60s budget and was killed`. No STOPPED task is ever returned, so the assertions on stopCode, stoppedReason, the frozen desired/running counts and the target-health states are never reached.
  Why: a client that diagnoses a misconfigured private subnet (no NAT/IGW, no VPC endpoints) by watching for stopCode TaskFailedToStart with a CannotPullContainerError stoppedReason never sees the failure — it waits indefinitely for a task that never stops, or concludes that a task which cannot pull its image is serving traffic behind the load balancer.
  Fix: the ECS task lifecycle in state — the placement/settling path for awsvpc Fargate tasks must resolve the image pull against the networkConfiguration the task was given and drive the task to STOPPED with stopCode `TaskFailedToStart` and a `CannotPullContainerError…` stoppedReason when the subnets offer no path to the registry, leaving the service runningCount at 0 and registering no ELBv2 target. Note: several open issues describe this same scenario (20261218T111255Z-ec2-ecs-elbv2-scaling-the-isolated-subnet-service.md, 20261219T102800Z-ec2-ecs-elbv2-scaling-an-isolated-ecs-service--r2.md, 20261219T150317Z-ec2-ecs-elbv2-a-fargate-service-task-in.md) and the suite still replays this check as failing, so it is filed again with its replay key.
  Traces: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.

## Evidence
Check ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.
Expected (AWS): after UpdateService(desiredCount=1) on a service in isolated subnets, ListTasks(desiredStatus='STOPPED') + DescribeTasks yield a task with lastStatus STOPPED, stopCode 'TaskFailedToStart' and stoppedReason starting 'CannotPullContainerError'; DescribeServices reports desiredCount/runningCount 1/0; DescribeTargetHealth never reports state 'healthy'; the public-subnet twin RunTask reaches lastStatus RUNNING.
Actual (emulator): `the check timed out: its process outlived its 60s budget and was killed` while polling 'the service's first task stopped' — DescribeTasks never reports a STOPPED task for the isolated service, so none of the assertions above is reached.

## Steps to Reproduce
1. Build the estate: a VPC, isolated subnets with no IGW/NAT route, an ALB with a target group, and a Fargate/awsvpc ECS service registered with that target group at desiredCount 0.
2. Add a public subnet (IGW + 0.0.0.0/0 route) and RunTask the same task definition into it as a control.
3. UpdateService(cluster, service, desiredCount=1) for the isolated service.
4. Poll ListTasks(cluster, serviceName, desiredStatus='STOPPED') and DescribeTasks for a task with lastStatus STOPPED.
5. Observe no task ever reaches STOPPED; AWS stops it with stopCode TaskFailedToStart and stoppedReason beginning 'CannotPullContainerError'.
6. Replay: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.
