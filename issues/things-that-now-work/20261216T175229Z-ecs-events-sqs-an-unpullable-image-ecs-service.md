Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 75d3526384c1a2aa9a14f5e77208c627638e798c

# ecs__events__sqs: an unpullable-image ECS service emits no SERVICE_TASK_CONFIGURATION_FAILURE, so no 'ECS Service Action' event reaches any rule and the sibling-scoping differential never resolves

> _Note: this issue was identified against the code base at commit `75d3526384c1a2aa9a14f5e77208c627638e798c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Cause 1 of 1: an ECS service whose container image tag cannot be pulled never emits an 'ECS Service Action' event, and a healthy sibling service never emits SERVICE_STEADY_STATE, so no event reaches any of the three EventBridge rules and the resource-ARN scoping differential reaches no verdict.

AWS: recorded behavior only for the event bodies (the ECS Smithy model does not type EventBridge detail payloads); AWS documents them at https://docs.aws.amazon.com/AmazonECS/latest/developerguide/ecs_cloudwatch_events.html. A service that cannot pull its image repeatedly fails task starts and ECS publishes a source 'aws.ecs', detail-type 'ECS Service Action' event with eventType ERROR, eventName SERVICE_TASK_CONFIGURATION_FAILURE and a reason naming CannotPullContainerError, whose `resources` array names ONLY that service's own ARN (arn:aws:ecs:<region>:<account>:service/<cluster>/<service>). A healthy sibling publishes SERVICE_STEADY_STATE (eventType INFO) scoped to the sibling's ARN. Consequently a rule scoped to the bad service's ARN receives the failure, a rule scoped to the good service's ARN receives only the steady-state event, and a near-miss rule scoped to the good ARN with detail.eventName in [SERVICE_TASK_CONFIGURATION_FAILURE, SERVICE_STEADY_STATE] never receives the failure.

Emulator: neither event is published. CreateService succeeds for both the unpullable-image service and the healthy sibling, but all three rule queues stay empty for the whole polling window and the check is killed at its 60s process budget with nothing graded — so neither the positive (failure delivered, scoped to the bad service ARN) nor the negative (failure withheld from the good-service rules) half is evaluated.

Why: a client gets no signal at all when a deployment is broken by a bad image reference — the one event that tells an operator 'this service cannot start its tasks' never arrives, so event-driven alarming, rollback automation and on-call paging built on 'ECS Service Action' are silently dead; and because no steady-state event is published either, the emulator cannot show that per-service `resources` scoping works, so a rule a client believes is narrowly scoped is untested.

Fix: the ECS service-scheduler state that must record repeated task-start failures (CannotPullContainerError) and reach a steady state for a healthy service, and the ECS service-action event emission that must publish source 'aws.ecs' / detail-type 'ECS Service Action' entries with eventType, eventName and a `resources` array naming only the emitting service's ARN onto the default event bus.

Related open issue that does NOT carry this check's replay key: 20261208T152337Z-ecs-events-sqs-no-ecs-service-action-event--r2.md covers the same area but this check was not marked as owned by it, so it is filed here and named for the fixer.

Traces: ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling.

## Evidence
Expected (AWS): the service created on an unpullable image tag publishes an 'ECS Service Action' event with eventType ERROR, eventName SERVICE_TASK_CONFIGURATION_FAILURE and a CannotPullContainerError reason, delivered only to the rule whose pattern names that service's ARN in `resources`; the healthy sibling publishes SERVICE_STEADY_STATE to the rule naming its own ARN, and the near-miss rule scoped to the good ARN with detail.eventName filtering never receives the failure.
Actual (emulator): CreateService succeeds for both services, but all three EventBridge rule SQS queues receive nothing for the whole window — no SERVICE_TASK_CONFIGURATION_FAILURE and no SERVICE_STEADY_STATE — and the check is killed: 'the check timed out: its process outlived its 60s budget and was killed'.

## Steps to Reproduce
1. CreateCluster and a public subnet + security group.
2. PutRule three times on the default bus with base pattern {"source":["aws.ecs"],"detail-type":["ECS Service Action"]}: one with resources=[<bad service ARN>], one with resources=[<good service ARN>], one with resources=[<good service ARN>] plus detail.eventName in [SERVICE_TASK_CONFIGURATION_FAILURE, SERVICE_STEADY_STATE]; give each an SQS target.
3. RegisterTaskDefinition twice in one family: one with a pullable image tag, one with a nonexistent tag.
4. CreateService for each (FARGATE, desiredCount 1, awsvpc with assignPublicIp ENABLED, deploymentCircuitBreaker disabled).
5. ReceiveMessage on the three queues: no 'ECS Service Action' event ever arrives on any of them.
