Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr__ecs__logs.deploy-ecs-service-rollback-on-missing-ecr-image
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 1e6403c2010f417837fa8b1ea9a49cfb11221d58

# cloudwatch__ecr__ecs__logs: an ECS service on an unpushed ECR image tag never records CannotPullContainerError on a stopped task, so the missing-image differential reaches no verdict

> _Note: this issue was identified against the code base at commit `1e6403c2010f417837fa8b1ea9a49cfb11221d58`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
1 net-new root cause in the ECS task failure path for an unresolvable container image: a service whose task definition names a tag that was never pushed to its ECR repository must produce a STOPPED task carrying CannotPullContainerError and keep runningCount 0, while a sibling service on a real public image reaches runningCount >= 1. Against the emulator the check is killed at its 60 s budget with no assertion fired.

Cause 1 of 1: neither side of the differential settles — no STOPPED task recording CannotPullContainerError appears for the missing-image service, and the positive-control service's runningCount is never observed reaching 1.
  AWS:      Smithy (com.amazonaws.ecs#DescribeTasks, readonly, returns tasks/failures): a task that cannot start reaches lastStatus STOPPED and reports the failure on the container (`containers[].reason`) and/or `stoppedReason`. For an image reference that cannot be resolved, AWS's reason text is the CannotPullContainerError class — fixed text `CannotPullContainerError: ` followed by the variable part the registry produced for that reference (e.g. the manifest/tag-not-found detail for `<repositoryUri>:<tag>`); the requirement is the CannotPullContainerError classification and the service keeping runningCount 0, not any one run's registry wording. ListTasks with desiredStatus=STOPPED must list that task. A service on a pullable public image reaches runningCount >= 1.
  Emulator: "the check timed out: its process outlived its 60s budget and was killed" — the poll for a stopped task recording CannotPullContainerError never converges, so the check's assertions (CannotPullContainerError present, runningCount 0, positive control running) never execute and no reason string is produced at all.
  Why:      a client gets no diagnosis for the single most common ECS deployment failure: the service neither starts nor reports why. A deploy on a bad tag looks indistinguishable from a slow one, and rollback automation keyed on CannotPullContainerError never triggers.
  Fix:      the ECS task lifecycle in this service's state — the component that must drive a task whose image cannot be resolved to STOPPED and stamp the CannotPullContainerError reason on the container and the task — plus the service reconciliation that keeps runningCount at 0 and records the failed launches; not the DescribeTasks/ListTasks serializers.
  Emulator-side note: nothing runner-attributable is involved — no missing tool, no TLS/name-resolution failure of the runner, and no assertion on an account-specific or live-only value.
  Traces:   failing check cloudwatch__ecr__ecs__logs.deploy-ecs-service-rollback-on-missing-ecr-image. Related open issues on other headings, none of which carries this check's replay key: 20261207T053702Z-ec2-ecr-ecs-a-fargate-task-whose-image-tag-cannot-be.md, 20261206T234542Z-ec2-ecr-ecs-a-fargate-task-on-an-unpushed-ecr-tag.md.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 1259/1343 passed, 58 mismatched, 26 errored, bootstrap_signal false.

Service heading `### cloudwatch__ecr__ecs__logs`: 11/13 (85%), 1 failed (1 unloadable). The check below is NOT marked ALREADY FILED and NOT marked OWNED by any open issue.

[mismatch] cloudwatch__ecr__ecs__logs.deploy-ecs-service-rollback-on-missing-ecr-image
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): ListTasks(desiredStatus=STOPPED) for the missing-image service lists at least one task, DescribeTasks reports `containers[].reason` (or `stoppedReason`) containing CannotPullContainerError for the `<repositoryUri>:does-not-exist` reference, DescribeServices reports runningCount 0 for that service, and the positive-control service on a pullable public image reaches runningCount >= 1.
Actual: no comparison happens — the poll for a stopped task recording CannotPullContainerError runs and the process is killed at its 60 s budget. Repository, cluster and service names are generated per run and are not part of the requirement; the requirement is the CannotPullContainerError classification on a STOPPED task plus runningCount 0.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateCluster (ECS) and CreateRepository (ECR); push NOTHING to the repository.
3. Create a task-execution role, then CreateService (FARGATE, awsvpc, assignPublicIp=ENABLED, desiredCount>=1) whose container image is `<repositoryUri>:does-not-exist`.
4. Poll ListTasks(cluster, serviceName, desiredStatus='STOPPED') and DescribeTasks on the results, looking for a container `reason` or `stoppedReason` containing CannotPullContainerError. Expected: it appears. Observed: it never does.
5. DescribeServices for that service: runningCount must be 0.
6. CreateService a second, positive-control service on a pullable public image and poll DescribeServices until runningCount >= 1. Expected: it rises. Observed: the check is killed at its 60 s budget before any of steps 4-6 produce a verdict.
