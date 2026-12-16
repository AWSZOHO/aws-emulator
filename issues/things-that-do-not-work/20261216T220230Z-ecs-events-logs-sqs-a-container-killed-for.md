Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# ecs__events__logs__sqs: a container killed for exceeding its memory limit never reports an OOM reason on DescribeTasks or in a Task State Change event

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks / Task State Change event

## Description
Cause 1 of 1: the OOM-kill outcome of a container that exceeds its container-level memory limit is never observable.

AWS: recorded behaviour only (ECS task events are documented at ecs_task_events, not modelled). A container that exceeds its memory limit is killed and the same exact reason text appears both in DescribeTasks (the container's reason) and in every STOPPED `ECS Task State Change` event delivered on EventBridge; an under-limit control container exits 0.

Emulator: the check never reached that observation — it polled for the stopped task and its event and its process outlived the 60s budget and was killed, so neither the DescribeTasks reason nor a STOPPED Task State Change event carrying it was produced.

Why: a client that diagnoses OOM kills (the normal way to size container memory) sees no reason on the task and no event, so an OOM-killed container is indistinguishable from a clean exit.

Fix: the ECS task lifecycle — enforce the container memory limit, record the kill reason on the container in DescribeTasks, and emit the STOPPED Task State Change event carrying the same reason.

Traces: ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail.

## Evidence
Expected: DescribeTasks reports the OOM reason on the killed container and the same text appears in every STOPPED 'ECS Task State Change' event; the under-limit control exits 0.
Actual: neither observed — 'the check timed out: its process outlived its 60s budget and was killed'.

## Steps to Reproduce
1. Register a task definition with a container-level memory limit and a command that allocates beyond it, plus an under-limit control container.
2. RunTask and wait for the task to stop; read the container's reason via DescribeTasks and poll the EventBridge rule's queue for the STOPPED ECS Task State Change event.
3. Neither the reason nor the event appears.
