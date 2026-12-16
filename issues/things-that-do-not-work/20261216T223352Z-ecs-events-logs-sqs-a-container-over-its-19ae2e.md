Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: d1413f9d0686d70d0c4ae7461f0f7219bb4a1568

# ecs__events__logs__sqs: a container over its container-level memory limit is never OOM-killed, so neither DescribeTasks nor the Task State Change event carries the OOM reason

> _Note: this issue was identified against the code base at commit `d1413f9d0686d70d0c4ae7461f0f7219bb4a1568`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: a container that allocates past its container-level hard memory limit is never killed and the task never settles to STOPPED, so the OOM stop reason appears neither on the ECS API view nor in any 'ECS Task State Change' event.

AWS: recorded behavior only for the kill itself; the model fixes the fields it must land in — Smithy: Container.exitCode ("The exit code returned from the container"), Container.reason ("A short (1024 max characters) human-readable string to provide additional details about a running or stopped container"), Task.stoppedReason, Task.stopCode, and Task.version, whose documentation states the API's task version can be compared with "the version reported in CloudWatch Events for the task (inside the detail object)" — i.e. the API view and the event view are the same record. On AWS a container exceeding its containerDefinitions[].memory hard limit is OOM-killed: DescribeTasks reports exitCode 137 with the container-level OutOfMemoryError reason, the task reaches lastStatus STOPPED, and every 'ECS Task State Change' event published for that stop carries the SAME reason text in its detail, while an identical under-limit control container exits 0.

Emulator: the check is killed at the harness budget — 'the check timed out: its process outlived its 60s budget and was killed'. Two tasks are started on one cluster from one task definition (a victim whose command doubles a 1 MiB string 10 times, targeting ~1 GiB against a container memory limit below the task memory, and a control targeting ~16 MiB); the check then awaits lastStatus STOPPED for each. Neither task settles, so exitCode 137 / the OOM reason is never read from DescribeTasks and no Task State Change event carrying it is ever drained from the rule's SQS queue. Both the matching rule (scoped to the subject cluster) and the one-field-different near-miss rule (scoped to an empty second cluster) stay empty.

Why: a consumer that diagnoses failed tasks from the event stream — alerting on OOM kills, autoscaling memory, or reconciling the event detail against DescribeTasks via Task.version — sees nothing at all: the task neither stops nor explains itself, and a memory misconfiguration is silently indistinguishable from a healthy run.

Fix: the ECS task/container lifecycle for a memory-limit kill (enforcing the container-level hard limit, setting Container.exitCode/Container.reason and Task.stoppedReason/stopCode, and advancing lastStatus to STOPPED) and the 'ECS Task State Change' event publisher that must carry the same reason in its detail.

Related open issues, which do NOT carry this check's replay key: 20261216T202848Z-ecs-events-logs-sqs-an-oom-killed-container.md, 20261216T175229Z-ecs-events-logs-sqs-a-container-over-its-7029fc.md and 20261111T030649Z-ecs-events-logs-sqs-an-oom-killed-ecs.md. This filing exists to bind the replay key of the failing check above.

Traces: the failing check listed in trace_ids.

## Evidence
Expected: the victim container is OOM-killed — DescribeTasks reports exitCode 137 with the OutOfMemoryError container reason and the task at lastStatus STOPPED — and every 'ECS Task State Change' event delivered to the matching rule's queue carries the same reason in its detail, while the under-limit control exits 0 and the near-miss rule's queue stays empty.
Actual: 'the check timed out: its process outlived its 60s budget and was killed'. Neither task reaches STOPPED, so no exitCode/reason is ever observed and no Task State Change event is delivered; the assertion 'an OOM-killed container must report exit code 137' is never reached.

## Steps to Reproduce
1. CreateCluster (subject) and a second empty cluster (for the one-field-different near-miss rule); CreateLogGroup and an execution role with logs permissions.
2. RegisterTaskDefinition (awsvpc/FARGATE, task memory above the container's) with containerDefinitions[0].memory set to a hard limit well below the task memory and awslogs logging.
3. PutRule for source aws.ecs / detail-type 'ECS Task State Change' scoped to each cluster, with an SQS queue target.
4. RunTask twice: a victim whose command allocates past the container limit and a control that stays under it.
5. Wait for lastStatus STOPPED on both and read Container.exitCode/reason, then drain the queues — the task never stops and no event arrives, and the check is killed at its budget.
