Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip ecs__events__iam.ecs-target-pinned-to-deregistered-revision-launch-blocked-until-repinned ecs__events__iam.pinned-revision-target-keeps-launching-old-revision-after-reregistration
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# ecs__events__iam: an EventBridge-launched ECS task never settles, so the target's AssignPublicIp never governs a real public IP

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: the ECS task an EventBridge rule target launches never reaches a state where its network configuration is observable, so the scenario is killed at its budget with no verdict.

AWS: recorded behavior only. A rule target of type ECS with awsvpcConfiguration.assignPublicIp ENABLED launches a task that becomes RUNNING with an ENI whose association carries a routable public IPv4 address, and the same target with assignPublicIp DISABLED launches a task with no public address — the target's setting, not the subnet's, decides.

Emulator: the check's process outlives its 60 s budget and is killed ('the check timed out: its process outlived its 60s budget and was killed'): the EventBridge-launched task never reaches the state the check reads its public IP from, so neither the ENABLED nor the DISABLED half is ever observed.

Why: a client that runs tasks from events and relies on assignPublicIp to reach the internet (image pulls, outbound API calls) cannot tell whether the setting took effect, and the task never becomes usable.

Fix: the ECS target dispatch path of the EventBridge target dispatcher together with the ECS RunTask task lifecycle/ENI attachment it drives (the task must reach RUNNING with the network configuration the target declared).

Traces: the failing check below.

## Evidence
Expected: the task launched by the ECS rule target with assignPublicIp ENABLED reaches RUNNING with a public IPv4 address on its ENI; with DISABLED it has none.
Actual: the check timed out: its process outlived its 60s budget and was killed — the launched task never reached an observable state.

## Steps to Reproduce
1. Create a cluster, task definition and an events-assumable role with ecs:RunTask.
2. PutTargets with an ECS target (launchType FARGATE, awsvpcConfiguration.assignPublicIp ENABLED) on a rule.
3. PutEvents a matching event and wait for the task to reach RUNNING and report its ENI's public IP — the scenario never completes.
