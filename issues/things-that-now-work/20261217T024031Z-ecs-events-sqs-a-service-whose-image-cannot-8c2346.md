Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7

# ecs__events__sqs: a service whose image cannot be pulled emits no 'ECS Service Action' event, so SERVICE_TASK_CONFIGURATION_FAILURE and the healthy sibling's SERVICE_STEADY_STATE never reach their rules

> _Note: this issue was identified against the code base at commit `e8a0b4a6f613c5c18db06fd0eeebaf235d5d2af7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Cause 1 of 1: an ECS service whose container image tag cannot be pulled raises no task configuration failure and publishes no 'ECS Service Action' event, and a healthy sibling service publishes no SERVICE_STEADY_STATE either, so neither the failure delivery nor the negative-delivery control on a sibling-scoped rule can be observed.

Failing check ids for this cause: ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling

AWS: a service whose deployment cannot pull its image repeatedly fails task starts and ECS publishes an 'ECS Service Action' event on the default bus (source "aws.ecs") with detail.eventName = SERVICE_TASK_CONFIGURATION_FAILURE, detail.eventType = "ERROR", resources = [the failing service's own ARN] and detail.clusterArn = the cluster's ARN; its detail.reason begins with "CannotPullContainerError" and names the unresolvable image reference (the fixed part is the error class "CannotPullContainerError"; the image/tag inside the message is a value taken from the task definition under test). A healthy service in the same cluster publishes 'ECS Service Action' with detail.eventName = SERVICE_STEADY_STATE and detail.eventType = "INFO", resources = [that service's ARN]. Because each event names exactly one service in `resources`, a rule scoped to the healthy service's ARN must receive its steady-state event and must never receive the failing service's failure event, even when that rule also lists SERVICE_TASK_CONFIGURATION_FAILURE in detail.eventName. Smithy (com.amazonaws.ecs): CreateService returns Service.serviceArn, and the check first asserts the returned serviceArn equals arn:aws:ecs:<region>:<account>:service/<cluster>/<serviceName> so the rules it pre-created are provably scoped to the right resource; Task.stopCode -> TaskStopCode includes TaskFailedToStart for a task that never starts. The event vocabulary itself is recorded behavior only (https://docs.aws.amazon.com/AmazonECS/latest/developerguide/ecs_cwe_events.html).

Emulator: the check creates a cluster, pre-creates three EventBridge rules with SQS targets (one scoped to the bad service's ARN, one to the good service's ARN, one to the good service's ARN plus detail.eventName in [SERVICE_TASK_CONFIGURATION_FAILURE, SERVICE_STEADY_STATE]) before any service exists, registers two task definitions (one on busybox:latest, one on busybox:sim2real-no-such-tag) and CreateService for both with the deployment circuit breaker explicitly disabled. CreateService succeeds for both. It then polls all three queues for the barrier (SERVICE_TASK_CONFIGURATION_FAILURE on the bad-scoped queue and SERVICE_STEADY_STATE on both good-scoped queues). No 'ECS Service Action' message ever arrives on any queue, so the barrier never trips and the check is killed at its 60s budget ("the check timed out: its process outlived its 60s budget and was killed"); none of the per-event assertions (eventType ERROR/INFO, resources scoping, clusterArn, the CannotPullContainerError reason, and the near-miss rule's required silence) is ever evaluated.

Why: a client that wires an EventBridge rule to ECS service actions gets complete silence: an unpullable image is never surfaced as an event, so a deployment that can never succeed looks indistinguishable from one that is merely still converging, and a steady-state gate on a healthy service never fires. Automation that blocks a release until SERVICE_STEADY_STATE arrives, or that pages on SERVICE_TASK_CONFIGURATION_FAILURE, never runs at all.

Fix: the ECS service scheduler/deployment state machine (it must attempt task starts for the deployment, record the CannotPullContainerError task-start failure, and reach steady state for a healthy service) and the ECS -> EventBridge publisher for the 'ECS Service Action' detail-type, which must emit one event per service with that service's ARN alone in `resources`, the correct detail.eventName/eventType pair and the clusterArn and reason fields. Several open issues describe this area — 20261216T202848Z-ecs-events-sqs-deployment-pause-hooks-never-reach.md (which the suite does mark as owning other ecs__events__sqs checks), 20261216T175229Z-ecs-events-sqs-an-unpullable-image-ecs-service.md, 20261216T220230Z-ecs-events-sqs-a-service-whose-image-cannot.md, 20261216T231223Z-ecs-events-sqs-a-service-whose-image-cannot-ce2d96.md, 20261216T223352Z-ecs-events-sqs-an-unpullable-image-service-raises.md and 20261208T152337Z-ecs-events-sqs-no-ecs-service-action-event--r2.md — but the suite does not record THIS check as owned by any of them, so it is filed here.

Traces: see trace_ids.

## Evidence
Expected (AWS): within the event window the bad service's rule queue receives at least one 'ECS Service Action' event with detail.eventName = SERVICE_TASK_CONFIGURATION_FAILURE, detail.eventType = "ERROR", resources = [<bad service ARN>], detail.clusterArn = <cluster ARN> and detail.reason starting with "CannotPullContainerError" and naming the unpullable tag; both good-service-scoped rule queues receive 'ECS Service Action' with detail.eventName = SERVICE_STEADY_STATE and detail.eventType = "INFO", resources = [<good service ARN>]; the near-miss rule (good service ARN, eventName in [SERVICE_TASK_CONFIGURATION_FAILURE, SERVICE_STEADY_STATE]) receives the steady-state event and never the failure event.

Actual (emulator): CreateCluster, PutRule, PutTargets, RegisterTaskDefinition and both CreateService calls succeed, but no 'ECS Service Action' message of any eventName is ever delivered to any of the three queues; the barrier loop never trips and the check is killed: "Error: the check timed out: its process outlived its 60s budget and was killed".

## Steps to Reproduce
1. ecs:CreateCluster.
2. events:PutRule + sqs:CreateQueue + events:PutTargets for three rules on the default bus, all with pattern base {"source":["aws.ecs"],"detail-type":["ECS Service Action"]}: R_bad with resources=[arn:aws:ecs:<region>:<account>:service/<cluster>/<badService>], R_good with resources=[...<goodService>], R_near with resources=[...<goodService>] and detail.eventName=[SERVICE_TASK_CONFIGURATION_FAILURE, SERVICE_STEADY_STATE].
3. ecs:RegisterTaskDefinition twice in one family: one container on busybox:latest, one on busybox:sim2real-no-such-tag.
4. ecs:CreateService for the bad task definition and for the good one, desiredCount=1, launchType=FARGATE, awsvpcConfiguration with assignPublicIp=ENABLED, deploymentConfiguration.deploymentCircuitBreaker{enable:false, rollback:false}. Confirm each returned service.serviceArn equals the predicted ARN.
5. Poll all three queues with sqs:ReceiveMessage. Observe no 'ECS Service Action' message ever arrives.
6. Replay check ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling to confirm.
