Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: f13c9ffd9ac688682750734e00fb598299bd77e1

# ecs__logs__secretsmanager: a secrets valueFrom json-key selector is never applied to a running container, so the injection differential reaches no verdict

> _Note: this issue was identified against the code base at commit `f13c9ffd9ac688682750734e00fb598299bd77e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1 — the json-key secret-injection differential never reaches an observable: the two tasks (one whose `secrets` valueFrom carries a json-key suffix the secret has, one whose json-key the secret lacks) never settle into a terminal state with the exit codes and the awslogs marker that encode which value was injected, and the check is killed at its budget with no assertion result. Failing check: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

AWS: Smithy (services/service-com-amazonaws-ecs-amazonec2containerservicev20141113) Container$exitCode and Container$reason; AWS documents the suffix form <arn>:<json-key>:<version-stage>:<version-id> at https://docs.aws.amazon.com/AmazonECS/latest/developerguide/secrets-envvar-secrets-manager.html. On AWS the recording completes: the suffixed reference injects ONLY that key's value while the bare ARN injects the whole JSON document (the container's own self-check exits 0 and its marker line reports the two differing lengths), and a json-key the secret does not contain stops the task at start-up with a container reason naming the failed secret retrieval rather than running with an empty value.

Emulator: DescribeTaskDefinition does round-trip both references byte-for-byte (secret_arn and "<secret_arn>:PASSWORD::"), but the check is killed at its 60 s harness budget before the RunTask legs settle — neither the positive task's exitCode 0 nor the negative task's start-up failure, nor the CloudWatch Logs marker line, is ever observed. No operation is refused: the reference is stored and never acted on.

Why: the json-key selector is how a client injects one field of a structured secret; silently injecting the whole document, nothing, or the wrong key is a credential-correctness bug the client cannot detect here. The negative leg matters just as much: on AWS a missing json-key fails the task at start, whereas an unenforced selector lets it start with a wrong or empty credential.

Fix: the ECS container start-up path that resolves `secrets` entries (it must parse the <arn>:<json-key>:<stage>:<id> suffix, fetch via Secrets Manager, select exactly that key for the suffixed reference and the whole SecretString for the bare one, and fail the container start when the key is absent) together with the task runtime and the awslogs delivery that make the result observable.

Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

## Evidence
[mismatch] ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Error: the check timed out: its process outlived its 60s budget and was killed

The check creates a JSON secret with PASSWORD/USERNAME keys, registers a good task definition (valueFrom "<arn>" for WHOLE and "<arn>:PASSWORD::" for JUST_KEY) and a bad one (json-key NO_SUCH_KEY_IN_THIS_SECRET), asserts the two references round-trip (this passes), then RunTasks both and awaits them STOPPED (_TASK_TIMEOUT_S = 600). The positive container must exit 0 — exit 3 means the selector was ignored, 4 that nothing was injected, 5 that the suffix was applied to the bare reference too, 8 that the wrong key was selected — and its CloudWatch Logs marker line must report the two value lengths; the negative task must fail at start.

Expected (AWS): the positive container exits 0 with a marker line whose lengths show only PASSWORD was injected for JUST_KEY and the whole document for WHOLE; the negative task does not run.
Actual (emulator): the process is killed at its budget with every post-RunTask assertion unevaluated.

The secret ARN, generated names and the password value in the recording are per-run values, not requirements.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateSecret with a JSON SecretString containing PASSWORD and USERNAME.
3. RegisterTaskDefinition with container `secrets` [{name: WHOLE, valueFrom: "<arn>"}, {name: JUST_KEY, valueFrom: "<arn>:PASSWORD::"}] plus awslogs, and a second definition using a json-key the secret does not contain.
4. RunTask both and poll DescribeTasks until STOPPED.
   -> AWS: the positive container exits 0 (JUST_KEY = only the PASSWORD value, WHOLE = the whole document) and logs a marker reporting the two lengths; the task with the absent json-key fails to start and its container reason names the secret-retrieval failure.
   -> Emulator: neither task settles within the budget and no injected-value evidence is produced.
5. Re-replay ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.
