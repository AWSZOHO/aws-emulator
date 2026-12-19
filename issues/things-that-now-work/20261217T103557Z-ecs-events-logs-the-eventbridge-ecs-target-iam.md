Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: c1330dbdefb2461ca3ea78227e4f2ec870ce2734

# ecs__events__logs: the EventBridge ECS-target iam:PassRole differential reaches no verdict — not even the PassRole-granted control target produces a task log line, and the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `c1330dbdefb2461ca3ea78227e4f2ec870ce2734`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: an EventBridge rule with ECS Fargate targets produces no observable task run, so the iam:PassRole launch differential never starts.

AWS: a rule with two ecs:cluster targets that differ only in whether their events.amazonaws.com role holds iam:PassRole on the task execution role behaves as follows. PutTargets accepts both (the PassRole check is a runtime check, not a configuration-time one) — consistent with the emulator, which returns FailedEntryCount 0. Every matching PutEvents entry then makes EventBridge assume each target's RoleArn and call ecs:RunTask; the control target (whose role HAS iam:PassRole with Condition iam:PassedToService = ecs-tasks.amazonaws.com on the execution role) launches a Fargate task that runs its containerOverrides command and writes that line to the task's awslogs stream in the configured log group, while the target whose role lacks iam:PassRole launches nothing at all (no task appears under ListTasks/DescribeTasks for it and no line of its marker appears in the log group). After iam:PassRole is granted to the previously-broken role, a NEW event makes that same target launch a task whose containerOverrides command is its own override and whose log line names a post-repair token — and events published BEFORE the grant are never retroactively launched. Smithy/recorded behavior only for the propagation timing: IAM has no readiness signal, so the check republishes every 60 s within its wait window.

Emulator: the check reaches no barrier at all. It is killed at its 60 s process budget with nothing graded — the first barrier, which only requires the CONTROL target (the role that DOES hold iam:PassRole) to put a 'sim2real-good-<token>' line into the log group, never completes, so the negative leg (no task for the role without PassRole) and the post-repair leg are never evaluated. PutRule/PutTargets/PutEvents all succeed; what never happens is an observable task run and its awslogs output.

Why: a client that wires an EventBridge rule to an ECS task target gets a silently inert pipeline — events are accepted, targets are accepted, and no task ever runs or logs. Scheduled/event-driven batch work never executes, and because the authorization differential is unobservable, a role that is MISSING iam:PassRole is indistinguishable from one that has it: a caller cannot detect the misconfiguration the emulator is supposed to model, and cannot verify the fix once the permission is granted.

Fix: the EventBridge rule-target dispatch path for an ECS target — assuming the target RoleArn, authorizing iam:PassRole on the task execution role against IAM, and invoking ecs:RunTask with the target's EcsParameters and containerOverrides — together with the ECS task lifecycle that makes the launched task observable (ListTasks/DescribeTasks) and its container stdout reachable through the awslogs log driver into the named CloudWatch Logs group/stream. An open issue, 20261217T071158Z-ecs-events-logs-an-eventbridge-ecs-target-launches.md, describes an EventBridge ECS target launching no task even once iam:PassRole is granted; it does not carry this check's replay key, so this is filed separately and names it.

Traces: see trace_ids.

## Evidence
Check ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted (verdict: mismatch).

Replay output: "the check timed out: its process outlived its 60s budget and was killed".

The sibling check under the same service heading passes, so the group's estate does stand up; this check is the one that needs an actually-launched ECS task.

Expected (AWS), in order:
1. PutTargets accepts both ECS targets (FailedEntryCount 0) — the emulator matches this.
2. Barrier 1: within the wait window, a log line 'sim2real-good-<token>' for one of the published tokens appears in the check's log group (the control target with iam:PassRole launched a Fargate task).
3. Barrier 2: one further event published after the control path is proven live also produces a 'sim2real-good-<second token>' line, in a DIFFERENT logStreamName (a new task).
4. Negative leg: no 'sim2real-bad-<token>' line exists for any pre-repair token, and ListTasks shows no task whose overrides mention sim2real-bad, while at least two sim2real-good tasks exist.
5. After PutRolePolicy grants iam:PassRole on the execution role (Condition StringLike iam:PassedToService = ecs-tasks.amazonaws.com), a post-repair event produces a 'sim2real-bad-<post-repair token>' line, and DescribeTasks on that task shows containerOverrides command == ["sh", "-c", "echo sim2real-bad-<that token>"]; no pre-repair token ever launches it.

Actual (emulator): step 2 never completes. The process is killed at 60 s, so steps 2-5 produce no verdict at all; no task log line of either marker is observed.

## Steps to Reproduce
1. Create a VPC with a public subnet, IGW route and an egress-only security group; create an ECS cluster and a CloudWatch Logs group.
2. Create a task execution role, and RegisterTaskDefinition for a Fargate family whose container 'work' uses the awslogs driver pointed at that log group and the image public.ecr.aws/docker/library/busybox:latest.
3. Create TWO roles trusted by events.amazonaws.com, both granting ecs:RunTask on the task definition and the cluster; grant iam:PassRole on the execution role to ONE of them only.
4. PutRule Name=<rule> EventPattern={"source":["sim2real.xsvc.ecs2"],"detail-type":["sim2real launch request"]}; PutTargets with two ecs:cluster targets ('good' with the PassRole-granted role, 'bad' without), each with NetworkConfiguration for the subnet/SG and a containerOverrides command of ["sh","-c","echo <marker>-<token>"] — expect FailedEntryCount 0 (it is 0).
5. PutEvents Source=sim2real.xsvc.ecs2 DetailType="sim2real launch request" Detail={"token":"<token>"} and poll the log group for a 'sim2real-good-<token>' line.
6. Observe: no task log line ever appears for the PassRole-granted control target, so the run never reaches the negative or post-repair legs and is killed at its budget.
7. Grant iam:PassRole to the 'bad' role via PutRolePolicy and publish another event — equally unobservable.
