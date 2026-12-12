Issue-Source: trace-sweep-divergence
Issue-Trace: deadline-session-action-assigned-and-reported
Issue-Step: task#30
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: deadline-session-action-assigned-and-reported
Issue-Shape-Id: com.amazonaws.deadline#Deadline
Issue-Key: deadline|GetJob|2xx->2xx|$
Issue-Related: 20261211T143827Z-deadline-getjob-replies-omit-modeled-members-and-never.md
Issue-Finder-Service: com.amazonaws.deadline#Deadline
Issue-Trace-Services: com.amazonaws.deadline#Deadline
Issue-Commit: 0d4d4da514457456d9a55e4a0b9dfb8b26bf5114

# deadline job state never settles after a reported session action completes

> _Note: this issue was identified against the code base at commit `0d4d4da514457456d9a55e4a0b9dfb8b26bf5114`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetJob

## Description
One failing cluster, on the deadline worker/session-action completion path: after a worker picks up its assigned session action and reports it complete, the job it belongs to never leaves the running state, so a client polling GetJob for a terminal status polls forever. The recorded replay gave up with the poll capped at 60s.

Cause 1 of 1: a job whose only task's session action was reported SUCCEEDED stays at taskRunStatus RUNNING with the task still counted ASSIGNED, and never gets endedAt.
AWS: Smithy com.amazonaws.deadline#GetJob (GET /2023-10-12/farms/{farmId}/queues/{queueId}/jobs/{jobId}, modeled success 200) models taskRunStatus (TaskRunStatus enum), taskRunStatusCounts (TaskRunStatusCounts map keyed by the TaskRunStatus names), startedAt and endedAt (timestamps, @timestampFormat date-time) and the required lifecycleStatus / lifecycleStatusMessage. Recorded behavior: once a worker reports its assigned session action complete with a successful status, the service reconciles the owning task and job - GetJob then reports taskRunStatus SUCCEEDED, taskRunStatusCounts with the task moved out of ASSIGNED (ASSIGNED 0) into SUCCEEDED (SUCCEEDED 1) and every other counter 0, and both startedAt and endedAt set. The recorded lifecycleStatusMessage for the preceding UpdateJob that released the task is 'Tasks updated to <TARGET_STATUS>: <n>. Tasks failed to update: <n>. Tasks skipped: <n>.' - fixed text 'Tasks updated to ', ': ', '. Tasks failed to update: ', '. Tasks skipped: ', '.'; the status name and the three counts come from that update and the job's own task tally - and for this job it reports the single task as updated (READY: 1) and none skipped. (`arn` on this reply is recorded behavior only: the model does not declare it, and it is absent here too.)
Emulator: GetJob keeps reporting taskRunStatus RUNNING with taskRunStatusCounts.ASSIGNED 1 and taskRunStatusCounts.SUCCEEDED 0, never sets endedAt, and reports lifecycleStatusMessage 'Tasks updated to READY: 0. Tasks failed to update: 0. Tasks skipped: 1.' - i.e. the task was skipped rather than released, so the reported completion is never applied to the task or propagated to the job. The replay re-read the job until the poll was capped at 60s and the status never changed. HTTP status matched (200) throughout; the divergence is in the body and in the state machine behind it.
Why: the documented way to wait for a Deadline Cloud job is to poll GetJob until taskRunStatus is terminal. Against this emulator that loop never terminates: any client, SDK waiter, CI job-submission script or orchestration step that submits a job, lets a worker run it, and waits for completion hangs until its own timeout, and the task-count view a UI renders stays permanently at 'one task assigned'.
Fix: the deadline task/session-action state transition in the service's state - the UpdateWorkerSchedule completion report must be applied to the owning task (ASSIGNED -> SUCCEEDED) and reconciled up to the job (taskRunStatusCounts recomputed, taskRunStatus settled, endedAt stamped) - together with the UpdateJob targetTaskRunStatus application that is counting this task as 'skipped' instead of updating it to READY, which is what leaves it assigned and unreconcilable.
Traces: deadline-session-action-assigned-and-reported#task#30.

Related open issue that does NOT cover this cluster (the replay reports it unowned, so it is filed here): '20261211T143827Z-deadline-getjob-replies-omit-modeled-members-and-never.md' describes the same settle fault among its causes but carries only per-member GetJob replay keys and no key for this polled whole-body cluster; '20261209T111752Z-deadline-getsession-never-reports-workerlog-a-job-on.md' covers session reads and the fleet-less hold, not this completion reconciliation. Re-replay deadline-session-action-assigned-and-reported#task#30 to confirm a fix.

## Evidence
deadline-session-action-assigned-and-reported#task#30 (GetJob, expected 200, got 200) - the step is a poll and the replay records '$: poll capped at 60s':
$.taskRunStatus: expected 'SUCCEEDED', got 'RUNNING'.
$.taskRunStatusCounts.ASSIGNED: expected 0, got 1.
$.taskRunStatusCounts.SUCCEEDED: expected 1, got 0.
$.endedAt: expected a date-time timestamp, absent in the emulator reply.
$.lifecycleStatusMessage: expected 'Tasks updated to READY: 1. Tasks failed to update: 0. Tasks skipped: 0.', got 'Tasks updated to READY: 0. Tasks failed to update: 0. Tasks skipped: 1.' (fixed text is 'Tasks updated to ', ': ', '. Tasks failed to update: ', '. Tasks skipped: ', '.'; the status name and the three counts come from the update and the job's task tally - the counts shown are this job's single task).
$.arn: expected the job ARN 'arn:<partition>:deadline:<region>:<account>:farm/<farmId>/queue/<queueId>/job/<jobId>', got None.
Full expected body also carried lifecycleStatus UPDATE_SUCCEEDED, priority 50, maxRetriesPerTask 5, maxFailedTasksCount 20, taskFailureRetryCount 0 and name 'single-frame', all of which the emulator matched - the only moving parts are the task/job run state and the timestamps that depend on it.

## Steps to Reproduce
Boot the emulator and replay deadline-session-action-assigned-and-reported.
Minimal path: CreateFarm -> CreateQueue -> CreateFleet (compatible with the queue) -> associate the queue and fleet -> CreateWorker on that fleet -> CreateJob with a one-step/one-task template -> UpdateJob to release the task to READY (note the reply/`lifecycleStatusMessage`: the emulator reports the task as skipped, not updated) -> UpdateWorkerSchedule to pick up the assigned session action -> UpdateWorkerSchedule again reporting that session action complete with a successful status -> poll GetJob. taskRunStatus stays 'RUNNING' with taskRunStatusCounts.ASSIGNED 1 / SUCCEEDED 0 and no endedAt for as long as the client is willing to poll (the recorded replay capped at 60s).
