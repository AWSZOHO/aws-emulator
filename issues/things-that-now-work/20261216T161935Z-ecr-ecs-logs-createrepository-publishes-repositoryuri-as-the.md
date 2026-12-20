Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull
Issue-Key: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task|_pull_through_cache_repo#4|AssertionError|assert ".dkr.ecr." in uri, uri
Issue-Key: ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull|_pull_through_cache_repo#3|AssertionError|assert ".dkr.ecr." in uri, uri
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f13c9ffd9ac688682750734e00fb598299bd77e1

# ecr__ecs__logs: CreateRepository publishes repositoryUri as the emulator's bare host:port, so no pull-through-cache image URI can be formed

> _Note: this issue was identified against the code base at commit `f13c9ffd9ac688682750734e00fb598299bd77e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
Cause 1 of 1 — CreateRepository serializes Repository$repositoryUri as the emulator's own listening socket plus the repository name instead of an ECR registry DNS authority. Failing checks: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task, ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull.

AWS: Smithy (services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921) Repository$repositoryUri — "The URI for the repository. You can use this URI for container image push and pull operations." AWS composes the value as <registryId>.dkr.ecr.<region>.<dns-suffix>/<repositoryName>, and for a pull-through-cache repository the name is itself <ecrRepositoryPrefix>/<upstream-image-path>. FIXED text of the template: the label ordering with the literal labels `dkr` and `ecr` in the positions <registryId>.dkr.ecr.<region>., and no port. VARIABLE parts: the registry id (= Repository$registryId = the calling account), the call's region, the served DNS suffix and the requested repository name. The check only requires the substring ".dkr.ecr." in the value, so no particular account, region or suffix is a requirement; the per-run host, port and generated prefix in the recording are values filling the template, not part of it.

Emulator: CreatePullThroughCacheRule succeeds and CreateRepository answers HTTP 200 (no status or error-code divergence) with $.repository.repositoryUri equal to <emulator-host>:<emulator-port>/<prefix>/docker/library/busybox — this run recorded 127.0.0.1:45879/sim2real-xsvc-ptc-cd409c8be7dc/docker/library/busybox. The authority has no registry-id label, no `dkr`/`ecr` labels, no region label, and carries a port.

Why: the documented use of the field is to be a container image reference. A client that feeds it to an ECS task definition's containerDefinitions[].image (or a pod spec, a Lambda ImageUri, or `docker pull`) addresses the emulator's control-plane socket rather than a registry, so the pull-through import never happens, the cache repository is never populated by the pull, and everything downstream (the task reaching RUNNING, the awslogs stream, and the negative leg that must distinguish an execution role lacking ecr:GetAuthorizationToken from a successful pull) cannot be exercised at all. Because the authority is the per-run socket, task definitions built from the API's own answer are also not reproducible between runs.

Fix: the ECR Repository serializer / the component that derives repositoryUri from state (registry id, region, repository name) must emit the registry DNS authority on CreateRepository as well as DescribeRepositories, and the emulator must answer registry (push/pull) traffic on the authority it announces — publish the registry-DNS form AND serve it, not one traded for the other.

Related already-open issues that describe the same serializer but which the replay report does not record as carrying these checks' replay keys: 20261216T125258Z-ecr-ecs-logs-createrepository-serves-repositoryuri-as-the.md, 20261208T105120Z-ecr-ecs-iam-describerepositories-serves-repositoryuri-as-the.md, 20261211T001422Z-ec2-ecr-ecs-repositoryuri-carries-an-extra-registryid.md and 20261124T024116Z-cloudformation-cloudwatch-ecr-ecs-elbv2-logs-a-repository.md. One serializer fix should close them together.

Traces: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task (assertion in the shared helper _pull_through_cache_repo, line 122) and ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull (same assertion, line 215).

## Evidence
[mismatch] ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task
  check_ecr__ecs__logs_ecr_pull_through_cache_image_pulled_by_ecs_task.py line 122, in _pull_through_cache_repo:
    assert ".dkr.ecr." in uri, uri
  AssertionError: 127.0.0.1:45879/sim2real-xsvc-ptc-cd409c8be7dc/docker/library/busybox:latest

[mismatch] ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull
  same assertion in the same helper, reached before any ECS or Logs assertion.

Expected (AWS): HTTP 200 from CreateRepository(repositoryName="<prefix>/docker/library/busybox") with $.repository.repositoryUri == <registryId>.dkr.ecr.<region>.<dns-suffix>/<prefix>/docker/library/busybox — registry id first, then the literal labels dkr and ecr, then the region and the DNS suffix, with no port.
Actual (emulator): HTTP 200 with $.repository.repositoryUri == <emulator-host>:<emulator-port>/<prefix>/docker/library/busybox — a bare socket authority carrying none of the required labels.

No status, error code or error message diverges: the 200 body is wrong. Both checks stop here, so their ECS/Logs expectations (task RUNNING, DescribeImages showing the imported image, awslogs stream and marker, CannotPullContainerError vs ResourceInitializationError split) are untested rather than separately claimed divergent.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call CreatePullThroughCacheRule(ecrRepositoryPrefix="<prefix>", upstreamRegistryUrl="public.ecr.aws").
3. Call CreateRepository(repositoryName="<prefix>/docker/library/busybox") and read $.repository.repositoryUri.
   -> AWS: the authority is <registryId>.dkr.ecr.<region>.<dns-suffix> with no port, so the value contains ".dkr.ecr.".
   -> Emulator: the value is <host>:<port>/<prefix>/docker/library/busybox; '".dkr.ecr." in uri' is false.
4. Append ":latest", register it as an ECS container image and RunTask: the reference points at the emulator's control-plane socket, so no import occurs and DescribeImages on the cache repository stays empty.
5. Re-replay ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task and ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull.
