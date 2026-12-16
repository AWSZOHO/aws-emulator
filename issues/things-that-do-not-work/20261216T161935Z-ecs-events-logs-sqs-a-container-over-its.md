Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: f13c9ffd9ac688682750734e00fb598299bd77e1

# ecs__events__logs__sqs: a container over its memory limit is never OOM-killed, so neither DescribeTasks nor the Task State Change detail carries the OOM reason

> _Note: this issue was identified against the code base at commit `f13c9ffd9ac688682750734e00fb598299bd77e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
Cause 1 of 1 — a Fargate container whose container-level `memory` hard limit is below what its command allocates is never killed, so no STOPPED task with the OOM reason is produced for DescribeTasks or for the EventBridge 'ECS Task State Change' detail, and the check is killed at its budget with no assertion result. Failing check: ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail.

AWS: Smithy (services/service-com-amazonaws-ecs-amazonec2containerservicev20141113) Container$exitCode ("The exit code returned from the container"), Container$reason ("A short (1024 max characters) human-readable string to provide additional details about a running or stopped container"), Task$stopCode and Task$stoppedReason; AWS documents the event in https://docs.aws.amazon.com/AmazonECS/latest/developerguide/ecs_task_events.html. On AWS the recording completes: the over-limit container is killed, DescribeTasks reports exitCode 137 with the container `reason` carrying ECS's OOM sentence (fixed wording, not Docker's "OOMKilled" vocabulary), Task$stopCode "EssentialContainerExited" and Task$stoppedReason exactly "Essential container in task exited"; the same reason appears verbatim in every STOPPED Task State Change event delivered to the subscribing rule's SQS target, while an under-limit control task of the same family exits 0 with NO container reason.

Emulator: the check is killed at its 60 s harness budget before any assertion evaluates — the victim and control tasks never settle into a STOPPED state carrying these fields, the awslogs lines that prove the allocation started and was interrupted never arrive, and no Task State Change event reaches the queue. No operation is refused; nothing enforces the container memory limit and nothing publishes the terminal state.

Why: OOM is the failure a client must be able to distinguish from an ordinary non-zero exit — exitCode 137 plus the OOM reason is what drives memory right-sizing, alarms and automated restarts. With the limit unenforced and the terminal reason absent (and absent from the event stream too), an over-provisioned container looks identical to a healthy one, and event-driven remediation never fires.

Fix: the ECS container runtime/limit enforcement (the component that applies containerDefinitions[].memory and terminates the process when it is exceeded) plus the task-state writer that sets Container$exitCode/reason and Task$stopCode/stoppedReason, and the ECS -> EventBridge task-state-change publisher that must carry the same reason into the event detail.

Related already-open issues on this heading, which the replay report does not record as carrying this check's replay key: 20261111T030649Z-ecs-events-logs-sqs-an-oom-killed-ecs.md and 20261104T062603Z-ecs-events-logs-sqs-a-container-oom-kill.md.

Traces: ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail.

## Evidence
[mismatch] ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail
Error: the check timed out: its process outlived its 60s budget and was killed

The check registers one task definition with a container-level `memory` hard limit below the task memory, runs a victim task whose awk command doubles a 1 MiB string 10 times (targeting 1 GiB) and a control that doubles 4 times (16 MiB), awaits both STOPPED, then asserts:
  container exitCode == 137; container reason == the exact ECS OOM sentence; task stopCode == "EssentialContainerExited"; task stoppedReason == "Essential container in task exited"; the victim's awslogs show ALLOC_START but neither ALLOC_DONE nor LEN=; the control exits 0 with NO reason; and the matching EventBridge rule's SQS queue receives a STOPPED Task State Change whose detail repeats the same reason, while the rule differing in exactly one pattern field receives nothing.

Expected (AWS): all of the above hold.
Actual (emulator): the process is killed at its budget with none of those assertions evaluated — no OOM kill, no terminal reason and no task-state-change delivery is observed.

The cluster/queue/task names and ARNs in the recording are per-run values, not requirements; the required strings are exitCode 137, stopCode "EssentialContainerExited" and stoppedReason "Essential container in task exited".

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Create two clusters, a log group, an execution role, and two EventBridge rules on 'ECS Task State Change' (one scoped to each cluster) each with an SQS target.
3. RegisterTaskDefinition (FARGATE/awsvpc) with task memory above a container-level `memory` hard limit (e.g. task 1024, container 512) and a command that allocates far beyond the container limit.
4. RunTask the over-limit victim and an under-limit control in the first cluster, then poll DescribeTasks until both are STOPPED.
   -> AWS: the victim reports exitCode 137, the ECS OOM reason on the container, stopCode "EssentialContainerExited" and stoppedReason "Essential container in task exited"; the control exits 0 with no reason; the matching rule's queue receives the STOPPED event carrying the same reason and the other queue stays empty.
   -> Emulator: the limit is not enforced, no terminal OOM state is recorded and no event is delivered.
5. Re-replay ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail.
