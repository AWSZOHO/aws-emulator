Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: f7d85b1fe24152297bf03ad6fd6c413141500f86

# ecs__events__logs: an EventBridge ECS target launches no task, so the iam:PassRole launch differential reaches no verdict

> _Note: this issue was identified against the code base at commit `f7d85b1fe24152297bf03ad6fd6c413141500f86`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: an EventBridge rule with an ECS task target never launches the task its control target is entitled to launch, so the check polls for the proof line until the runner kills it at the 60s budget.
  AWS: recorded behavior only (EventBridge models PutTargets/PutEvents, not the launch): a rule matching {source, detail-type} with two ECS targets differing only in whether their RoleArn holds iam:PassRole on the task's execution role accepts both targets (PutTargets FailedEntryCount 0 — the PassRole check is made at invocation, not at registration). Every matching PutEvents then launches a Fargate task for the control target, whose container override command writes a `sim2real-good-<token>` line into the configured awslogs group (one new log stream per task), and launches nothing at all for the target whose role lacks iam:PassRole — ListTasks/DescribeTasks shows no task carrying that target's override. After exactly iam:PassRole on the execution role (condition iam:PassedToService=ecs-tasks.amazonaws.com) is added to the broken role, a newly published event makes that SAME target launch a task whose overrides carry its own `sim2real-bad-<token>` command, and no pre-repair event is replayed.
  Emulator: no `sim2real-good-<token>` line ever appears in the log group. The check republishes the event every 60s and polls the log group for up to 600s; it is killed first — `the check timed out: its process outlived its 60s budget and was killed` — so the control (fully permitted) ECS target never launched a task, and the scenario never reaches the negative assertion (no task for the role without PassRole) or the post-repair launch. Hypothesis: EventBridge's ECS-target invocation does not call RunTask at all (or the launched task never runs its container and never delivers to awslogs); the replay output shows only that the proof line never arrives.
  Why: event-driven task launch — an EventBridge rule whose target is an ECS task — is simply inert: a client that schedules or reacts to events by launching tasks sees its events accepted (FailedEntryCount 0) and nothing run, with no failure anywhere to explain it, and cannot distinguish that from the IAM refusal the same wiring is supposed to produce for an unentitled role.
  Fix: the EventBridge target-invocation path for ECS targets (RunTask invocation from a matched rule) and its iam:PassRole evaluation — a matched event must launch the target's task with its container overrides via the target's RoleArn, and must launch nothing when that role lacks iam:PassRole on the task's execution role.
  Traces: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted.

## Evidence
Check ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted.
Expected: PutTargets accepts both ECS targets (FailedEntryCount 0); each matching PutEvents launches the control target's task, which logs `sim2real-good-<token>` into the log group in its own stream; no task and no `sim2real-bad-<token>` line for the target whose role lacks iam:PassRole; after granting iam:PassRole, a post-repair event launches that target with command ['sh','-c','echo sim2real-bad-<token>'].
Actual: `the check timed out: its process outlived its 60s budget and was killed` at barrier 1 — the control target's proof line never appears in the log group despite the event being republished every 60s (its own deadline is 600s), so no ECS task is launched by the rule at all.

## Steps to Reproduce
1. Create an ECS cluster, a CloudWatch Logs group, a task execution role and a Fargate task definition whose container logs with the awslogs driver into that group.
2. Create two EventBridge invocation roles that differ only in holding iam:PassRole on the execution role (condition iam:PassedToService=ecs-tasks.amazonaws.com).
3. PutRule with EventPattern {"source":["sim2real.xsvc.ecs2"],"detail-type":["sim2real launch request"]} and PutTargets with two ECS targets (same cluster/task definition/network, different RoleArn and a distinguishing container-override command).
4. PutEvents a matching event.
5. Poll the log group for the control target's `sim2real-good-<token>` line.
6. Observe no line and no launched task for either target — the rule invokes no RunTask — so the check is killed at the runner's budget.
7. Replay: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted.
