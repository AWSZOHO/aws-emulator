Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs.update-task-protection-extends-existing-expiration
Issue-Shape-Id: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Key: ecs.update-task-protection-extends-existing-expiration|run#16|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: e6f51d02568624dcaa3b613cc52998bc685f428a

# ecs: the UpdateTaskProtection re-extension lifecycle reaches no verdict — a protected Fargate task's expirationDate is never observed being reset from the second call's wall-clock time

> _Note: this issue was identified against the code base at commit `e6f51d02568624dcaa3b613cc52998bc685f428a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateTaskProtection

## Description
One root cause (Cause 1 of 1), grounded in the single failing check the suite lists under `### ecs` that this run marks neither ALREADY FILED nor OWNED (every other `### ecs` failure is OWNED by an existing issue). No open issue mentions task protection at all (list_existing_issues query 'task-protection' returns nothing), so nothing covers this check.

Cause 1 of 1: re-applying UpdateTaskProtection to an already-protected task is never observed resetting expirationDate from the time of the second call; the replay is killed on its budget with no assertion reached.
AWS: Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) UpdateTaskProtection(cluster required, tasks required, protectionEnabled required, expiresInMinutes) -> protectedTasks/failures, errors AccessDeniedException(403), ClientException(400), ClusterNotFoundException(400), InvalidParameterException(400), ResourceNotFoundException(400), ServerException(500), UnsupportedFeatureException(400); ProtectedTask.expirationDate is documented as "The epoch time when protection for the task will expire". Because the expiration is computed from expiresInMinutes at the moment of the call, a second UpdateTaskProtection with the SAME expiresInMinutes issued later returns an expirationDate moved forward by about the elapsed time between the two calls (not pinned to the first grant or to task creation), it is persisted server-side, and the read-only GetTaskProtection(cluster required, tasks) reports that same date with protectionEnabled true and an empty failures list. Between the two calls, with no intervening write, GetTaskProtection must report a stable, non-drifting expirationDate.
Emulator: the check ends with `Error: Check timed out after 60.0s` — no assertion is reached, so none of protectionEnabled, the stability of expirationDate across the hold, the forward shift on re-invocation, or its persistence through GetTaskProtection is ever observed. Hypothesis: one of the waits ahead of the protection calls never completes (the created Fargate service never reports a RUNNING task to _wait_for_running_tasks) or the GetTaskProtection poll loop never answers, leaving the scenario blocked until its budget is exhausted. The same budget kill is how many other estate scenarios in this run manifest, so the symptom class is emulator-side; a fixer should re-replay this check and read the first assertion it then reaches.
Why: task protection is what a client uses to keep a Fargate task from being terminated by a scale-in or a deployment while it finishes work, and the client refreshes it by re-calling UpdateTaskProtection with the same expiresInMinutes. If the expiration is not reset from the call's own time (or the call never answers), the refresh silently fails to extend the window and the task is reaped mid-work, or the client holds protection it believes expired.
Fix: the ECS UpdateTaskProtection / GetTaskProtection handlers and the task-protection state they write — expirationDate must be recomputed as now + expiresInMinutes on every successful call and persisted so the read-only GetTaskProtection returns the same value — together with the ECS task data-plane leg the check's pre-steps block on (a created service must reach a RUNNING task whose ARN can be protected).
Traces: ecs.update-task-protection-extends-existing-expiration.

## Evidence
Replay of suite simparity-behavioral-aws-v1 against the booted emulator (overall 840/941, 89.3%). Service heading `ecs` 533/548 (97%), 15 failed; 14 of those carry an OWNED marker, this one carries none:

### ecs
#### [mismatch] ecs.update-task-protection-extends-existing-expiration
Error: Check timed out after 60.0s   (no assertion reached)

Expected (AWS): after the service's task is RUNNING, UpdateTaskProtection(cluster, tasks=[taskArn], protectionEnabled=true, expiresInMinutes=10) returns failures == [] and protectedTasks[0].protectionEnabled == true with an expirationDate; while nothing else writes, GetTaskProtection keeps reporting that same expirationDate (no drift); a second identical UpdateTaskProtection issued later returns an expirationDate advanced forward by about the elapsed wall-clock time between the two calls; and a terminal GetTaskProtection reports the second call's expirationDate, proving it was persisted rather than only echoed.

Actual (emulator): the replay is killed on its budget with no verdict — no protectedTasks value, no expirationDate and no failures list is ever asserted on. The 60 s budget, the minted cluster/family names and the concrete timestamps are per-run values and are not requirements; the requirement is that UpdateTaskProtection answers and resets expirationDate from the call's own time, and that GetTaskProtection reflects it.

## Steps to Reproduce
1. Clone the repo and replay the behavioral suite; check ecs.update-task-protection-extends-existing-expiration reproduces it.
2. Create an ECS cluster, register a FARGATE/awsvpc task definition (cpu 256, memory 512, one container running `sleep 3600`), create a service with desiredCount 1 in the shared VPC subnet and default security group, and poll ListTasks/DescribeTasks until one task is RUNNING.
3. Call ecs UpdateTaskProtection(cluster, tasks=[taskArn], protectionEnabled=true, expiresInMinutes=10); record protectedTasks[0].expirationDate and assert failures == [].
4. For ~70 s, poll ecs GetTaskProtection(cluster, tasks=[taskArn]) every 2 s and confirm protectionEnabled stays true and expirationDate does not drift (within a few seconds of the recorded value).
5. Call UpdateTaskProtection again with the same arguments and compare the new expirationDate with the first: it must have advanced forward by approximately the elapsed time between the two calls.
6. Call GetTaskProtection once more and confirm it reports the second call's expirationDate.
7. Observed: the replay reaches none of these assertions and is killed on its budget.
