Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# ecs__events__logs__sqs: a container over its container-level memory limit is never OOM-killed and no STOPPED Task State Change event is published

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
Cause 1 of 1: a Fargate container whose allocation exceeds its container-level `memory` hard limit is never OOM-killed and the task never settles into a STOPPED state, so neither DescribeTasks nor an 'ECS Task State Change' event ever carries the OOM stop reason.

Failing check ids for this cause: ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail

AWS: a container definition's `memory` is a hard limit; a process that exceeds it is killed and ECS reports the kill on both of its surfaces with the same text. Smithy (com.amazonaws.ecs): Container.exitCode -> BoxedInteger "The exit code returned from the container"; Container.reason -> String "A short (1024 max characters) human-readable string to provide additional details about a running or stopped container"; Task.stopCode -> TaskStopCode, an enum whose values are TaskFailedToStart, EssentialContainerExited, UserInitiated, ServiceSchedulerInitiated, SpotInterruption, TerminationNotice, InfrastructureHealth; Task.stoppedReason -> String "The reason that the task was stopped"; Task.lastStatus -> String "The last known status for the task". Recorded behavior (per the check's assertions and https://docs.aws.amazon.com/AmazonECS/latest/developerguide/ecs_task_events.html): the OOM-killed container reports exitCode 137 and reason exactly "OutOfMemoryError: container killed due to memory usage" (fixed text, lower-case "container", no variable part); the task reports stopCode "EssentialContainerExited" and stoppedReason exactly "Essential container in task exited" (fixed text). An under-limit control container on the same image, command and log configuration exits 0 and carries NO reason at all. The same reason string and exitCode appear again inside the 'ECS Task State Change' event detail (detail.containers[].exitCode, detail.containers[].reason, detail.stopCode, detail.lastStatus=STOPPED) delivered to a matching EventBridge rule; the control task's event carries its own exitCode 0 and no container reason. A rule differing only in detail.clusterArn receives nothing.

Emulator: the check creates two clusters, a log group, an execution role, two EventBridge rule/SQS-queue pairs, registers a task definition with task memory 1024 and container-level memory 512, and runs a victim task (awk doubling a 1 MiB string 10 times, targeting 1 GiB) and an under-limit control (4 doublings, 16 MiB). It then waits for both tasks to reach a STOPPED lastStatus. That wait never completes: the check is killed at its 60s budget ("the check timed out: its process outlived its 60s budget and was killed"), so none of the OOM assertions — exitCode 137, reason "OutOfMemoryError: container killed due to memory usage", stopCode EssentialContainerExited, stoppedReason "Essential container in task exited", the awslogs ALLOC_START/ALLOC_DONE/LEN= differential, the Task State Change event bodies on the matching queue, or the silence of the other-cluster rule — is ever evaluated. Since the emulator answers API calls with no provisioning latency, a task that was going to settle at all would have settled inside the first polls; the wait instead spins for the whole budget.

Why: a client that relies on a container memory limit gets no enforcement and no terminal task: the task never stops, DescribeTasks never reports exitCode/reason/stopCode/stoppedReason, and no 'ECS Task State Change' event is ever delivered. Any consumer built on those events (alerting on OOM kills, retry-on-137 logic, deployment gates that wait for a task to stop) hangs forever instead of seeing the kill, and the cross-surface agreement between DescribeTasks and the event detail — the whole point of the event stream — cannot be relied on.

Fix: the ECS task runtime/state machine (container memory-limit enforcement and the PENDING -> RUNNING -> STOPPED transition that sets Container.exitCode, Container.reason, Task.stopCode and Task.stoppedReason) and the ECS -> EventBridge 'ECS Task State Change' publisher that must mirror those same per-container values into detail.containers[]. The open issues 20261216T202848Z-ecs-events-logs-sqs-an-oom-killed-container.md, 20261216T220230Z-ecs-events-logs-sqs-a-container-killed-for.md, 20261216T231223Z-ecs-events-logs-sqs-a-fargate-container-over.md, 20261216T223352Z-ecs-events-logs-sqs-a-container-over-its-19ae2e.md, 20261216T175229Z-ecs-events-logs-sqs-a-container-over-its-7029fc.md and 20261216T161935Z-ecs-events-logs-sqs-a-container-over-its.md describe the same area, but the suite does not record this check as owned by any of them, so it is filed here.

Traces: see trace_ids.

## Evidence
Expected (AWS): the victim task reaches lastStatus STOPPED with containers[0].exitCode 137 and containers[0].reason exactly "OutOfMemoryError: container killed due to memory usage", stopCode "EssentialContainerExited" and stoppedReason exactly "Essential container in task exited"; the control task reaches STOPPED with exitCode 0 and no reason; at least one 'ECS Task State Change' event per task reaches the cluster-scoped rule's queue carrying detail.lastStatus=STOPPED, detail.stopCode=EssentialContainerExited and the same containers[].exitCode/reason; a rule differing only in detail.clusterArn receives nothing.

Actual (emulator): RegisterTaskDefinition, RunTask, PutRule and the SQS wiring all succeed, but neither task ever reaches lastStatus STOPPED, so the check never leaves its _await_stopped wait and is killed: "Error: the check timed out: its process outlived its 60s budget and was killed". No exitCode, reason, stopCode or stoppedReason is ever observed and no 'ECS Task State Change' event is delivered to either queue.

## Steps to Reproduce
1. ecs:CreateCluster twice (a subject cluster and an empty sibling); logs:CreateLogGroup; iam:CreateRole for an execution role with ecr:* read and logs:CreateLogStream/PutLogEvents.
2. events:PutRule + sqs:CreateQueue + events:PutTargets for two rules on {"source":["aws.ecs"],"detail-type":["ECS Task State Change"]}, one scoped to detail.clusterArn of the subject cluster and one to the sibling.
3. ecs:RegisterTaskDefinition with networkMode=awsvpc, requiresCompatibilities=[FARGATE], cpu=256, task memory="1024", one essential container with container-level memory=512 and an awslogs logConfiguration.
4. ecs:RunTask twice on the subject cluster with awsvpcConfiguration: a victim whose command allocates ~1 GiB and a control that allocates 16 MiB.
5. Poll ecs:DescribeTasks for both tasks until lastStatus == "STOPPED". Observe neither task ever reaches STOPPED.
6. Poll both SQS queues; observe no 'ECS Task State Change' message arrives.
7. Replay check ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail to confirm.
