Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: abda7a411b29ba86415803bad4eb694822a77f88

# ecs__events__logs: an EventBridge ECS target launches no task even with iam:PassRole granted, so the PassRole launch differential never starts

> _Note: this issue was identified against the code base at commit `abda7a411b29ba86415803bad4eb694822a77f88`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: an EventBridge rule with two ECS Fargate targets differing only in whether their role carries iam:PassRole launches no task at all — not even for the control target whose role DOES carry iam:PassRole — so neither the negative half (no task without PassRole) nor the repair half (a task once PassRole is granted) is ever observable. Failing check: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted.

AWS: PutTargets does not authorize the target role at configuration time — it accepts a role lacking iam:PassRole and FailedEntryCount is 0. Authorization happens at delivery: for each matching event EventBridge assumes the target's RoleArn and calls ecs:RunTask. The control target, whose role allows ecs:RunTask on the cluster and iam:PassRole on the task execution role (with iam:PassedToService ecs-tasks.amazonaws.com), launches a Fargate task per event; the task runs its container, and with the awslogs log driver the container's stdout lands in the configured CloudWatch Logs group as a new log stream per task (so two deliveries produce two distinct logStreamName values). The target whose role lacks iam:PassRole launches nothing: ecs:ListTasks/DescribeTasks show no task carrying its overrides and no proof line appears in the log group. After iam:PutRolePolicy grants exactly iam:PassRole on the execution role, the SAME target launches a task for a newly published event. Smithy: com.amazonaws.ecs#AwsVpcConfiguration (subnets required) and com.amazonaws.ecs#Attachment describe the launched task's network attachment; the per-delivery RunTask authorization and the awslogs stream-per-task behavior are recorded behavior only.

Emulator: the check builds the cluster, log group, execution role, FARGATE/awsvpc task definition with the awslogs driver, two EventBridge roles (one with iam:PassRole, one without), the rule and both targets. PutTargets returns FailedEntryCount 0 and every PutEvents returns FailedEntryCount 0. Barrier 1 then polls the log group for a 'sim2real-good-<token>' proof line from the control target — the target whose role is fully permitted — and never finds one, and ecs:ListTasks reports no task for it either. The run never gets past that first barrier and ends as 'Error: the check timed out: its process outlived its 60s budget and was killed'. The negative assertion (no task for the PassRole-less target), the >=2 control-task assertion and the post-repair launch assertion are all unreached. Against a correct emulator the control task would appear on the first poll and the whole differential would finish in seconds.

Why: a client gets a green control plane — rule created, both targets accepted, every PutEvents accepted — and no container ever runs and no log output ever appears. Event-driven ECS workloads silently never execute, and the IAM contract that distinguishes a correctly permitted target from a misconfigured one is inverted in effect: both behave identically (nothing happens), so a missing iam:PassRole is indistinguishable from a working configuration and cannot be diagnosed.

Fix: the EventBridge target-delivery path for ECS targets — the rule dispatcher must assume the target's RoleArn and invoke ecs:RunTask per matching event, authorizing ecs:RunTask and iam:PassRole on the task definition's execution role at delivery time (not at PutTargets time); the ECS task state machine must then materialize the task with its Input containerOverrides and run its container so the awslogs driver writes a per-task log stream into the configured CloudWatch Logs group.

Note: open issues 20261218T071440Z-ecs-events-logs-an-eventbridge-rule-s-ecs-1e1586.md, 20261218T045734Z-ecs-events-logs-an-eventbridge-rule-s-ecs.md, 20261217T103557Z-ecs-events-logs-the-eventbridge-ecs-target-iam.md, 20261217T071158Z-ecs-events-logs-an-eventbridge-ecs-target-launches.md and 20261216T175229Z-ecs-events-logs-an-eventbridge-ecs-target-whose.md describe a similar area but none of them owns this check's replay key, so it is filed here.

Traces: ecs__events__logs.xsvc-ecs-2-ecs-target-role-without-passrole-launches-no-task-until-passrole-is-granted

## Evidence
Expected (AWS): PutTargets accepts both targets (FailedEntryCount 0, the PassRole-less role is NOT refused at configuration time). For each matching event the control target's role is assumed and ecs:RunTask succeeds -> a Fargate task runs and its awslogs stream in the log group contains 'sim2real-good-<token>'; two deliveries yield two different logStreamName values and ListTasks shows >=2 control tasks. The target lacking iam:PassRole produces no 'sim2real-bad-<token>' line and no task in ListTasks. After iam:PutRolePolicy grants iam:PassRole on the execution role, a newly published event produces 'sim2real-bad-<post-repair-token>' from that same target.

Actual (emulator): PutTargets -> FailedEntryCount 0 and every PutEvents -> FailedEntryCount 0, but barrier 1 never passes: no 'sim2real-good-<token>' line ever appears in the log group and ecs:ListTasks reports no control task, so the check never reaches the negative or the repair assertions and ends as 'Error: the check timed out: its process outlived its 60s budget and was killed'.

## Steps to Reproduce
1. ecs:CreateCluster; logs:CreateLogGroup.
2. iam:CreateRole for a task execution role trusting ecs-tasks.amazonaws.com.
3. ecs:RegisterTaskDefinition with networkMode=awsvpc, requiresCompatibilities=[FARGATE], executionRoleArn=<execRole>, one container using the awslogs log driver pointed at the log group, whose command echoes a marker line.
4. iam:CreateRole twice for roles trusting events.amazonaws.com: 'good' with ecs:RunTask on the cluster AND iam:PassRole on <execRole>; 'bad' with ecs:RunTask only (no iam:PassRole).
5. events:PutRule with EventPattern {"source":["sim2real.xsvc.ecs2"],"detail-type":["sim2real launch request"]}.
6. events:PutTargets with two ECS targets on that rule, identical except RoleArn (good vs bad) and the SIM2REAL marker in Input containerOverrides.
7. events:PutEvents with that Source/DetailType and Detail {"token":"<hex>"}.
8. Poll logs:FilterLogEvents on the log group for 'sim2real-good-<token>' and ecs:ListTasks on the cluster: neither ever shows the control target's task.
9. Expected: the control target runs a task per event (distinct log stream each time), the PassRole-less target runs none, and after iam:PutRolePolicy adds iam:PassRole on <execRole> (Condition iam:PassedToService=ecs-tasks.amazonaws.com) the previously broken target runs a task for a newly published token.
