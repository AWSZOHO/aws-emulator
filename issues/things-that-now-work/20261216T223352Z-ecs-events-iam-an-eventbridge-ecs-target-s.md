Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip ecs__events__iam.ecs-target-pinned-to-deregistered-revision-launch-blocked-until-repinned ecs__events__iam.pinned-revision-target-keeps-launching-old-revision-after-reregistration
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: d1413f9d0686d70d0c4ae7461f0f7219bb4a1568

# ecs__events__iam: an EventBridge ECS target's launched task never becomes observable, so AssignPublicIp is never applied to a real ENI

> _Note: this issue was identified against the code base at commit `d1413f9d0686d70d0c4ae7461f0f7219bb4a1568`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: a Fargate task launched by an EventBridge rule's ECS target never reaches a state in which its network configuration can be read, so the AssignPublicIp differential can never be graded.

AWS: recorded behavior only for the end-to-end launch; the ECS model fixes the shape the observation needs — Smithy: Task.lastStatus ("The last known status for the task"), Task.attachments ("The Elastic Network Adapter that's associated with the task if the task uses the awsvpc network mode"), NetworkInterface.attachmentId/privateIpv4Address. On AWS, PutEvents against a rule whose target is an ECS target with launchType FARGATE and awsvpcConfiguration.assignPublicIp=ENABLED launches a task that progresses PENDING -> RUNNING and attaches an ENI that carries a globally routable public IPv4 address; an identical twin target in the SAME rule with assignPublicIp=DISABLED launches a task whose ENI carries no public address. The target's setting — not the subnet's MapPublicIpOnLaunch — decides.

Emulator: the check is killed at the harness budget — 'the check timed out: its process outlived its 60s budget and was killed'. The check republishes a matching event every 30s and polls ListTasks/DescribeTasks for a task from each of the two targets; neither target ever yields a task that is observable (no task reaches a state with an attached ENI), so it never gets as far as reading either ENI's public IP and no assertion is reached. The emulator answered PutTargets with FailedEntryCount 0 and PutEvents with FailedEntryCount 0, so the rule and targets were accepted; only the launch side never materialises.

Why: a client that runs tasks from events and depends on assignPublicIp for egress (image pulls, outbound API calls) cannot tell whether the setting took effect, and the task it launched never becomes usable. Any automation that waits on lastStatus=RUNNING after an event-driven launch hangs instead of converging.

Fix: the EventBridge target dispatcher's ECS-target path together with the ECS RunTask task lifecycle and ENI attachment it drives — the launched task must advance to RUNNING and expose attachments/NetworkInterface state reflecting the awsvpcConfiguration the target declared (ENABLED gets a public address, DISABLED none).

Related open issues, which do NOT carry this check's replay key: 20261216T202848Z-ecs-events-iam-an-eventbridge-launched-ecs-task.md and 20261216T175229Z-ecs-events-iam-an-eventbridge-rule-with-fargate.md. This filing exists to bind the replay key of the failing check above.

Traces: the failing check listed in trace_ids.

## Evidence
Expected: after a matching PutEvents, each of the two ECS targets launches one task; the ENABLED target's task reaches RUNNING with an ENI whose association carries a global public IPv4 address, and the DISABLED twin's task has no public address.
Actual: 'the check timed out: its process outlived its 60s budget and was killed'. No task from either target ever became observable, so neither the ENABLED nor the DISABLED half of the differential produced a value — the assertion 'after N event(s) ... the targets launched [], expected one task per target' was never even reached before the kill.

## Steps to Reproduce
1. CreateCluster, create an ecs-tasks.amazonaws.com task role and an events.amazonaws.com role permitted to ecs:RunTask and iam:PassRole, and RegisterTaskDefinition (awsvpc, FARGATE).
2. PutRule with pattern {"source":["<token>"]} and PutTargets with two ECS targets on the same rule: one with awsvpcConfiguration.assignPublicIp=ENABLED, one DISABLED (both otherwise identical).
3. PutEvents an entry matching the pattern and poll ListTasks/DescribeTasks for the tasks each target launched.
4. Observe no task ever becomes observable with an attachment; read the ENI's public IP via ec2:DescribeNetworkInterfaces — the scenario never gets there and is killed at the budget.
