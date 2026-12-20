Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr__ecs__logs.deploy-ecs-service-rollback-on-missing-ecr-image
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f13c9ffd9ac688682750734e00fb598299bd77e1

# cloudwatch__ecr__ecs__logs: a service whose image tag was never pushed never records CannotPullContainerError, so the missing-image rollback reaches no verdict

> _Note: this issue was identified against the code base at commit `f13c9ffd9ac688682750734e00fb598299bd77e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
Cause 1 of 1 — an ECS service created against an ECR image tag that was never pushed produces no stopped task carrying CannotPullContainerError, so the check's first observable (a STOPPED task whose container reason names the pull failure) never appears and the whole check is killed at its budget with no verdict. Failing check: cloudwatch__ecr__ecs__logs.deploy-ecs-service-rollback-on-missing-ecr-image.

AWS: Smithy (services/service-com-amazonaws-ecs-amazonec2containerservicev20141113) models Task$lastStatus / Task$desiredStatus ("For more information, see Task Lifecycle"), Task$stopCode ("The stop code indicating why a task was stopped... see Stopped tasks error codes"), Task$stoppedReason and Container$reason ("A short (1024 max characters) human-readable string to provide additional details about a running or stopped container"). On AWS, a service task whose image reference cannot be resolved is launched, fails the image pull and moves to desiredStatus/lastStatus STOPPED with the container's `reason` carrying the fixed classifier `CannotPullContainerError:` followed by the runtime's variable detail (the registry/tag that could not be resolved), while DescribeServices keeps runningCount 0 and the service keeps retrying. The classifier string is the requirement; the trailing detail is a value from the request and the registry state.

Emulator: ListTasks(desiredStatus="STOPPED") for the service never yields a task whose Container$reason (or Task$stoppedReason) contains CannotPullContainerError — the poll finds nothing for the whole 180 s inner budget, and the check's process is killed at its 60 s harness budget without reaching any assertion. No refusal and no error code are involved: the control plane accepts CreateService and then nothing ever fails the pull.

Why: a client cannot tell a bad image reference from a healthy deployment. The documented diagnosis path for a stuck deployment (DescribeServices runningCount 0 plus a stopped task whose reason names the pull error) returns nothing, so deployment-failure handling, alarms on failed launches and rollback logic built on it are all unverifiable and silently look like success.

Fix: the ECS task-launch/placement state machine (the component that drives a task's PENDING -> STOPPED transition and writes stopCode/stoppedReason and the per-container reason) must resolve the container image before reporting the task as placed and must record the CannotPullContainerError classification on the container when the reference cannot be resolved, keeping the service's runningCount at 0.

Traces: cloudwatch__ecr__ecs__logs.deploy-ecs-service-rollback-on-missing-ecr-image.

## Evidence
[mismatch] cloudwatch__ecr__ecs__logs.deploy-ecs-service-rollback-on-missing-ecr-image
Error: the check timed out: its process outlived its 60s budget and was killed

The check creates a cluster, an ECR repository with nothing pushed to it, and a service on "<repositoryUri>:does-not-exist", then polls:
  _poll_until(_find_pull_error, lambda r: "CannotPullContainerError" in r, timeout_s=180.0, interval_s=10.0,
              description="a stopped task recording CannotPullContainerError")

Expected (AWS): within minutes, ListTasks(cluster, serviceName, desiredStatus="STOPPED") returns at least one task and DescribeTasks shows a container with reason starting "CannotPullContainerError:" (variable trailing detail naming the unresolvable reference); DescribeServices reports runningCount 0.
Actual (emulator): the stopped-task list stays empty / no container or task reason ever contains CannotPullContainerError, so the poll never satisfies and the check is killed with no assertion result.

No per-run value (host, port, generated names, timestamps) is part of this requirement — only the absence of the stopped task and of the CannotPullContainerError classifier.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateCluster, then CreateRepository and push nothing to it.
3. RegisterTaskDefinition (FARGATE, awsvpc) with containerDefinitions[0].image = "<repositoryUri>:does-not-exist" and an execution role.
4. CreateService with desiredCount 1 and that task definition.
5. Poll ListTasks(cluster=..., serviceName=..., desiredStatus="STOPPED") and DescribeTasks on the results.
   -> AWS: a stopped task appears whose container reason begins "CannotPullContainerError:"; DescribeServices reports runningCount 0.
   -> Emulator: no stopped task ever appears and no reason ever carries CannotPullContainerError.
6. Re-replay cloudwatch__ecr__ecs__logs.deploy-ecs-service-rollback-on-missing-ecr-image.
