Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: d19dad91d5dd56cb70c0395bf55107b93f63d1ca

# ec2__ecs__elbv2: scaling the isolated-subnet service up again reaches no verdict — the no-egress pull failure and its public twin are never observed

> _Note: this issue was identified against the code base at commit `d19dad91d5dd56cb70c0395bf55107b93f63d1ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
Cause 1 of 1: scaling a service whose tasks run in isolated (no-egress) subnets back up to desiredCount 1 never produces an observable stopped task, so the differential it measures — a pull failure in the isolated subnets versus the same task definition running in a public subnet — reaches no verdict at all inside the replay budget.

AWS:      recorded behavior only (the stop reason is agent-authored; no Smithy member constrains it). The recording shows the scaled-up task in the isolated subnets reaching lastStatus STOPPED with stopCode 'TaskFailedToStart' and a stoppedReason beginning with the fixed text 'CannotPullContainerError' (its remainder names the image and registry from the task definition), DescribeServices then reporting desiredCount 1 / runningCount 0, the target group never reporting a target in state 'healthy' while nothing runs, and the twin task of the SAME definition launched in a public subnet reaching lastStatus RUNNING.

Emulator: replay reports 'Error: the check timed out: its process outlived its 60s budget and was killed' — nothing in that sequence is served. The scenario's first graded wait is `_poll(_stopped, bool, timeout_s=_PULL_FAILURE_DEADLINE_S, interval_s=15, description="the service's first task stopped")`, i.e. DescribeTasks over the service's task ARNs filtered to lastStatus == 'STOPPED'; the budget is spent with that list still empty, so neither the stopCode/stoppedReason classification, nor the desired/running counts after a failed start, nor the public twin's RUNNING outcome is ever read. Hypothesis (neither the model nor the recording states it): a task that cannot pull in a subnet with no egress is left pending rather than being stopped with a pull failure, so the STOPPED state the scenario waits on never arrives. Open issues 20261219T002659Z-ec2-ecs-elbv2-scaling-the-isolated-subnet-service-b4519a.md and 20261218T111255Z-ec2-ecs-elbv2-scaling-the-isolated-subnet-service.md describe this same scenario but do not carry this check's current replay key (the suite marked it neither OWNED nor ALREADY FILED); a triager may merge this with them.

Why:     a client cannot tell a networking defect from a healthy rollout: a service scaled up into subnets with no registry egress neither serves traffic nor reports a failed start, so the task sits without a terminal state, DescribeTasks never explains why, and both human and automated rollout gates (wait for a stopped task, read its stoppedReason, roll back) hang instead of failing.

Fix:     the ECS task-start path for tasks that cannot reach their image registry — it must settle such a task to STOPPED with stopCode 'TaskFailedToStart' and a CannotPullContainerError stoppedReason instead of leaving it un-terminal, and the service's desiredCount/runningCount bookkeeping and target-group registration must reflect that no task is running.

Traces:  failing check ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers (verdict mismatch, process killed at the 60 s budget).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 875/1109 passed, 172 mismatched, 62 errored, bootstrap_signal false. Service heading `### ec2__ecs__elbv2`: 9/10 (90%), 1 failed; this check carries no OWNED / ALREADY FILED marker.

[mismatch] ec2__ecs__elbv2.ecsnt-scaling-the-isolated-service-up-stops-its-task-before-any-target-registers
  Expected (AWS): DescribeTasks shows the service's first task STOPPED with stopCode 'TaskFailedToStart' and stoppedReason starting 'CannotPullContainerError'; DescribeServices reports desiredCount/runningCount 1/0; no target ever reaches 'healthy'; the public-subnet twin of the same definition reaches RUNNING.
  Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed' — the wait for the first stopped task (`_poll(_stopped, bool, ...)`, probe = DescribeTasks filtered to lastStatus == 'STOPPED') never returns, so no assertion in the scenario is ever evaluated.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Stand up the estate: a VPC with public and isolated subnets (the isolated ones with no internet/NAT route and no registry endpoints), an ALB target group, and an ECS cluster.
3. CreateService ('rolling') with awsvpc networking in the isolated subnets on a task definition whose image must be pulled from a registry, then UpdateService desiredCount 1.
4. Poll ListTasks/DescribeTasks for the service until a task reports lastStatus 'STOPPED'. Observed: no task ever reaches STOPPED; the run is killed at its budget.
5. (Never reached) assert stopCode 'TaskFailedToStart' and stoppedReason starting 'CannotPullContainerError'; assert DescribeServices desired/running = 1/0; assert no target turned healthy; RunTask the same definition in a public subnet and assert it reaches RUNNING.
