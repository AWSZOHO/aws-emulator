Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 0b1db9f8c813fdc640df1b5ff5e67334931229cd

# ecs__events__sqs: a service whose image cannot be pulled emits no 'ECS Service Action' event, so neither SERVICE_TASK_CONFIGURATION_FAILURE nor the healthy sibling's SERVICE_STEADY_STATE ever reaches a rule

> _Note: this issue was identified against the code base at commit `0b1db9f8c813fdc640df1b5ff5e67334931229cd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Cause 1 of 1: an ECS service never publishes 'ECS Service Action' events, so the unpullable-image failure event and the healthy sibling's steady-state event never reach their EventBridge rules and the negative-delivery differential reaches no verdict.

AWS: recorded behavior only (AWS docs: 'Amazon ECS service action events'). On AWS, a FARGATE service whose task definition names a tag that cannot be pulled keeps failing task starts (deployment circuit breaker off) and publishes an 'ECS Service Action' event with detail.eventName SERVICE_TASK_CONFIGURATION_FAILURE, detail.eventType ERROR, resources == [the failing service's ARN], detail.clusterArn == the cluster's ARN and a detail.reason beginning 'CannotPullContainerError' and naming the unpullable tag; a healthy sibling service in the same cluster publishes SERVICE_STEADY_STATE with detail.eventType INFO scoped to its own service ARN, and a rule scoped to the healthy service never receives the failing service's event. Smithy (com.amazonaws.ecs): CreateService returns Service.serviceArn, which is the value the rules' `resources` patterns are scoped to; the event bodies themselves are not modelled.

Emulator: the check reaches no verdict — 'the check timed out: its process outlived its 60s budget and was killed'. The run never left the barrier loop that waits (bounded, 300 s) for SERVICE_TASK_CONFIGURATION_FAILURE on the failing service's queue and SERVICE_STEADY_STATE on both healthy-scoped queues, so no 'ECS Service Action' event of any kind was observed and nothing about the event bodies or the absence assertion could be graded.

Why: a client that watches service health through EventBridge is blind — a service that can never place a task looks the same as a healthy one, no CannotPullContainerError reason is ever surfaced, and the steady-state signal that deployment tooling waits on never arrives, so such tooling waits until its own timeout instead of being told the deployment is failing.

Fix: the ECS service scheduler/deployment path that must emit 'ECS Service Action' events (SERVICE_TASK_CONFIGURATION_FAILURE with eventType ERROR and the CannotPullContainerError reason, SERVICE_STEADY_STATE with eventType INFO) onto the default event bus scoped to the individual service ARN and cluster ARN. Open issues 20261216T220230Z-ecs-events-sqs-a-service-whose-image-cannot.md, 20261216T175229Z-ecs-events-sqs-an-unpullable-image-ecs-service.md and 20261208T152337Z-ecs-events-sqs-no-ecs-service-action-event--r2.md describe the same area but none carries this check's replay key, so this check is still ungated.

Traces: ecs__events__sqs.xsvc-ecs-1-unpullable-image-task-configuration-failure-not-delivered-to-sibling.

## Evidence
Expected: within the check's event window, the rule scoped to the failing service's ARN receives an 'ECS Service Action' event with detail.eventName SERVICE_TASK_CONFIGURATION_FAILURE, detail.eventType ERROR, detail.reason starting 'CannotPullContainerError' and naming the bad tag, and resources == [the bad service ARN]; the two rules scoped to the healthy service receive SERVICE_STEADY_STATE (eventType INFO) and never the failure event.

Actual (replay report, verdict mismatch): 'Error: the check timed out: its process outlived its 60s budget and was killed' — the barrier that waits for the first of those events never completed, so no 'ECS Service Action' event was delivered to any of the three queues.

## Steps to Reproduce
1. Create an ECS cluster and three EventBridge rules on {"source":["aws.ecs"],"detail-type":["ECS Service Action"]}: one scoped to the failing service's predicted ARN, one to the healthy service's ARN, and a near-miss scoped to the healthy ARN with detail.eventName in [SERVICE_TASK_CONFIGURATION_FAILURE, SERVICE_STEADY_STATE]; give each an SQS target.
2. Register two task definitions in one family, one on a pullable image tag and one on a tag that was never pushed.
3. CreateService twice (FARGATE, desiredCount 1, awsvpc public networking, deploymentCircuitBreaker disabled): the bad one on the unpullable tag, the good one on the pullable tag.
4. Poll the three queues for 'ECS Service Action' events.
5. Observe that no event is ever delivered; the check is killed at its budget with the barrier unmet.
