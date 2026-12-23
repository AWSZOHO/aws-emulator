Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__stepfunctions.submit-job-sync-failed-job-fails-execution-with-task-failed-and-job-record
Issue-Key: batch__stepfunctions.submit-job-sync-failed-job-fails-execution-with-task-failed-and-job-record|run#48|AssertionError|assert ok["execution"]["status"] == "SUCCEEDED", (
Issue-Finder-Service: com.amazonaws.sfn#AWSStepFunctions
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: a8a3f3ef427dd30cae53c7f2885cd32fae0d4e44

# batch__stepfunctions: a batch:submitJob.sync Task fails the execution with States.TaskFailed even when the job's container exits 0

> _Note: this issue was identified against the code base at commit `a8a3f3ef427dd30cae53c7f2885cd32fae0d4e44`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: the `arn:aws:states:::batch:submitJob.sync` Task reports failure for a Batch job whose container exits 0.

AWS: a Task state whose Resource is `arn:aws:states:::batch:submitJob.sync` submits the job, waits for it to reach a terminal Batch status, and then classifies the Task by that status. Smithy (com.amazonaws.batch): `JobStatus` is the enum SUBMITTED|PENDING|RUNNABLE|STARTING|RUNNING|SUCCEEDED|FAILED, and `JobDetail.container` is a `ContainerDetail` whose `exitCode` is the container's process exit status; `JobDetail.stoppedAt` is documented as the moment the job "transitioned from the RUNNING state to a terminal state, such as SUCCEEDED or FAILED". Recorded behavior: a container that exits 0 is read by DescribeJobs as `status: SUCCEEDED` with `container.exitCode: 0`, and the sync Task therefore emits TaskSucceeded and ends the execution SUCCEEDED, with the DescribeJobs job record (member names PascalCased) as both the TaskSucceeded output and the execution output. The history of such a run is exactly ExecutionStarted, TaskStateEntered, TaskScheduled, TaskStarted, TaskSubmitted, TaskSucceeded, TaskStateExited, ExecutionSucceeded. Only a job that ends FAILED produces TaskFailed / ExecutionFailed with error `States.TaskFailed` and the FAILED job record as the cause.

Emulator: for the control job in the same check — the identical image and job definition whose command is the `/ok` executable that exits 0 — the execution ends `FAILED` with error `States.TaskFailed`. The failing assertion is reached before the exit-0 job record is graded, so the replay shows only that the exit-0 run was classified as a failure; the paired non-zero-exit run in the same check is never graded either. Note that the earlier part of the same check passes: the Task is scheduled with resourceType `batch` / resource `submitJob.sync`, the forwarded JobName/JobQueue/JobDefinition parameters are correct, TaskSubmitted carries a UUID JobId and the matching JobArn, and DescribeJobs returns exactly one job for that id — so submission and the wait work, and only the terminal classification (or the terminal status the emulator stores for a zero-exit container) diverges. Hypothesis: the emulator records every ended container job as FAILED, or does not read `container.exitCode == 0` as success, so the sync Task always takes the failure branch.

Why: a client cannot use `batch:submitJob.sync` at all. Every workflow that submits a Batch job and continues on success stops on its first job: the Next state is never entered, the FAILED/SUCCEEDED distinction a Catch or Choice is written against is gone, and the SUCCEEDED job record a downstream state reads as its input (ExitCode, Attempts, Container.TaskArn) is never produced. Worse, success and failure are indistinguishable, so a pipeline silently reports every successful job as failed.

Fix: the Step Functions service-integration handler for the `batch:submitJob.sync` Task — the terminal-status classification that decides TaskSucceeded vs TaskFailed — together with the Batch job-state machine that sets `JobDetail.status` and `container.exitCode` when a container ends, so that an exit-0 container settles the job SUCCEEDED and the sync Task emits TaskSucceeded with the PascalCased DescribeJobs record as output.

Traces: batch__stepfunctions.submit-job-sync-failed-job-fails-execution-with-task-failed-and-job-record.

## Evidence
Check batch__stepfunctions.submit-job-sync-failed-job-fails-execution-with-task-failed-and-job-record, assertion in run():

  assert ok["execution"]["status"] == "SUCCEEDED"
  AssertionError: the execution whose job exits 0 ended 'FAILED', error 'States.TaskFailed'

Expected (AWS): DescribeExecution status SUCCEEDED, no `error`, history [ExecutionStarted, TaskStateEntered, TaskScheduled, TaskStarted, TaskSubmitted, TaskSucceeded, TaskStateExited, ExecutionSucceeded], and an execution output equal to the TaskSucceeded output, both being the DescribeJobs job record with Status 'SUCCEEDED', Container.ExitCode 0 and one Attempt whose Container.ExitCode is 0.
Actual (emulator): status FAILED, error 'States.TaskFailed'.

The state machine under test is a single Task:
  {"Type": "Task", "Resource": "arn:aws:states:::batch:submitJob.sync",
   "Parameters": {"JobName.$": "$.name", "JobQueue": "<job queue arn>", "JobDefinition.$": "$.definition"}, "End": true}
and the job definition's container command is a static executable whose only act is exit(0). (The job queue ARN, job ids and names above are per-run values, not part of the requirement.)

## Steps to Reproduce
1. Create a Fargate MANAGED compute environment and an ENABLED job queue on it, and register a `container` job definition with platformCapabilities [FARGATE] whose image command exits 0.
2. CreateStateMachine with one Task: Resource `arn:aws:states:::batch:submitJob.sync`, Parameters {JobName, JobQueue, JobDefinition} naming that queue and definition.
3. StartExecution and poll DescribeExecution until it leaves RUNNING.
4. Observe status FAILED with error `States.TaskFailed` instead of SUCCEEDED; GetExecutionHistory ends with TaskFailed/ExecutionFailed instead of TaskSucceeded/TaskStateExited/ExecutionSucceeded, and no execution output carrying the SUCCEEDED job record is produced.
5. Also read DescribeJobs for the JobId in the TaskSubmitted output: the job for the exit-0 container should be SUCCEEDED with container.exitCode 0.
