Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 0b1db9f8c813fdc640df1b5ff5e67334931229cd

# ecs__events__logs__sqs: a Fargate container over its container-level memory limit never settles into a STOPPED task, so the OOM kill is never observable and the check is killed at its budget

> _Note: this issue was identified against the code base at commit `0b1db9f8c813fdc640df1b5ff5e67334931229cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
Cause 1 of 1: the container-level memory limit is never enforced and the task never settles to a graded STOPPED state, so neither DescribeTasks nor the EventBridge 'ECS Task State Change' detail ever carries the OOM kill, and the check never reaches a verdict.

AWS: recorded behavior only for the kill itself (AWS docs: 'Amazon ECS task events' / stopped-task error codes). On AWS, a container whose awk allocation exceeds the container definition's hard `memory` limit (512 MiB inside a task with more memory) is OOM-killed: DescribeTasks reports the container with exitCode 137 and the ECS reason sentence for an out-of-memory kill, the task with stopCode EssentialContainerExited and stoppedReason 'Essential container in task exited', and the awslogs stream shows the allocation started (ALLOC_START) but never completed (no ALLOC_DONE / LEN=). The identical fields appear in every STOPPED 'ECS Task State Change' event delivered to a rule scoped to that cluster, while an under-limit control task exits 0 and carries NO container reason at all. Smithy (com.amazonaws.ecs): Container.exitCode (BoxedInteger), Container.reason ('A short (1024 max characters) human-readable string to provide additional details about a running or stopped container'), Task.stopCode (TaskStopCode enum), Task.stoppedReason, Task.lastStatus.

Emulator: the check reaches no verdict — 'the check timed out: its process outlived its 60s budget and was killed'. Nothing was graded: the run never got past waiting for the two RunTask tasks to reach lastStatus STOPPED (and then for their awslogs lines and their Task State Change events), so the emulator never produced a settled task whose container fields could be compared at all.

Why: a client cannot tell an OOM kill from any other stop. Workloads that are supposed to be killed for exceeding their container memory limit either never stop or stop with no exitCode/reason, so retry logic, alarms and dashboards keyed on exitCode 137 or on the OOM reason text see nothing; and the cross-surface agreement AWS guarantees (the same reason on DescribeTasks and in the event detail) cannot hold because neither surface is populated.

Fix: the ECS task runtime/lifecycle (container memory-limit enforcement, the transition to STOPPED with the container's exitCode and reason, Task.stopCode/stoppedReason) and the Task State Change event emission that must copy those container fields into the EventBridge detail. Several open issues describe neighbouring symptoms (20261216T220230Z-ecs-events-logs-sqs-a-container-killed-for.md, 20261216T202848Z-ecs-events-logs-sqs-an-oom-killed-container.md, 20261216T175229Z-ecs-events-logs-sqs-a-container-over-its-7029fc.md) but none carries this check's replay key, so this check is still ungated.

Traces: ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail.

## Evidence
Expected: both tasks reach lastStatus STOPPED; the victim reports container exitCode 137 with the ECS out-of-memory reason, stopCode EssentialContainerExited and stoppedReason 'Essential container in task exited'; its awslogs stream has ALLOC_START and no ALLOC_DONE/LEN=; every STOPPED Task State Change event delivered to the matching rule carries the same exitCode and reason; the control task exits 0 with no container reason, and the rule scoped to the other cluster receives nothing.

Actual (replay report, verdict mismatch): 'Error: the check timed out: its process outlived its 60s budget and was killed' — the run never left its wait for the tasks to settle, so no DescribeTasks field and no event detail was ever graded.

## Steps to Reproduce
1. Create two ECS clusters (subject and an empty one) and an awslogs log group; register a FARGATE task definition with a container whose hard `memory` is below the task's `memory` and an awslogs logConfiguration.
2. Create two EventBridge rules on {"source":["aws.ecs"],"detail-type":["ECS Task State Change"]} differing only in detail.clusterArn, each with its own SQS target.
3. RunTask twice in the subject cluster: a victim whose command allocates far more than the container limit and a control that allocates well under it.
4. Poll DescribeTasks for lastStatus STOPPED on both tasks.
5. Observe that the tasks never settle; the check is killed at its 60 s budget before any container exitCode/reason, log line or Task State Change event can be read.
