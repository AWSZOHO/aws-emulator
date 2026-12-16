Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image|run#2|AssertionError|assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served|run#2|AssertionError|assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.codebuild#CodeBuild_20161006 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: e72dbe99eccd8201eed0e94490399c8026b048ad

# codebuild__ecr__ecs__elbv2__logs: CreateRepository publishes repositoryUri on the unserved <registryId>.dkr.ecr.<region>.localhost:<port> authority, so both container CI/CD-chain checks fail at the first step

> _Note: this issue was identified against the code base at commit `e72dbe99eccd8201eed0e94490399c8026b048ad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
One net-new root cause (Cause 1 of 1) behind both failing checks of this service group.

Cause 1 of 1: the ECR repository URI the emulator publishes names a host the emulator does not answer on.
Failing check ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image, codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served.

AWS: Smithy: CreateRepository -> CreateRepositoryResponse.repository (shape com.amazonaws.ecr#Repository) whose member repositoryUri targets Url and is documented "The URI for the repository. You can use this URI for container image push and pull operations"; registryId is @pattern ^[0-9]{12}$ and repositoryName is @length 2-256 with the documented path pattern. On real AWS that URI is the registry authority <registryId>.dkr.ecr.<region>.amazonaws.com followed by /<repositoryName>, and it is a host that actually serves the OCI registry endpoints the client then pushes to and pulls from. The requirement is therefore structural: the authority published must be one a client of this endpoint can reach for push/pull; the account id, region, repository name and port are values taken from the request and from the emulator's own listener, not literals.

Emulator: CreateRepository answers repositoryUri with the authority <registryId>.dkr.ecr.<region>.localhost:<port> (the replay shows `000000000000.dkr.ecr.us-west-2.localhost:41207/sim2real-xsvc-ecr-7403b9def222` and `000000000000.dkr.ecr.us-west-2.localhost:46273/sim2real-xsvc-ecr-c02f7286c0fd`). That name is not one of the emulator's own hosts and is not served: the harness' own published-URL check reports "its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". Both checks abort on the very first assertion, before any CodeBuild build, ECR push, ECS deployment or ALB request is attempted.

Why: a client that does what the member's documentation says — take repositoryUri and push/pull a container image at it — cannot resolve or connect to that authority at all. Every downstream step of a container CI/CD chain (CodeBuild building and pushing to the repository, a task definition pinning <repositoryUri>@<digest>, ECS pulling the image, the ALB serving the built body) is unreachable, so none of that behaviour can be exercised against the emulator.

Why this is net-new rather than covered: the report marks neither check ALREADY FILED nor OWNED by an open issue. The closest items are RESOLVED, not open, and a resolved issue does not cover a live failure: 20261212T192345Z-codebuild-ecr-ecs-elbv2-logs-createrepository-publishes-repositoryuri--r3.md, 20261209T061539Z-codebuild-ecr-ecs-elbv2-logs-createrepository-publishes-repositoryuri--r2.md and 20261206T014832Z-codebuild-ecr-ecs-elbv2-logs-createrepository-publishes-repositoryuri-on-an-unserved-registryid-dkr.md all claimed this exact authority fixed; the emulator publishes it again, so their fix did not hold for this path. Open ECR items such as 20261211T124426Z-ecr-describerepositories-serves-repository-repositoryuri-as-the-emulator.md and 20261211T001422Z-ec2-ecr-ecs-repositoryuri-carries-an-extra-registryid.md describe the opposite shape (bare host:port / registry labels demoted to a path segment) and carry neither of these replay keys.

Fix: the CreateRepository handler's repositoryUri construction in the ECR service (and whatever shared registry-authority helper it and DescribeRepositories use) — it must publish an authority the emulator actually listens on, with the registry labels carried in a way the emulator serves, rather than synthesising a .localhost name with no listener behind it.

Traces: the two failing check ids above; both die on `assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}"))` immediately after _create_ecr_repo().

## Evidence
Suite report (behavioral replay, 600/676 passed), section `### codebuild__ecr__ecs__elbv2__logs`:

#### [mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image
Error: ... check_codebuild__ecr__ecs__elbv2__logs_cicdchain_alb_body_tracks_the_latest_codebuild_image.py, line 44, in run
  assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
AssertionError: the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:41207/sim2real-xsvc-ecr-7403b9def222: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:38205/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

#### [mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Error: ... line 46, in run
  assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
AssertionError: the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:46273/sim2real-xsvc-ecr-c02f7286c0fd: its host is not one of the emulator's own hosts; ...

Expected (real AWS): CreateRepository.repository.repositoryUri is the repository's registry authority plus /<repositoryName>, and that authority serves the registry push/pull endpoints the client subsequently uses. In the emulator the equivalent requirement is an authority the emulator answers on (its own host/port, or a per-resource listener it serves).
Actual (emulator): the authority <registryId>.dkr.ecr.<region>.localhost:<port> — a name no listener of the emulator answers on. The port in the URI (41207 / 46273) is also not the emulator's serving port (38205 / 37821) reported by the harness.

Neither check is marked ALREADY FILED or OWNED by an open issue in the report. Host names, ports, account ids and generated repository names above are per-run values; the divergence is the published authority's form and its unreachability.

## Steps to Reproduce
1. Boot the emulator and create an ECR repository: `ecr.create_repository(repositoryName="sim2real-xsvc-ecr-<suffix>", ...)`.
2. Read `repository.repositoryUri` from the response. Expected: an authority the emulator serves (its own host:port, or a per-resource listener host it answers on) followed by /<repositoryName>, usable for container image push and pull. Actual: `<registryId>.dkr.ecr.<region>.localhost:<port>/<repositoryName>`, whose host is not one of the emulator's own hosts and whose port is not the emulator's serving port.
3. Attempt to connect to `https://<repositoryUri>` (what both checks assert via ctx.published_url_mismatch, and what CodeBuild/ECS would do next): the name does not resolve to anything the emulator serves, so the chain stops here.
4. Replay codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image and codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served — both abort at the first assertion after repository creation.
