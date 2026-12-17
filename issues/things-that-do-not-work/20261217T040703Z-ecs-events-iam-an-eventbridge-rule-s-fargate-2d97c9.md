Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip ecs__events__iam.ecs-target-pinned-to-deregistered-revision-launch-blocked-until-repinned ecs__events__iam.pinned-revision-target-keeps-launching-old-revision-after-reregistration
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: b67b8038c7b49275a3bd5dcb5a87b98b276eac45

# ecs__events__iam: an EventBridge rule's Fargate ECS targets launch no observable task, so AssignPublicIp never governs a real ENI public IP

> _Note: this issue was identified against the code base at commit `b67b8038c7b49275a3bd5dcb5a87b98b276eac45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: an EventBridge rule with ECS targets accepts the targets and the matching PutEvents, but no task that the targets launched ever becomes observable, so the targets' awsvpcConfiguration.assignPublicIp is only an echoed configuration value and never reaches a network interface.
AWS: recorded behavior only for the delivery path (the EventBridge->ECS target launch is not described by the ECS Smithy model). PutTargets with an EcsParameters target (TaskDefinitionArn, LaunchType FARGATE, NetworkConfiguration.awsvpcConfiguration with assignPublicIp ENABLED or DISABLED) answers FailedEntryCount 0 and, for each event matching the rule, the role named in the target RunTask-equivalent launches one task per target in the named cluster. The launched task is discoverable via ListTasks/DescribeTasks in that cluster and tagged/started-by the rule; Smithy: Task.attachments is documented as 'The Elastic Network Adapter that's associated with the task if the task uses the awsvpc network mode', and the attachment's networkInterfaceId resolves through EC2 DescribeNetworkInterfaces to an association with a globally routable public IP when assignPublicIp is ENABLED, and to no public IP at all when it is DISABLED on an otherwise identical twin target of the same rule.
Emulator: the check creates the cluster, the task role and the EventBridge invocation role, registers the task definition, creates the rule and puts two identical ECS targets differing only in assignPublicIp (ENABLED vs DISABLED), then republishes a matching event every 30s and polls for a task from each target. No task from either target ever appears, so the check never reaches the ENI assertions and is killed at the harness budget: 'the check timed out: its process outlived its 60s budget and was killed'.
Why: a client that wires a scheduled or event-driven Fargate task through an EventBridge ECS target sees the configuration accepted and then nothing runs — no task to describe, no ENI, no public IP — so neither the launch nor the ENABLED/DISABLED networking difference can be depended on, and absence-based tests cannot tell 'correctly withheld' from 'never launched'.
Fix: the EventBridge target-dispatch path for ECS targets (the rule target invoker that must perform the ECS RunTask with the target's EcsParameters) and the ECS task state/ENI attachment the launched task must expose through DescribeTasks and EC2 DescribeNetworkInterfaces.
Traces: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip.

Related open issues that do NOT carry this check's replay key (the suite did not mark it owned), named for dedupe: 20261217T024031Z-ecs-events-iam-an-eventbridge-rule-s-fargate.md, 20261216T223352Z-ecs-events-iam-an-eventbridge-ecs-target-s.md, 20261216T202848Z-ecs-events-iam-an-eventbridge-launched-ecs-task.md.

## Evidence
Expected: after PutTargets returns FailedEntryCount 0 for the two ECS targets and a matching event is published, ListTasks/DescribeTasks in the cluster shows one task per target; the task from the ENABLED target has an awsvpc attachment whose networkInterfaceId has an association with a globally routable public IP, and the DISABLED twin's ENI has none. Actual: no task from either target is ever observable; the check process is killed — 'the check timed out: its process outlived its 60s budget and was killed' — before the public-IP assertions run, so nothing about AssignPublicIp is graded.

## Steps to Reproduce
Create an ECS cluster, an ecs-tasks.amazonaws.com task role and an events.amazonaws.com invocation role allowed to PassRole it, register a Fargate task definition, PutRule with EventPattern {"source":["<tok>"]}, then PutTargets with two ECS targets on the same rule (same cluster ARN, role, task definition, subnets and security groups) differing only in EcsParameters.NetworkConfiguration.awsvpcConfiguration.assignPublicIp = ENABLED vs DISABLED. PutEvents a matching entry and poll ListTasks/DescribeTasks for one task per target, then resolve each task's ENI with EC2 DescribeNetworkInterfaces.
