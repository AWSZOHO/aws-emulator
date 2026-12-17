Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__events__sqs.ecs-deployment-state-change-events-deliver-in-progress-then-failed
Issue-Key: ecs__events__sqs.ecs-deployment-state-change-events-deliver-in-progress-then-failed|_settle_rule#11|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.eventbridge#AWSEvents com.amazonaws.sqs#AmazonSQS
Issue-Commit: 12dd2ba5625469a41ccea35362f6cc863118630b

# ecs__events__sqs: no 'ECS Deployment State Change' event ever reaches an EventBridge rule's SQS target, so the deployment-eventing check reaches no verdict

> _Note: this issue was identified against the code base at commit `12dd2ba5625469a41ccea35362f6cc863118630b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Cause 1 of 1: an ECS service deployment emits no 'ECS Deployment State Change' event onto the default event bus, so an EventBridge rule scoped to the service's ARN never delivers SERVICE_DEPLOYMENT_IN_PROGRESS / SERVICE_DEPLOYMENT_COMPLETED / SERVICE_DEPLOYMENT_FAILED to its SQS target and the check burns its whole budget without an observable step (failing check: ecs__events__sqs.ecs-deployment-state-change-events-deliver-in-progress-then-failed).

AWS: Amazon ECS publishes service deployment state change events to the default EventBridge bus for every service that uses the rolling-update (ECS) deployment controller (AWS docs: "Amazon ECS service deployment state change events", https://docs.aws.amazon.com/AmazonECS/latest/developerguide/ecs_service_deployment_events.html). Each event carries source "aws.ecs", detail-type "ECS Deployment State Change", resources containing the service ARN (arn:aws:ecs:<region>:<account>:service/<cluster>/<service>), and a detail object whose eventType is INFO for SERVICE_DEPLOYMENT_IN_PROGRESS and SERVICE_DEPLOYMENT_COMPLETED and ERROR for SERVICE_DEPLOYMENT_FAILED, whose eventName is that value, and whose deploymentId is the id DescribeServices reports for that deployment (the eventType/eventName/deploymentId pairing and the detail-type/source/resources fields are the requirement; the concrete ids, cluster and service names are per-run values). The failed flavour is emitted when the deployment circuit breaker trips: Smithy com.amazonaws.ecs#DeploymentCircuitBreaker{enable, rollback} "determines whether a service deployment will fail if the service can't reach a steady state", and com.amazonaws.ecs#Deployment.rolloutState (enum DeploymentRolloutState [COMPLETED, FAILED, IN_PROGRESS]) documents that "If the service fails to reach a steady state and circuit breaker is turned on, the deployment transitions to a FAILED state".

Emulator: recorded behavior only — the check reaches no verdict at all. It creates a dedicated VPC/subnet, an ECS cluster, a good and an unpullable task-definition revision, an SQS queue whose policy admits only the rule's ARN, and an EventBridge rule on {"source":["aws.ecs"],"detail-type":["ECS Deployment State Change"],"resources":[<service ARN>]} with that queue as its only target; it then creates the service with deploymentCircuitBreaker {enable:true, rollback:true} and long-polls the queue. No 'ECS Deployment State Change' message is ever received, so the drain loop and the deployment polls run until the harness kills the check ("Check timed out after 60.0s"). Nothing in the run shows the IN_PROGRESS/COMPLETED positive-control legs ever being satisfied.

Why: a client that watches service rollouts through EventBridge (release gates, rollback alarms, deployment notifiers, Step Functions rollout orchestrators) receives nothing at all. An empty queue is indistinguishable from "the deployment is still in progress", so such a client hangs forever instead of observing a completed or a circuit-breaker-failed rollout, and the ERROR-vs-INFO eventType distinction a deployment alarm keys on never exists.

Fix: the ECS service-deployment state machine in the ecs service crate's state must publish an 'ECS Deployment State Change' envelope to the EventBridge default bus on each deployment transition (IN_PROGRESS on deployment start, COMPLETED on reaching steady state, FAILED when the circuit breaker trips), with source/detail-type/resources set as above and detail{eventType, eventName, deploymentId} projected from the deployment record; the eventbridge crate's rule-matching and SQS target delivery path then carries it to the target.

Neighbouring open issues that do NOT cover this: 20261208T152337Z-ecs-events-sqs-no-ecs-service-action-event--r2.md covers the 'ECS Service Action' detail-type, 20261206T030147Z-cloudwatch-ecr-ecs-no-ecs-task-state-change.md covers 'ECS Task State Change', and 20261110T175605Z-ecs-service-deployments-never-reflect-the-circuit-breaker.md covers the control-plane circuit-breaker reads (DescribeServices/ListServiceDeployments/DescribeServiceDeployments) but no EventBridge emission. None of them carries this check's replay key.

Traces: ecs__events__sqs.ecs-deployment-state-change-events-deliver-in-progress-then-failed.

## Evidence
Behavioral replay of suite simparity-behavioral-aws-v1 against the emulator built from this checkout: 1086/1168 passed; service heading ### ecs__events__sqs 2/4 (50%).

[mismatch] ecs__events__sqs.ecs-deployment-state-change-events-deliver-in-progress-then-failed — "Error: Check timed out after 60.0s". The check's own assertions state the expectation: "the healthy deployment must deliver a SERVICE_DEPLOYMENT_IN_PROGRESS event to the queue behind the rule" and "... a SERVICE_DEPLOYMENT_COMPLETED event ...", each event's detail.deploymentId equal to the PRIMARY deployment id DescribeServices reports, detail.eventType == INFO for COMPLETED, and after the unpullable revision is deployed "a SERVICE_DEPLOYMENT_FAILED event must be delivered to the consumer" with detail.deploymentId equal to the failed deployment id and detail.eventType == ERROR. The queue policy admits only this rule's ARN and the rule matches only detail-type 'ECS Deployment State Change', so an empty queue means ECS published nothing, not that something was filtered out.

Expected (AWS): three envelopes on the default bus with source 'aws.ecs', detail-type 'ECS Deployment State Change', resources [<service ARN>], detail.eventName in {SERVICE_DEPLOYMENT_IN_PROGRESS, SERVICE_DEPLOYMENT_COMPLETED, SERVICE_DEPLOYMENT_FAILED} and detail.eventType INFO/INFO/ERROR respectively, each naming the matching deploymentId.
Actual (emulator): no message of that detail-type is ever delivered; the check is killed at the 60s budget with no observable step. Cluster, service, queue and rule names, deployment ids and timestamps in the run are per-run values; the requirement is the existence, routing and detail fields of the events.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite check ecs__events__sqs.ecs-deployment-state-change-events-deliver-in-progress-then-failed.
2. Create an SQS queue, an EventBridge rule with EventPattern {"source":["aws.ecs"],"detail-type":["ECS Deployment State Change"],"resources":["arn:aws:ecs:<region>:<account>:service/<cluster>/<service>"]} and the queue as its single target, with a queue policy that allows events.amazonaws.com only for that rule ARN.
3. Create an ECS cluster, register a task-definition revision whose image can be pulled, and CreateService (launchType FARGATE, desiredCount 1, awsvpc networking) with deploymentConfiguration.deploymentCircuitBreaker {enable:true, rollback:true} under exactly the service name the rule's resources entry was built from.
4. Long-poll the queue: AWS delivers an 'ECS Deployment State Change' message with detail.eventName SERVICE_DEPLOYMENT_IN_PROGRESS (eventType INFO) and, once the deployment reaches steady state, SERVICE_DEPLOYMENT_COMPLETED (eventType INFO), both naming the PRIMARY deployment id. The emulator delivers nothing.
5. UpdateService onto a revision whose image cannot be pulled and keep polling: AWS trips the circuit breaker and delivers SERVICE_DEPLOYMENT_FAILED with detail.eventType ERROR naming the failed deploymentId. The emulator delivers nothing, and the check is killed at its budget.
