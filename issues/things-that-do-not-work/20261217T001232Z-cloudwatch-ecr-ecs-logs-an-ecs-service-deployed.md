Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr__ecs__logs.deploy-ecs-service-rollback-on-missing-ecr-image
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# cloudwatch__ecr__ecs__logs: an ECS service deployed on a missing ECR image never produces a stopped task or a rollback, so the deployment-failure path never settles

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Cause 1 of 1: a service whose task definition names an ECR image tag that was never pushed produces no observable failure.
AWS: CreateService/UpdateService on a task definition whose image cannot be pulled launches tasks that stop with stopCode TaskFailedToStart and a CannotPullContainerError stoppedReason; DescribeServices records the failure in its events, the deployment does not reach a steady state and (with a deployment circuit breaker / rollback configured) rolls back to the last healthy task definition.
Emulator: nothing happens — the check polls the service's tasks and deployment for the stopped task, its CannotPullContainerError reason and the rollback, and is killed at its 60 s cap without any of them appearing.
Why: a client cannot observe that a deploy failed because of a bad image: the service neither reports a failing task nor rolls back, so a broken rollout is indistinguishable from one still converging and a CI gate waits forever.
Fix: the ECS service-deployment component (launch the service's tasks, fail them with TaskFailedToStart/CannotPullContainerError when the image does not resolve in the registry, record the service event and drive the deployment's rollback).
Note: open issue 20261216T164816Z-cloudwatch-ecr-ecs-logs-an-ecs-service-on.md describes the same missing signal; it did not carry this check's replay key, so it is recorded here.
Traces: cloudwatch__ecr__ecs__logs.deploy-ecs-service-rollback-on-missing-ecr-image.

## Evidence
cloudwatch__ecr__ecs__logs.deploy-ecs-service-rollback-on-missing-ecr-image — 'Error: the check timed out: its process outlived its 60s budget and was killed'. The check creates a repository, deploys a service on a task definition referencing an unpushed tag, and polls for a stopped task carrying CannotPullContainerError and for the deployment's rollback; no stopped task, no stoppedReason and no rollback ever appear.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite.
2. CreateRepository but push nothing; RegisterTaskDefinition (FARGATE/awsvpc) whose containerDefinitions[].image is '<repositoryUri>:<never-pushed-tag>'; CreateService with desiredCount 1 on a cluster, then poll ListTasks/DescribeTasks and DescribeServices -> no task is ever launched or stopped, no CannotPullContainerError is recorded and the deployment never fails or rolls back.
