Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: f7d85b1fe24152297bf03ad6fd6c413141500f86

# ec2__ecs__elbv2: a Fargate service task in isolated subnets never reaches STOPPED with TaskFailedToStart/CannotPullContainerError, so the scaling-up scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `f7d85b1fe24152297bf03ad6fd6c413141500f86`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
Cause 1 of 1: a task placed in subnets with no route to the internet never settles into a STOPPED pull failure, so the check polls until the runner kills it at its 60s budget.
  AWS: Smithy (ecs) — Task.stopCode is TaskStopCode, whose values include `TaskFailedToStart`, and Task.stoppedReason is a free-form string. Recorded behavior: a Fargate task whose task definition pulls a public-registry image (public.ecr.aws/.../nginx) into subnets with no internet egress cannot pull; ECS stops it, ListTasks(desiredStatus=STOPPED) returns it, DescribeTasks reports lastStatus STOPPED, stopCode `TaskFailedToStart` and a stoppedReason beginning `CannotPullContainerError`, the service stays desiredCount 1 / runningCount 0, and the ALB target group never reports a `healthy` target. The identical definition launched into a public subnet with an IGW route reaches RUNNING.
  Emulator: nothing in that sequence is observed inside the whole 60s wall clock. The check polls ListTasks/DescribeTasks for the service's first STOPPED task (its own deadline is 720s, 15s apart) and is killed mid-poll — `the check timed out: its process outlived its 60s budget and was killed` — so the emulator produced no STOPPED task at all for the isolated-subnet service, and the scenario never gets as far as asserting stopCode, stoppedReason, the frozen desired/running counts, or the target-health states. Hypothesis: tasks are placed and settled without regard to the subnets' egress, so a task that real ECS fails to start either stays non-terminal or goes RUNNING; nothing in the replay output states this, only that the terminal state never arrives.
  Why: a client that watches for TaskFailedToStart/CannotPullContainerError to diagnose a misconfigured private subnet (no NAT/IGW, no VPC endpoints) never sees the failure — it either waits forever for a task that never stops or, worse, believes a task that cannot pull its image is serving traffic behind the load balancer.
  Fix: the ECS task lifecycle in state — the placement/settling path for awsvpc Fargate tasks must resolve the task's image pull against the networkConfiguration it was given and drive the task to STOPPED with stopCode `TaskFailedToStart` and a `CannotPullContainerError…` stoppedReason when the subnets offer no path to the registry, leaving the service's runningCount at 0 and registering no target.
  Traces: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.

## Evidence
Check ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.
Expected: after UpdateService(desiredCount=1) on a service in isolated subnets, ListTasks(desiredStatus=STOPPED)+DescribeTasks yields a task with lastStatus STOPPED, stopCode `TaskFailedToStart`, stoppedReason starting `CannotPullContainerError`; DescribeServices reports desiredCount/runningCount 1/0; DescribeTargetHealth never reports state `healthy`; the public-subnet twin RunTask reaches RUNNING.
Actual: `the check timed out: its process outlived its 60s budget and was killed` while polling `the service's first task stopped` — no STOPPED task is ever returned, so none of the above assertions is reached.

## Steps to Reproduce
1. Build the estate: a VPC, isolated subnets with no IGW/NAT route, an ALB with a target group, and an ECS service (Fargate, awsvpc, image public.ecr.aws/docker/library/nginx:1.30) at desiredCount 0 registered with that target group.
2. Add a public subnet (IGW + 0.0.0.0/0 route) and RunTask the same task definition into it as a control.
3. UpdateService(cluster, service, desiredCount=1) for the isolated service.
4. Poll ListTasks(cluster, serviceName, desiredStatus='STOPPED') and DescribeTasks for a task with lastStatus STOPPED.
5. Observe that no task ever reaches STOPPED (the poll runs until the runner kills the check), where AWS stops it with stopCode TaskFailedToStart / stoppedReason CannotPullContainerError.
6. Replay: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers.
