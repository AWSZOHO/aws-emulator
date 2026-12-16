Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 75d3526384c1a2aa9a14f5e77208c627638e798c

# ecs__events__logs__sqs: a container over its container-level memory limit is never OOM-killed, so no OutOfMemoryError reason reaches DescribeTasks or the Task State Change detail

> _Note: this issue was identified against the code base at commit `75d3526384c1a2aa9a14f5e77208c627638e798c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition

## Description
Cause 1 of 1: a Fargate container whose memory usage exceeds the container-level `memory` hard limit is never OOM-killed, and no STOPPED 'ECS Task State Change' event carrying the kill reason reaches the EventBridge rule's SQS target, so the OOM differential against an under-limit control never reaches a verdict.

AWS: recorded behavior only for the exact reason string (the ECS Smithy model types Container.reason as a free-form string and does not enumerate OOM text); AWS documents the behavior at https://docs.aws.amazon.com/AmazonECS/latest/developerguide/ecs_task_events.html — a container exceeding its container-level hard memory limit is killed by the kernel, its Container entry in DescribeTasks carries a non-zero exitCode and a reason naming an out-of-memory kill, the task reaches lastStatus STOPPED, and every 'ECS Task State Change' event emitted for that STOPPED transition carries the SAME exact reason string in detail.containers[].reason. An identical container staying under its limit exits 0 with no such reason. The reason text is fixed wording from ECS with the container's own identifiers as its variable parts; the matching rule (scoped to the subject cluster ARN) receives these events and a rule differing only in its cluster ARN receives none.

Emulator: the container is never OOM-killed. DescribeTasks never reports the kill (the companion open issue recorded exitCode 127 and no reason), no STOPPED Task State Change event is delivered to the matching rule's SQS queue, and the check — which polls DescribeTasks and ReceiveMessage until the subject settles — is killed at its 60s process budget with nothing graded, so neither the reason-equality assertion nor the near-miss (empty 'other' cluster rule must receive nothing) is evaluated.

Why: a client cannot detect or diagnose out-of-memory task failures at all: the single most common Fargate failure mode reports as something else (or as nothing), alarming and remediation wired to the OOM reason never fire, and because the Task State Change event never arrives, event-driven remediation built on detail.containers[].reason is silently dead.

Fix: the ECS container-runtime/task-lifecycle state that must enforce the container-level `memory` hard limit and record the OOM kill (exitCode + reason) on the Container, and the ECS task-state-change event emission that must carry that same reason into the 'ECS Task State Change' detail delivered to EventBridge.

Related open issues that do NOT carry this check's replay key: 20261111T030649Z-ecs-events-logs-sqs-an-oom-killed-ecs.md and 20261216T161935Z-ecs-events-logs-sqs-a-container-over-its.md describe the same area; this check was not marked as owned by either, so it is filed here and those two are named for the fixer.

Traces: ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail.

## Evidence
Expected (AWS): the over-limit container is OOM-killed — DescribeTasks shows the task STOPPED with a non-zero container exitCode and a reason naming the out-of-memory kill, and every 'ECS Task State Change' event delivered to the rule scoped to the subject cluster ARN repeats that identical reason in detail.containers[].reason; the rule scoped to the empty 'other' cluster receives nothing, and the under-limit control container exits 0 with no reason.
Actual (emulator): the container is never killed for exceeding its container-level memory limit, no STOPPED Task State Change event is delivered to the matching SQS queue, and the check never settles: 'the check timed out: its process outlived its 60s budget and was killed'.

## Steps to Reproduce
1. Create two ECS clusters (subject and an empty 'other'), a log group and an execution role.
2. RegisterTaskDefinition (awsvpc/FARGATE) with task-level memory above the container-level `memory` hard limit, one container 'app' using the awslogs driver.
3. PutRule twice with pattern {"source":["aws.ecs"],"detail-type":["ECS Task State Change"]} scoped by clusterArn to the subject and to the 'other' cluster, each with an SQS target.
4. RunTask with a containerOverrides command that allocates past the container memory limit; run an identical under-limit control.
5. Poll DescribeTasks for the STOPPED task's container exitCode/reason and ReceiveMessage on the matching queue for the Task State Change event: neither the OOM reason nor the event ever appears.
