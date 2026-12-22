Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr__ecs__logs.deploy-ecs-service-rollback-on-missing-ecr-image
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# cloudwatch__ecr__ecs__logs: an ECS service whose task image is missing from ECR never reaches a rollback verdict — the deployment scenario is killed at its budget

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService / UpdateService (deployment rollback on an unpullable image)

## Description
Cause 1 of 1: an ECS service deployment whose task definition names an image that does not exist in ECR never settles, so no rollback is ever observed.
AWS: recorded behavior only — a service deployment whose tasks cannot pull their image fails its tasks with a pull failure, the deployment circuit breaker/rollback marks the deployment FAILED and the service rolls back to the last good task set; the service's events and the deployment's rolloutState reach a terminal value well inside the check's budget.
Emulator: nothing in the chain reaches a terminal state. The check's process outlived its 60s budget and was killed with no verdict, so the emulator never reported a failed task, a failed deployment or a rollback for the unpullable image.
Why: a client that waits on a deployment's rolloutState (or on services-stable) to learn that a bad image was rolled back waits forever; a CI/CD gate built on the circuit breaker never fires, and the failure is indistinguishable from a slow but healthy rollout.
Fix: the ECS service-deployment state machine (task placement + deployment rolloutState transitions) in the ecs handler/state — a task whose image cannot be resolved in ECR must fail with a pull failure and drive the deployment to a terminal FAILED/rolled-back state.
Traces: cloudwatch__ecr__ecs__logs.deploy-ecs-service-rollback-on-missing-ecr-image

Note: the open issue 20261216T164816Z-cloudwatch-ecr-ecs-2-net-new-causes-a.md describes a Fargate RunTask task that never settles to RUNNING under the `cloudwatch__ecr__ecs` service token; it does not carry this check's replay key and does not cover this service deployment/rollback path.

## Evidence
cloudwatch__ecr__ecs__logs.deploy-ecs-service-rollback-on-missing-ecr-image:
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected: the deployment for the missing image reaches a terminal failed state and the service rolls back to the previous task definition, observable through DescribeServices (deployments[].rolloutState / events).
  Actual: no terminal state is ever reported; the check reaches no verdict.

## Steps to Reproduce
1. Create an ECR repository but do not push the tag the task definition names.
2. Register a task definition referencing <repo>:<missing-tag> and create an ECS service for it with deployment circuit breaker + rollback enabled.
3. Poll DescribeServices for the deployment's rolloutState and the service events — no pull failure, no FAILED deployment and no rollback is ever reported; the scenario runs out its budget.
