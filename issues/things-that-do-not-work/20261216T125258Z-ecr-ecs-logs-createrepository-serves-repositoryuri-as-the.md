Issue-Severity: HIGH
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: f11c9953761d1ac12cd2e75090480ac4c1fde1b3

# ecr__ecs__logs: CreateRepository serves repositoryUri as the emulator's bare host:port, so no private pull-through-cache image URI can be formed for an ECS task

> _Note: this issue was identified against the code base at commit `f11c9953761d1ac12cd2e75090480ac4c1fde1b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
Cause 1 of 1: in the cross-service pull-through-cache flow, CreateRepository's `Repository$repositoryUri` is serialized as the emulator's own listening socket address followed by the repository name, instead of an ECR registry DNS authority, so the private image URI the flow builds from it (`<repositoryUri>:latest`) addresses the emulator's control-plane socket rather than a registry. Failing checks: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task and ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull. Both fail at the same point in the shared `_pull_through_cache_repo` helper, before any ECS or Logs assertion is reached.

AWS: Smithy (services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921) `Repository$repositoryUri` — "The URI for the repository. You can use this URI for container image `push` and `pull` operations." AWS composes it as `<registryId>.dkr.ecr.<region>.<dns-suffix>/<repositoryName>`; for a pull-through-cache repository the name itself is `<ecrRepositoryPrefix>/<upstream-image-path>`, so the whole value is `<registryId>.dkr.ecr.<region>.<dns-suffix>/<prefix>/<upstream-path>`. The FIXED part of the template is the label ordering and the literal labels `dkr` and `ecr` in the positions `<registryId>.dkr.ecr.<region>.`, with no port; the VARIABLE parts are the 12-digit registry id (= `Repository$registryId` = the calling account), the call's region, the served DNS suffix and the requested repository name. The check only requires the substring `.dkr.ecr.` in the authority, so no particular account, region or suffix is required.

Emulator: CreatePullThroughCacheRule succeeds and CreateRepository answers HTTP 200 (no status or error-code divergence) with `$.repository.repositoryUri` equal to the emulator's bare socket plus the name — recorded runs `127.0.0.1:44987/sim2real-xsvc-ptc-b01d366fdf07/docker/library/busybox` and `127.0.0.1:45027/sim2real-xsvc-ptc-17cd141f1a7b/docker/library/busybox`. The authority contains no `dkr` or `ecr` label, no registry-id label and no region label, and carries a port.

Why: the documented use of the field is exactly to be a container image reference. A client that feeds it into an ECS task definition's `image` (or a Kubernetes pod spec, a Lambda ImageUri, or `docker pull`) points the agent at the emulator's control-plane socket, so the pull-through-cache import never happens, the cache repository is never populated, and nothing downstream of the pull (the task reaching RUNNING, the awslogs stream, and the negative legs that distinguish ResourceInitializationError from CannotPullContainerError for an execution role missing ecr:GetAuthorizationToken or the repository actions) can be exercised at all. Because the authority is the per-run socket, task definitions built from the API's own answer are also not reproducible across runs.

Fix: the ECR `Repository` serializer / the component that computes `repositoryUri` from state (registry id, region, repository name) must emit a registry DNS authority of the documented shape on CreateRepository as well as DescribeRepositories, and the announced authority must be one the emulator actually answers on for registry (push/pull) traffic — publish the registry-DNS form AND serve that host, not one traded for the other.

Related already-open issues, none of which carries either of these checks' replay keys: 20261124T024116Z-ecr-repositoryuri-is-served-as-the-emulator-s.md, 20261129T200734Z-ecr-repositoryuri-is-published-on-the-unserved-localhost.md and 20261208T105120Z-ecr-ecs-iam-describerepositories-serves-repositoryuri-as-the.md. The same serializer fix should close them together.

Traces: ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task (assertion at check_ecr__ecs__logs_ecr_pull_through_cache_image_pulled_by_ecs_task.py line 122) and ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull (same assertion at line 215).

## Evidence
[mismatch] ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task
  _pull_through_cache_repo, line 122: `assert ".dkr.ecr." in uri, uri`
  AssertionError: 127.0.0.1:44987/sim2real-xsvc-ptc-b01d366fdf07/docker/library/busybox:latest

[mismatch] ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull
  _pull_through_cache_repo, line 215: `assert ".dkr.ecr." in uri, uri`
  AssertionError: 127.0.0.1:45027/sim2real-xsvc-ptc-17cd141f1a7b/docker/library/busybox:latest

Expected (AWS): HTTP 200 from CreateRepository(repositoryName="<prefix>/docker/library/busybox") with `$.repository.repositoryUri` == `<registryId>.dkr.ecr.<region>.<dns-suffix>/<prefix>/docker/library/busybox` — registry-id first label, then `dkr`, `ecr`, region, suffix; no port.
Actual (emulator): HTTP 200 with `$.repository.repositoryUri` == `<emulator-host>:<emulator-port>/<prefix>/docker/library/busybox` — a bare socket authority with none of the required labels.

No status, error code or error message divergence is involved: the 200 body is wrong. The hosts, ports, generated prefixes and digests of the recorded runs are per-run values filling the template and are not themselves requirements. Both checks stop at this assertion, so their ECS/Logs expectations (task reaching RUNNING, cache repository populated by the pull, awslogs stream and marker, and the ResourceInitializationError vs CannotPullContainerError split) are untested here, not separately claimed as divergent.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Point an AWS client at the emulator's ECR endpoint and call CreatePullThroughCacheRule(ecrRepositoryPrefix="<prefix>", upstreamRegistryUrl="public.ecr.aws").
3. Call CreateRepository(repositoryName="<prefix>/docker/library/busybox") and read `$.repository.repositoryUri`.
   -> AWS: the authority is `<registryId>.dkr.ecr.<region>.<dns-suffix>` with no port (so the value contains the substring `.dkr.ecr.`), and the path is `<prefix>/docker/library/busybox`.
   -> Emulator: the value is `127.0.0.1:<port>/<prefix>/docker/library/busybox` — `".dkr.ecr." in uri` is false.
4. Append `:latest` to that value and register it as an ECS task definition container `image`, then RunTask: the reference names the emulator's control-plane socket, so no pull-through import occurs and DescribeImages on the cache repository stays empty.
5. Re-replay checks ecr__ecs__logs.ecr-pull-through-cache-image-pulled-by-ecs-task and ecr__ecs__logs.ecs-exec-role-without-ecr-auth-cannot-pull to confirm the fix.
