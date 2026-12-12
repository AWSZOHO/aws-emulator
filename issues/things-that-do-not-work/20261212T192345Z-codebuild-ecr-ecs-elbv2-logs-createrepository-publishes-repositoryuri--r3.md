Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image|run#2|AssertionError|assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served|run#2|AssertionError|assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 7a22b5e4f7ed15881a9c14c4f6b81eed8c57401f

# codebuild__ecr__ecs__elbv2__logs: CreateRepository publishes repositoryUri on the unserved <registryId>.dkr.ecr.<region>.localhost:<port> authority, so the container CI/CD chain can never push or pull the built image

> _Note: this issue was identified against the code base at commit `7a22b5e4f7ed15881a9c14c4f6b81eed8c57401f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
Cause 1 of 1: the repository URI ECR publishes for a newly created repository names a host the emulator does not serve, so the very first step of the container CI/CD chain (hand the repositoryUri to CodeBuild to docker push, and to the ECS task definition to pull) is unusable. Both container-chain checks fail at that published address, before any build, image, task or ALB response is produced. Failing checks: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image, codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served.

AWS: Smithy com.amazonaws.ecr#Repository$repositoryUri — "The URI for the repository. You can use this URI for container image push and pull operations." On real AWS, CreateRepository/DescribeRepositories answer HTTP 200 with repositoryUri = <registryId>.dkr.ecr.<region>.<dnsSuffix>/<repositoryName>, an authority that both carries the registry identity (account id, dkr.ecr, region) AND is reachable by a client as a registry endpoint: a docker login/push/pull against it succeeds. The fixed text of the layout is the registry label chain '<registryId>.dkr.ecr.<region>.<domain>' followed by '/<repositoryName>'; the registry id, region, domain, repository name and (for an emulator) the port are variable parts taken from the request and the emulator's own serving configuration — they are never literal values from one run.

Emulator: CreateRepository succeeds (no error code, no non-2xx) but publishes repositoryUri with a synthetic '.localhost' registry authority plus the emulator's ephemeral port, e.g. '<registryId>.dkr.ecr.<region>.localhost:<port>/<repositoryName>'. That host is not one of the emulator's own hosts and resolves/answers nowhere: the harness's published-address check rejects it with "the emulator published https://<registryId>.dkr.ecr.<region>.localhost:<port>/<repositoryName>: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://<emulator host>:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". The announced address must be an address the emulator is actually reached on while still carrying the registry labels (e.g. the serving host:port, or a per-resource listener that answers for the registry name).

Why: a client that does what AWS documents — take repositoryUri and push/pull the image with it — cannot reach anything. Every container delivery flow built on the emulator breaks at the first hop: CodeBuild cannot push the built image, ECS cannot pull it by tag or digest, and nothing downstream (target registration, ALB body, circuit-breaker rollback) can ever be exercised or distinguished from a genuine build/deploy failure.

Fix: the ECR repository-URI minting used by the CreateRepository handler and every Repository-shaped response (DescribeRepositories, DeleteRepository, CFN-provisioned repositories) — it must derive the published authority from the address the emulator actually serves, not from a hard-coded '.localhost' registry name, and the registry data plane must answer on whatever authority it publishes.

Note on neighbours: open issue 20261129T200734Z-ecr-repositoryuri-is-published-on-the-unserved-localhost.md and the 'ecr' DescribeRepositories issues (e.g. 20261211T124426Z-, 20261211T082532Z-) describe the same family under the 'ecr' service heading but do not carry these two check ids; this failure is reported under the heading the suite lists it on. The identical signature was previously claimed fixed by 20261209T061539Z-codebuild-ecr-ecs-elbv2-logs-createrepository-publishes-repositoryuri--r2.md, 20261206T014832Z-, 20261129T072206Z-, 20261126T025732Z- and 20261124T134157Z-; the call is NOT refused (CreateRepository returns 200), so this is filed as the currently observed divergence rather than a reopened refusal. Open issue 20261212T114916Z-codebuild-ecr-ecs-elbv2-logs-both-container-ci--r4.md carries the same two check ids but is keyed on a no-verdict 60 s stall; the checks now fail fast on this published address instead.

Traces: both container CI/CD-chain checks, which assert the published repositoryUri is dialable immediately after CreateRepository.

## Evidence
[mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image
Actual: AssertionError at `assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}"))` — "the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:42007/sim2real-xsvc-ecr-75e84ae90981: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:33945/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". (The account id, region, repository name, and both port numbers are per-run values; the defect is the unserved '.localhost' registry authority.)

[mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Actual: same assertion, same shape — "the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:39929/sim2real-xsvc-ecr-1164cfde686d: its host is not one of the emulator's own hosts ...".

Expected (AWS): CreateRepository answers 200 with a repositoryUri whose authority carries the registry labels '<registryId>.dkr.ecr.<region>.<domain>' and is reachable for container push/pull — in the emulator that means an address it actually serves (its own host:port, or a per-resource listener answering for that registry name), so `docker push <repositoryUri>:<tag>` from the CodeBuild build and the ECS image pull by `<repositoryUri>@<digest>` both connect.

## Steps to Reproduce
1. Call ecr.CreateRepository with a fresh repository name.
2. Read Repository.repositoryUri from the 200 response (DescribeRepositories reports the same value).
3. Attempt to reach that authority (e.g. open an HTTPS connection to https://<repositoryUri>, or docker login/push against it). Observed: the host is '<registryId>.dkr.ecr.<region>.localhost:<port>', an authority the emulator does not serve, so the connection has nowhere to go.
4. Intended continuation (both checks): codebuild.CreateProject + StartBuild with a buildspec that docker-pushes a marker image to that repositoryUri, ecs.RegisterTaskDefinition pinning '<repositoryUri>@<digest>', elbv2 target group + ALB + listener, ecs.CreateService with the deployment circuit breaker, then assert the ALB serves the build's marker body (roll-forward) and that an unhealthy build is rolled back while the previous body keeps being served.
