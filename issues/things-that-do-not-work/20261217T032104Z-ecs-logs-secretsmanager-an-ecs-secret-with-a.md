Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# ecs__logs__secretsmanager: an ECS secret with a JSON key selector never reaches the container, so the selector scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTaskDefinition / RunTask (containerDefinitions[].secrets with a <secret-arn>:<json-key>:: selector)

## Description
Cause 1 of 1: a container secret whose valueFrom names a JSON key of a Secrets Manager secret is never injected (or the task never runs far enough to show it).
AWS: recorded behavior only — `secrets[].valueFrom` of the form `<secret-arn>:<json-key>::` injects ONLY that key's value as the environment variable, not the whole JSON document; the check runs the task and reads what the container saw.
Emulator: the scenario reaches no verdict — the check's process outlived its 60s budget and was killed, so the container never reported the injected value and the 'only that key' guarantee is unobservable.
Why: a client that stores several credentials in one JSON secret and selects one per container cannot tell whether it received the key or the whole document (a leak of the other keys into the environment), and the task never settles, so the workload hangs instead of failing.
Fix: the ECS task runner's secret resolution for containerDefinitions[].secrets (JSON-key selector parsing and injection), plus the task-settlement path that must run the declared program to completion.
Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key

## Evidence
ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key:
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected: the container's environment holds exactly the selected JSON key's value for the secret injected as <secret-arn>:<json-key>::
  Actual: the task never reports the injected value; no verdict inside the budget.

## Steps to Reproduce
1. Create a Secrets Manager secret whose value is a JSON document with several keys.
2. Register a task definition whose container declares secrets=[{name:'X', valueFrom:'<secret-arn>:<one-key>::'}] and whose command echoes X to its log group.
3. RunTask and read the log group — no value is ever reported before the budget expires.
