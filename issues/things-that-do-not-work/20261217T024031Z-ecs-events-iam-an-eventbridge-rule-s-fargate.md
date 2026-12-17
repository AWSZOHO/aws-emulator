Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip ecs__events__iam.ecs-target-pinned-to-deregistered-revision-launch-blocked-until-repinned ecs__events__iam.pinned-revision-target-keeps-launching-old-revision-after-reregistration
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# ecs__events__iam: an EventBridge rule's Fargate ECS target launches no observable task, so AssignPublicIp is never applied to a real ENI

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: an EventBridge rule whose targets are Fargate ECS task targets never produces a task that ECS reports, so the target's NetworkConfiguration.awsvpcConfiguration.AssignPublicIp is never applied to a real elastic network interface.

Failing check ids for this cause: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip

AWS: on real AWS, PutTargets with an ECS target (Arn = cluster ARN, RoleArn, EcsParameters{TaskDefinitionArn, LaunchType=FARGATE, PlatformVersion=LATEST, NetworkConfiguration.awsvpcConfiguration{Subnets, SecurityGroups, AssignPublicIp}}) makes EventBridge call ecs:RunTask on each matched event. The resulting task becomes visible to ListTasks (desiredStatus RUNNING, then STOPPED) and DescribeTasks. Smithy (com.amazonaws.ecs): Task.attachments -> Attachments, documented as "The Elastic Network Adapter that's associated with the task if the task uses the awsvpc network mode"; Attachment.type is e.g. "ElasticNetworkInterface", Attachment.status has valid values PRECREATED, CREATED, ATTACHING, ATTACHED, DETACHING, DETACHED, DELETED, FAILED, and Attachment.details for an elastic network interface "includes the network interface ID, the MAC address, the subnet ID, and the private IPv4 address". Task.overrides -> TaskOverride carries the containerOverrides the target's Input supplied. With AssignPublicIp=ENABLED the ENI that EC2 DescribeNetworkInterfaces returns carries Association.PublicIp set to a globally routable address; with DISABLED the same ENI carries no Association.PublicIp. The AssignPublicIp setting is therefore not an echoed field: it governs the ENI EC2 records.

Emulator: the check publishes a matching event to the default bus every 30s and polls ecs:ListTasks(desiredStatus=RUNNING) + ListTasks(desiredStatus=STOPPED) + DescribeTasks for tasks carrying the SIM2REAL_TARGET container override. PutRule, PutTargets (FailedEntryCount 0) and PutEvents (FailedEntryCount 0) all succeed, but no task carrying either the "public" or the "private" marker ever appears, so the poll loop never satisfies {"public","private"} <= set(launched) and the check is killed at its 60s budget ("the check timed out: its process outlived its 60s budget and was killed") before it can reach _await_attached / DescribeNetworkInterfaces. Because the emulator serves API calls with no real provisioning latency, a task that was going to be launched at all would be listed within the first poll; the loop instead spins empty for the whole budget. Nothing after the launch barrier is exercised: the ENI attachment status, networkInterfaceId detail and the public-IP differential are all unreached.

Why: a client that wires an EventBridge rule to an ECS task target gets a successful PutTargets and a successful PutEvents and then nothing at all — no task, no ENI, no public IP. Scheduled/event-driven Fargate work silently never runs, and there is no error anywhere to tell the client that the target was never invoked. Any code that waits for the launched task (the normal pattern) hangs instead of failing.

Fix: the EventBridge rule-target dispatch path for ECS targets (invoking ecs:RunTask with the target's EcsParameters, including the Input-supplied containerOverrides) and the ECS task state that ListTasks/DescribeTasks read, plus the ENI provisioning that AssignPublicIp must drive so that EC2 DescribeNetworkInterfaces reports Association.PublicIp only for ENABLED. The existing open issues 20261216T202848Z-ecs-events-iam-an-eventbridge-launched-ecs-task.md, 20261216T223352Z-ecs-events-iam-an-eventbridge-ecs-target-s.md, 20261216T175229Z-ecs-events-iam-an-eventbridge-rule-with-fargate.md and 20261217T010516Z-ecs-events-iam-an-eventbridge-launched-ecs-task-never-reaches-a.md describe the same area but the suite does not record this check as owned by any of them, so it is filed here.

Traces: see trace_ids.

## Evidence
Expected (AWS): after PutTargets with two identical Fargate ECS targets on one rule (AssignPublicIp ENABLED on target "public", DISABLED on target "private") and a matching PutEvents, ECS ListTasks/DescribeTasks report one task per target carrying its SIM2REAL_TARGET container override; each task's attachments contain an ElasticNetworkInterface attachment that reaches status ATTACHED with a details entry named networkInterfaceId of the form eni-*; EC2 DescribeNetworkInterfaces for the ENABLED target's ENI returns Association.PublicIp set to a globally routable address, and for the DISABLED target's ENI returns no Association.PublicIp.

Actual (emulator): PutRule, PutTargets (FailedEntryCount 0) and repeated PutEvents (FailedEntryCount 0) all succeed; ListTasks for both RUNNING and STOPPED returns no task carrying either marker for the whole run, so the check never gets past its launch barrier and is killed: "Error: the check timed out: its process outlived its 60s budget and was killed". The ENI attachment state and the public-IP differential are never reached.

## Steps to Reproduce
1. ecs:CreateCluster; iam:CreateRole for a task role trusting ecs-tasks.amazonaws.com and an EventBridge role trusting events.amazonaws.com with ecs:RunTask on * and iam:PassRole on the task role.
2. ecs:RegisterTaskDefinition with networkMode=awsvpc, requiresCompatibilities=[FARGATE], cpu=256, memory=512.
3. events:PutRule with EventPattern {"source":["<token>"]} on the default bus.
4. events:PutTargets with two targets on that rule, both Arn=<cluster ARN>, RoleArn=<events role>, EcsParameters{TaskDefinitionArn, LaunchType=FARGATE, PlatformVersion=LATEST, NetworkConfiguration.awsvpcConfiguration{Subnets:[subnet], SecurityGroups:[sg], AssignPublicIp}}; AssignPublicIp=ENABLED on one and DISABLED on the other, each with Input giving containerOverrides[].environment SIM2REAL_TARGET=public / private. Observe FailedEntryCount 0.
5. events:PutEvents with Source=<token>, DetailType=deploy, Detail={}.
6. Poll ecs:ListTasks(cluster, desiredStatus=RUNNING) and (desiredStatus=STOPPED) and ecs:DescribeTasks. Observe no task is ever returned for either marker.
7. Replay check ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip to confirm.
