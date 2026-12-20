Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: c27e1fbf71f3bbb06e6b6460eeaf625bf5d2d6a6

# ecs__logs__secretsmanager: ECS tasks with a Secrets Manager json-key valueFrom never settle, so the json-key injection differential reaches no verdict and the check is killed at its 60s budget

> _Note: this issue was identified against the code base at commit `c27e1fbf71f3bbb06e6b6460eeaf625bf5d2d6a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
ONE root cause.

Cause 1 of 1: a Fargate task whose container definition carries `secrets` entries pointing at Secrets Manager never settles into a STOPPED state with an exit code, so neither the json-key selector arm nor its negative control can be observed and the scenario is killed before any assertion runs.
AWS: recorded behavior only for the settlement itself; the injection rule is documented (https://docs.aws.amazon.com/AmazonECS/latest/developerguide/secrets-envvar-secrets-manager.html): a `secrets` valueFrom of the form <secret-arn>:<json-key>:<version-stage>:<version-id> injects ONLY that json key's value, while the bare <secret-arn> injects the whole JSON document, and a json-key the secret does not contain stops the task at start-up. The recording shows both references round-tripping byte-for-byte through DescribeTaskDefinition ({"WHOLE": <arn>, "JUST_KEY": "<arn>:PASSWORD::"}), the positive task reaching STOPPED with container exitCode 0, the negative task failing to start, and the container's marker line reaching CloudWatch Logs with just_key_len equal to the PASSWORD value's length and whole_len strictly greater.
Emulator: the check's process outlives its 60 s budget and is killed — "the check timed out: its process outlived its 60s budget and was killed". The tasks never reach a terminal state inside the budget, so neither exitCode nor the awslogs marker line is ever available and the selector-vs-whole-document differential produces no verdict at all.
Why: injecting a single key out of a JSON secret is the normal way ECS workloads take credentials. A caller gets a task that never settles, so it can neither confirm the selector was honoured nor see the documented start-up failure for a json-key the secret lacks; a deployment that waits on the task's exit code hangs, and a container silently receiving the whole document instead of one key would never be detected.
Fix: the ECS task lifecycle for Fargate tasks carrying `secrets` (the task must reach STOPPED with a container exitCode and stoppedReason), including the Secrets Manager valueFrom resolution that applies the json-key selector and the start-up failure for an absent key, and the awslogs delivery of the container's output.
Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

The suite did not mark this check as owned by any open issue, so it is filed here. Open issues describing a similar symptom for this check's family, named for context and not as coverage: 20261216T161935Z-ecs-logs-secretsmanager-a-secrets-valuefrom-json-key.md, 20261217T032104Z-ecs-logs-secretsmanager-an-ecs-secret-with-a.md, 20261217T155151Z-ecs-logs-secretsmanager-the-ecs-secrets-valuefrom-json-205063.md and 20261218T040451Z-ecs-logs-secretsmanager-tasks-with-a-secrets-manager.md.

## Evidence
Replayed against the emulator (suite simparity-behavioral-aws-v1).

ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key [mismatch]:
  Error: the check timed out: its process outlived its 60s budget and was killed

No assertion message was produced. The check (SERVICES = ["ecs", "logs", "secretsmanager"], GROUP container-secret-injection, tags axis:happy-path, concern:e2e, concern:representation) creates a JSON secret with keys PASSWORD/USERNAME, a log group, an execution role granting that secret and group, a cluster and a public awsvpc network; registers two task definitions, one whose container `secrets` are {"WHOLE": <arn>, "JUST_KEY": "<arn>:PASSWORD::"} and one using an absent json key; runs both; and then waits in `_await_stopped` (per-task budget _TASK_TIMEOUT_S = 600.0, log wait _LOG_TIMEOUT_S = 300.0) for each task to reach STOPPED. The process is killed inside that wait, so the discriminating assertions — `assert code == _OK` (with exit codes 3 "selector ignored", 4 "JUST_KEY empty", 5 "WHOLE not the whole document", 8 "wrong key selected"), `assert just_len == len(password)` and `assert whole_len > just_len` from the CloudWatch Logs marker line — are never reached.

## Steps to Reproduce
Boot the emulator. Clients: ecs, logs, secretsmanager, iam, ec2 against <emulator>.

1. secretsmanager.create_secret with a SecretString JSON document containing PASSWORD and USERNAME; create a log group; create a task execution role allowing secretsmanager:GetSecretValue on that secret and logs writes on that group.
2. Create an ECS cluster and a public subnet + security group.
3. ecs.register_task_definition (FARGATE/awsvpc) with one container "app" whose `secrets` are [{"name":"WHOLE","valueFrom":"<secret-arn>"},{"name":"JUST_KEY","valueFrom":"<secret-arn>:PASSWORD::"}] and awslogs logging into the group; register a second definition identical but with the json key replaced by one the secret does not contain.
4. ecs.describe_task_definition on the first: the two valueFrom values must round-trip byte-for-byte and stay distinct. (This part is reachable today.)
5. ecs.run_task for both definitions, then poll ecs.describe_tasks until each task reaches lastStatus STOPPED.

Expected: the positive task stops with container exitCode 0, the negative task fails to start, and the container's marker line in CloudWatch Logs reports just_key_len equal to the PASSWORD value's length with whole_len strictly greater.
Observed: neither task settles; the check process is killed at its 60 s budget with no assertion on the injection reached.
