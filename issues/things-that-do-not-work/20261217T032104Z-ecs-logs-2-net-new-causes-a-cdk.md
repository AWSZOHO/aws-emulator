Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs.deploy-ecs-3-cdk-fargate-service-l2-defaults-reach-the-api-and-the-task-serves ecs__logs.ecs-runtime-platform-arm64-task-reports-aarch64-to-its-own-process ecs__logs.log-workload-producers-awslogs-long-line-split-at-event-size-limit
Issue-Key: ecs__logs.deploy-ecs-3-cdk-fargate-service-l2-defaults-reach-the-api-and-the-task-serves|run#68|PublishedUrlRejected|status_code, served = _http_until(ctx.endpoint_url(public_ip, scheme="http") + "/",
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# ecs__logs: 2 net-new causes — a CDK Fargate service publishes an endpoint host (3.0.0.2) the emulator does not serve, and an arm64 runtimePlatform task never reports its architecture

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService / RunTask (service endpoint publication; runtimePlatform ARM64)

## Description
Two independent defects in the ECS emulator's task/service surface.

Cause 1 of 2: the service's endpoint is published on an address the emulator is not reachable at.
AWS: recorded behavior only — the address a client is handed for a deployed service (here the load-balanced CDK Fargate service's endpoint) must be an address that same client can reach; AWS publishes a resolvable DNS name for the balancer.
Emulator: it publishes `http://3.0.0.2` as the endpoint_url. That host is not one of the emulator's own hosts, so the harness refuses the egress (`PublishedUrlRejected: endpoint_url was given http://3.0.0.2 (published by the emulator or built by the check): its host is not one of the emulator's own hosts`). A customer of the emulator needs `http(s)://<own host>:<port>/<resource path>` or a per-resource listener host.
Why: a client that takes the published endpoint and calls it reaches a foreign address instead of the service — the deployment appears to succeed while every request to the advertised endpoint goes nowhere.
Fix: the ECS/ELBv2 endpoint publication in the service's response construction — announce an address on one of the emulator's own hosts/listeners.
Traces: ecs__logs.deploy-ecs-3-cdk-fargate-service-l2-defaults-reach-the-api-and-the-task-serves

Cause 2 of 2: a task declared with runtimePlatform cpuArchitecture ARM64 never reports its architecture to its own process.
AWS: recorded behavior only — a Fargate task registered with runtimePlatform.cpuArchitecture = ARM64 runs on arm64, so the container's own process reads `aarch64` from the machine architecture; the check runs the task and reads what the program reports.
Emulator: the scenario reaches no verdict — the check's process outlived its 60s budget and was killed, so the task never ran its declared program to the point of reporting an architecture.
Why: a client that selects an architecture per task (multi-arch images, arch-conditional entrypoints) cannot observe which architecture it got, and the task never completes, so an arch-dependent workload hangs rather than failing.
Fix: the ECS task runner's runtimePlatform handling (and the task-settlement path that must drive the declared program to completion).
Traces: ecs__logs.ecs-runtime-platform-arm64-task-reports-aarch64-to-its-own-process

## Evidence
Cause 1 — ecs__logs.deploy-ecs-3-cdk-fargate-service-l2-defaults-reach-the-api-and-the-task-serves:
  simparity.published.PublishedUrlRejected: endpoint_url was given http://3.0.0.2 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

Cause 2 — ecs__logs.ecs-runtime-platform-arm64-task-reports-aarch64-to-its-own-process:
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected: the ARM64 task's own process reports 'aarch64'.
  Actual: the task never produces that output inside the budget.

## Steps to Reproduce
1. Deploy the CDK L2 Fargate service scenario and read the service endpoint the emulator publishes — it is http://3.0.0.2, a host the emulator does not serve, so any call to it is unreachable.
2. Register a task definition with runtimePlatform={'cpuArchitecture':'ARM64','operatingSystemFamily':'LINUX'} whose command prints the machine architecture, RunTask it and read the output — the task never reports 'aarch64' before the budget expires.
