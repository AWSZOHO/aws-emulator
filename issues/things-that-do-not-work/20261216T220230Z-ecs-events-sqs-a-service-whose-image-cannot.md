Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: abafe1f8861317210adcb1f8c3ed1f1a5f690f85

# ecs__events__sqs: a service whose image cannot be pulled emits no SERVICE_TASK_CONFIGURATION_FAILURE event

> _Note: this issue was identified against the code base at commit `abafe1f8861317210adcb1f8c3ed1f1a5f690f85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService / Service Action event

## Description
Cause 1 of 1: the failure event for an unpullable container image is never delivered, so neither the failure nor its scoping to the failing service can be observed.

AWS: recorded behaviour only (ECS service action events). A service whose image cannot be pulled emits an `ECS Service Action` event of type SERVICE_TASK_CONFIGURATION_FAILURE at ERROR level with reason CannotPullContainerError, scoped to that service's ARN; a rule scoped to a healthy sibling service receives only its SERVICE_STEADY_STATE and never the failure.

Emulator: the check waited for that event and its process outlived its 60s budget and was killed, so no SERVICE_TASK_CONFIGURATION_FAILURE event was produced at all and the negative leg (the sibling's rule not receiving it) is vacuous.

Why: a client that alarms on ECS service action events never learns that its service cannot pull its image — the service simply never reaches steady state with no event explaining why.

Fix: the ECS service scheduler's event emission — publish the SERVICE_TASK_CONFIGURATION_FAILURE service action event (reason CannotPullContainerError), scoped to the failing service's ARN.

Traces: ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling.

## Evidence
Expected: an 'ECS Service Action' event, detail type SERVICE_TASK_CONFIGURATION_FAILURE / eventType ERROR / reason CannotPullContainerError, on the rule scoped to the failing service only.
Actual: no such event — 'the check timed out: its process outlived its 60s budget and was killed'.

## Steps to Reproduce
1. Create two ECS services in one cluster: one with a pullable image, one with an image that cannot be pulled.
2. Create EventBridge rules for 'ECS Service Action' scoped to each service ARN, each targeting its own queue.
3. Poll both queues: the healthy service's SERVICE_STEADY_STATE may arrive, but the failing service's SERVICE_TASK_CONFIGURATION_FAILURE never does.
