Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__stepfunctions.submit-job-sync-failed-job-fails-execution-with-task-failed-and-job-record
Issue-Key: batch__stepfunctions.submit-job-sync-failed-job-fails-execution-with-task-failed-and-job-record|_settle#46|KeyError|scheduled = by_type["TaskScheduled"]["taskScheduledEventDetails"]
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.sfn#AWSStepFunctions
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# batch__stepfunctions: a batch:submitJob.sync task's execution history carries no TaskScheduled event

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetExecutionHistory

## Description
Cause 1 of 1: the execution history of an optimized batch:submitJob.sync Task omits TaskScheduled.
AWS: an execution whose state is a `arn:aws:states:::batch:submitJob.sync` Task produces the history `ExecutionStarted, TaskStateEntered, TaskScheduled, TaskStarted, TaskSubmitted, TaskSucceeded, TaskStateExited, ExecutionSucceeded` for a job exiting 0, and `ExecutionStarted, TaskStateEntered, TaskScheduled, TaskStarted, TaskSubmitted, TaskFailed, ExecutionFailed` for a job exiting non-zero. The TaskScheduled event carries taskScheduledEventDetails with resourceType `batch`, resource `submitJob.sync` and `parameters` holding the JobName, JobQueue and JobDefinition the state sent.
Emulator: GetExecutionHistory returns a history with no event of type `TaskScheduled` at all — indexing the history by event type and reading `TaskScheduled` raises KeyError, so the request Step Functions sent to Batch (resourceType, resource and parameters) is never reported.
Why: a client that reads the history to learn what its Task submitted — the standard way to debug a .sync integration, and what the console renders — finds the scheduling event missing, and anything asserting the documented event sequence fails.
Fix: the Step Functions execution-history state/serializer for optimized service-integration tasks — emit TaskScheduled (with taskScheduledEventDetails) before TaskStarted/TaskSubmitted.
Traces: the check below, which fails before it can even compare the failed execution's States.TaskFailed error and job-record cause.

## Evidence
batch__stepfunctions.submit-job-sync-failed-job-fails-execution-with-task-failed-and-job-record errors with: KeyError: 'TaskScheduled' at `scheduled = by_type["TaskScheduled"]["taskScheduledEventDetails"]`, where by_type is {event['type']: event for event in GetExecutionHistory(...)}. The recorded run's history contains TaskScheduled with resourceType 'batch', resource 'submitJob.sync' and parameters naming JobName/JobQueue/JobDefinition.

## Steps to Reproduce
Replay batch__stepfunctions.submit-job-sync-failed-job-fails-execution-with-task-failed-and-job-record: create a state machine whose single Task is arn:aws:states:::batch:submitJob.sync over a Fargate Batch queue, start an execution, wait for it to leave RUNNING, then call GetExecutionHistory and look for the TaskScheduled event.
