Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# ecs__events__logs__sqs: an OOM-killed container produces no EventBridge Task State Change detail, so the OOM reason scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ECS Task State Change event (container OOM kill reason)

## Description
Cause 1 of 1: a container killed for exceeding its memory limit never yields the ECS Task State Change event whose detail carries the OOM reason.
AWS: recorded behavior only — when a container exceeds its memory limit, ECS stops the task and publishes an 'ECS Task State Change' event to EventBridge whose detail reports the stopped reason and the container's OOM reason; the check reads that detail (delivered to an SQS target) and compares it with the task's own DescribeTasks reason.
Emulator: the scenario never reaches a verdict — the check's process outlived its 60s budget and was killed, so no OOM-kill outcome and no Task State Change detail were observed.
Why: a client that reacts to task failures through EventBridge (alerting, auto-remediation, run-state bookkeeping) never learns the task died, and the stopped/OOM reason it would key on is absent; the task simply never resolves.
Fix: the ECS task execution path's container memory-limit enforcement and the ECS Task State Change event emission into EventBridge (detail.stoppedReason / containers[].reason).
Traces: ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail

## Evidence
ecs__events__logs__sqs.ecs-container-oom-kill-reason-matches-eventbridge-task-state-change-detail:
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected: the memory-exceeding container is OOM-killed, the task stops, and an 'ECS Task State Change' event reaches the EventBridge target with a detail whose reason matches DescribeTasks.
  Actual: no terminal task state and no event; no verdict inside the budget.

## Steps to Reproduce
1. Register a task definition whose container has a small memory limit and a command that allocates beyond it, with an EventBridge rule for 'ECS Task State Change' targeting an SQS queue.
2. RunTask and poll both DescribeTasks and the queue — neither an OOM stop reason nor a Task State Change event appears before the budget expires.
