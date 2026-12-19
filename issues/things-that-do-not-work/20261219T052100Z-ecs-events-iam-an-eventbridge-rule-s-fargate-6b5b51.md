Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 7f84fe0742d6e214929549681bdb16485e397164

# ecs__events__iam: an EventBridge rule's Fargate ECS targets launch no task at all, so AssignPublicIp never governs the launched task's real ENI public IP

> _Note: this issue was identified against the code base at commit `7f84fe0742d6e214929549681bdb16485e397164`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutTargets

## Description
Cause 1 of 1: an EventBridge rule whose targets are an ECS cluster with EcsParameters (FARGATE, awsvpcConfiguration) launches no observable task when a matching event is published, so the AssignPublicIp setting on the target is never applied to a real elastic network interface.

AWS: Smithy (ECS): AwsVpcConfiguration.subnets (required), AwsVpcConfiguration.securityGroups, AwsVpcConfiguration.assignPublicIp -> enum AssignPublicIp ("Whether the task's elastic network interface receives a public IP address"). Recorded behavior for the end-to-end path: PutTargets on a rule with two ECS targets (identical task definition, one with AssignPublicIp=ENABLED, one with DISABLED, each with a distinct containerOverrides environment marker) answers FailedEntryCount=0; each matching PutEvents then causes EventBridge to RunTask once per target under the target's RoleArn (ecs:RunTask + iam:PassRole on the task role). Each launched task is returned by ListTasks/DescribeTasks carrying its overrides.containerOverrides environment marker, and gains an attachment of type "ElasticNetworkInterface" that reaches status "ATTACHED" with a details entry networkInterfaceId = "eni-<id>". DescribeNetworkInterfaces on that ENI then reports Association.PublicIp set to a globally routable address for the ENABLED target and NO Association.PublicIp for the DISABLED twin. AssignPublicIp is therefore not an echoed field: it governs real ENI state.

Emulator: no task is ever launched. Repeated PutEvents (republished every 30 s) all answer FailedEntryCount=0, but ListTasks/DescribeTasks on the cluster never return a task carrying either the "public" or the "private" marker, so the check never gets past its launch barrier and is killed at the harness's 60 s cap ("the check timed out: its process outlived its 60s budget and was killed") — the ENABLED/DISABLED public-IP differential reaches no verdict.

Why: a client that uses EventBridge to run Fargate tasks (scheduled jobs, event-driven batch work) gets an accepted PutTargets and accepted PutEvents and then nothing: no task, no ENI, no public IP, and no error anywhere to explain it. Any behavior that depends on the launched task's network placement — egress through a public IP, or the guarantee that a DISABLED target gets none — cannot be exercised or relied upon.

Fix: the EventBridge target-delivery path for ECS targets (the RunTask invocation driven by a matched event under the target's RoleArn) and the ECS task-launch state it must produce — a task recorded in the cluster with its containerOverrides, and an ElasticNetworkInterface attachment that settles to ATTACHED with a networkInterfaceId whose EC2 ENI record carries Association.PublicIp exactly when awsvpcConfiguration.assignPublicIp is ENABLED. Several open issues describe the same silence but none carries this check's replay key: 20261218T162721Z-ecs-events-iam-an-eventbridge-rule-s-fargate-e3ef21.md, 20261217T071158Z-ecs-events-iam-an-eventbridge-rule-s-ecs.md, 20261217T040703Z-ecs-events-iam-an-eventbridge-rule-s-fargate-2d97c9.md, 20261217T024031Z-ecs-events-iam-an-eventbridge-rule-s-fargate.md, 20261217T010516Z-ecs-events-iam-an-eventbridge-launched-ecs-task-never-reaches-a.md and 20261216T202848Z-ecs-events-iam-an-eventbridge-launched-ecs-task.md.

Traces: behavioral check ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip.

## Evidence
Check: ecs__events__iam.ecs-target-assign-public-ip-governs-the-eventbridge-launched-tasks-real-public-ip (verdict: mismatch).
Reported error: "the check timed out: its process outlived its 60s budget and was killed".

Expected (AWS): after PutTargets (FailedEntryCount=0) with targets id="public" (AssignPublicIp=ENABLED) and id="private" (AssignPublicIp=DISABLED) on the same rule, and a matching PutEvents, ListTasks/DescribeTasks report one task per target (identified by the SIM2REAL_TARGET containerOverride), each with an ElasticNetworkInterface attachment in status ATTACHED exposing networkInterfaceId="eni-..."; DescribeNetworkInterfaces then shows Association.PublicIp present and globally routable for the ENABLED target's ENI and absent for the DISABLED target's ENI.

Actual (emulator): PutTargets and every PutEvents are accepted (FailedEntryCount=0), but the cluster never lists a task for either marker. The check's own launch barrier allows 420 s (and 240 s for ENI attachment) yet nothing appears before the harness kills the process at 60 s, so the public-IP assertions are never reached and the differential yields no verdict.

## Steps to Reproduce
1. CreateCluster; create an ECS task role (trusting ecs-tasks.amazonaws.com) and an EventBridge role (trusting events.amazonaws.com) with ecs:RunTask on * and iam:PassRole on the task role.
2. RegisterTaskDefinition: FARGATE, networkMode=awsvpc, cpu=256, memory=512, one container "CodeTestContainer".
3. PutRule on the default bus with EventPattern {"source":["<tok>"]}.
4. PutTargets with two targets on that rule, both Arn=<clusterArn>, RoleArn=<events role>, EcsParameters.LaunchType=FARGATE, same TaskDefinitionArn, awsvpcConfiguration with the same subnet/security group, one AssignPublicIp=ENABLED (Input marks containerOverride SIM2REAL_TARGET=public) and one AssignPublicIp=DISABLED (SIM2REAL_TARGET=private).
5. PutEvents {"Source":"<tok>","DetailType":"deploy","Detail":"{}"} and poll ListTasks/DescribeTasks on the cluster for tasks carrying each marker.
Observed: no task is ever returned for either marker, so no ENI and no public IP exist to inspect; the check is killed at its 60 s cap.
Expected: one task per target, each ENI ATTACHED, with Association.PublicIp set for the ENABLED target and absent for the DISABLED one.
