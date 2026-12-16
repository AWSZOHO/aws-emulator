Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip ecs__events__iam.ecs-target-pinned-to-deregistered-revision-launch-blocked-until-repinned ecs__events__iam.pinned-revision-target-keeps-launching-old-revision-after-reregistration
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 75d3526384c1a2aa9a14f5e77208c627638e798c

# ecs__events__iam: an EventBridge rule with Fargate ECS targets launches no task, so AssignPublicIp is never applied to a real ENI

> _Note: this issue was identified against the code base at commit `75d3526384c1a2aa9a14f5e77208c627638e798c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: an EventBridge rule whose targets are Fargate ECS tasks never produces a task, so the AssignPublicIp setting on the target's awsvpcConfiguration is never reflected on a real elastic network interface.

AWS: Smithy (eventbridge) Target.EcsParameters.NetworkConfiguration.awsvpcConfiguration is AwsVpcConfiguration{Subnets (required), SecurityGroups, AssignPublicIp (enum ENABLED|DISABLED)}; EcsParameters.TaskDefinitionArn is required and LaunchType FARGATE requires awsvpc mode. On a matching event AWS's EventBridge calls ecs:RunTask with those parameters under the target's RoleArn: a task appears in the cluster (visible to ListTasks/DescribeTasks), carries the target's Input containerOverrides, and gets an ElasticNetworkInterface attachment that reaches status ATTACHED with a networkInterfaceId that EC2 DescribeNetworkInterfaces knows. With AssignPublicIp=ENABLED that ENI carries an Association.PublicIp that is a globally routable address; with DISABLED it carries none. AssignPublicIp is therefore not an echoed field — it governs the real interface.

Emulator: no task ever appears for either target. The check republishes a matching event every 30s and polls ListTasks/DescribeTasks for tasks carrying the SIM2REAL_TARGET override, and neither the ENABLED nor the DISABLED twin target ever shows up; the check is killed at its 60s process budget with nothing graded, so neither the ENABLED public IP nor the DISABLED absence of one is ever observable.

Why: a client that drives Fargate work from EventBridge (scheduled or event-driven RunTask) sees PutTargets succeed with FailedEntryCount 0 and then nothing happens at all — no task, no ENI, no public IP. Networking-sensitive workloads (a task that must egress to the internet from a public subnet) cannot be exercised, and the ENABLED/DISABLED distinction, which is the only thing separating a reachable task from an isolated one, is unobservable.

Fix: the EventBridge rule-dispatch path for ECS targets (the target invoker that must translate Target.EcsParameters into an ecs:RunTask call under RoleArn), plus the ECS task-launch state that must materialize the task, its containerOverrides and an ElasticNetworkInterface attachment whose networkInterfaceId is a real EC2 interface honouring AssignPublicIp.

Related open issues that do NOT cover this one: 20261105T143800Z-ec2-ecs-an-awsvpc-task-s-attachment-names.md (synthetic eni- id unknown to EC2) and 20261206T030147Z-cloudwatch-ecr-ecs-no-ecs-task-state-change.md (no ECS Task State Change events); neither covers EventBridge ECS targets failing to launch a task at all.

Traces: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip.

## Evidence
Expected (AWS): PutTargets with two identical ECS targets on one rule differing only in awsvpcConfiguration.AssignPublicIp; after a matching PutEvents both targets launch a Fargate task in the cluster, each task's ElasticNetworkInterface attachment reaches ATTACHED with a networkInterfaceId EC2 resolves, the ENABLED task's ENI has Association.PublicIp set to a globally routable address, and the DISABLED task's ENI has no Association.PublicIp.
Actual (emulator): PutTargets returns FailedEntryCount 0 and PutEvents returns FailedEntryCount 0, but ListTasks/DescribeTasks on the cluster report no task for either marker for the whole polling window; the check never gets past 'expected one task per target' and is killed: 'the check timed out: its process outlived its 60s budget and was killed'.

## Steps to Reproduce
1. Create an ECS cluster, a task role trusted by ecs-tasks.amazonaws.com and an EventBridge role trusted by events.amazonaws.com with ecs:RunTask on * and iam:PassRole on the task role.
2. RegisterTaskDefinition with networkMode=awsvpc, requiresCompatibilities=[FARGATE], cpu=256, memory=512.
3. PutRule with EventPattern {"source":["<tok>"]} on the default bus.
4. PutTargets with two targets pointing at the cluster ARN with the same task definition, RoleArn and subnet/security group, one with EcsParameters.NetworkConfiguration.awsvpcConfiguration.AssignPublicIp=ENABLED and one DISABLED, each with an Input containerOverrides env var marking the target.
5. PutEvents an entry matching the pattern.
6. Poll ecs:ListTasks (RUNNING and STOPPED) + DescribeTasks for tasks carrying the marker: none ever appear, so the ENI/public-IP assertions are never reached.
