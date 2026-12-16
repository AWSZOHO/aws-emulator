Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# ecs__events__logs__sqs: an OOM-killed container never produces a Task State Change event, so its stop reason is never observable

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: a container killed for exceeding its memory limit never yields the ECS Task State Change event whose detail carries the OOM stop reason, and the scenario is killed at its budget with no verdict.

AWS: recorded behavior only. A task whose container exceeds its hard memory limit stops with the container-level reason ECS records for an out-of-memory kill ('OutOfMemoryError: Container killed due to memory usage'), and the same reason appears in the detail of the 'ECS Task State Change' event published for the task's stop, so the API view and the event view agree.

Emulator: the check's process outlives its 60 s budget and is killed ('the check timed out: its process outlived its 60s budget and was killed') — the task never settles to STOPPED with an OOM reason and no Task State Change event carrying it is delivered.

Why: a consumer that diagnoses failed tasks from the event stream (alerting on OOM kills) sees nothing, and cannot reconcile the event with DescribeTasks.

Fix: the ECS task lifecycle for a memory-limit kill (stop reason propagation from the container to the task) and the Task State Change event publisher that must carry it.

Traces: the failing check below.

## Evidence
Expected: the task stops with the OOM container reason and an 'ECS Task State Change' event whose detail reports the same reason.
Actual: the check timed out: its process outlived its 60s budget and was killed — the task never settled and no state-change event carrying the reason arrived.

## Steps to Reproduce
1. Register a task definition with a small hard memory limit and a container that allocates past it, with awslogs configured.
2. PutRule for the ECS Task State Change detail-type targeting an SQS queue.
3. RunTask and wait for the stop reason via DescribeTasks and via the queue — the scenario never completes.
