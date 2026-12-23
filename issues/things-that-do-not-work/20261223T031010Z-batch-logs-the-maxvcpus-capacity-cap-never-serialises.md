Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 08bd3cd7bf18abb4aa3f1ef83202fa0514528300

# batch__logs: the maxvCpus capacity cap never serialises placement — a submitted job never reaches RUNNING, the second job is never held in RUNNABLE, and neither attempt's awslogs stream is ever written

> _Note: this issue was identified against the code base at commit `08bd3cd7bf18abb4aa3f1ef83202fa0514528300`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a MANAGED/FARGATE compute environment capped at computeResources.maxvCpus=1, fed two 1-vCPU jobs from the same job definition, produces none of the observable states the capacity cap is defined by — no RUNNING window for the first job, no RUNNABLE hold for the second, no release, no per-attempt awslogs stream. Failing check id: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it.

Related open issues that do NOT cover this failure (the replay does not mark it OWNED by any of them, so their recorded replay keys differ from this run's): 20261203T014434Z-batch-logs-the-maxvcpus-capacity-cap-scenario-reaches.md and 20261221T203115Z-batch-logs-the-maxvcpus-capacity-cap-scenario-still.md describe this same scenario; 20261107T153156Z-batch-logs-a-placed-batch-job-ends-failed.md documents the underlying placement defect (a placed job ends FAILED with an emulator-authored no-container-runtime reason instead of reaching RUNNING). A fixer should close them together with this one.

AWS: Smithy com.amazonaws.batch#SubmitJob (POST /v1/submitjob, 200) returns jobId/jobName/jobArn; com.amazonaws.batch#JobStatus is the enum SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED, and a job walks that sequence. A compute environment's vCPU ceiling serialises placement: with computeResources.maxvCpus=1 against a 1-vCPU job definition, the second submitted job is held in RUNNABLE — never STARTING, never RUNNING, never FAILED — for as long as the first container holds the only vCPU, and ListJobs (POST /v1/listjobs, jobQueue=<queue>, jobStatus="RUNNABLE") returns that jobId in jobSummaryList. The first job stays RUNNING while its container process runs (command `sh -c 'echo BEGIN=$MARKER; sleep $HOLD; echo DONE=$MARKER'`, HOLD and MARKER bound per job through containerOverrides.environment), then becomes SUCCEEDED with container.exitCode 0 and container.logStreamName named from the job definition's awslogs-stream-prefix ("batch/..."). Only then is the held job placed; it runs to SUCCEEDED in its OWN distinct stream holding exactly the two lines BEGIN=SECOND and DONE=SECOND, and that stream's BEGIN=SECOND event timestamp cannot predate the first container's DONE=FIRST. Recorded behavior only for any absolute timing: the requirement is the state sequence, the ListJobs membership, the stream-per-attempt and the ordering — not a number of seconds. The stream-prefix naming and the vCPU serialisation are not in the Smithy model (recorded behavior only).

Emulator: the scenario never advances to any of those states. The replay produces no status timeline, no ListJobs(jobStatus=RUNNABLE) membership and no readable log stream for either job; the check is killed with no verdict ("the check timed out: its process outlived its 60s budget and was killed"). The budget figure is the runner's and is not itself a requirement — what diverges is that none of the observable states is ever reached, so nothing about placement, holding or release can be read at all.

Why: a client that sizes a compute environment by maxvCpus and relies on Batch to queue the overflow gets no queueing behavior it can observe. Nothing confirms that an unplaceable job waits in RUNNABLE rather than failing, that ListJobs(jobStatus=RUNNABLE) reports the backlog a scheduler or dashboard reads, that the held job is later placed without being cancelled or re-submitted, that each attempt gets its own awslogs stream, or that the two containers were never co-resident on a one-vCPU environment.

Fix: the job placement and lifecycle state machine in the batch crate behind SubmitJob, plus its awslogs delivery path — debit the compute environment's vCPU budget on placement, hold unplaceable jobs in RUNNABLE and surface them through ListJobs, drive the RUNNING→terminal transition from the container actually finishing (setting container.exitCode and container.logStreamName from the definition's awslogs-stream-prefix), credit the vCPUs back so the held job is placed, and create and deliver each attempt's own log stream — and it must advance promptly enough for those states to be observed.

Traces: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against this checkout. Service heading `batch__logs`: 6/10 passed (4 failed); the other three batch__logs failures are marked OWNED by open issues and were skipped.

[mismatch] batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it
Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS): job A (MARKER=FIRST) reaches RUNNING and stays RUNNING for its container's duration; while A runs, job B (MARKER=SECOND) is seen only in SUBMITTED/PENDING/RUNNABLE and at least once in RUNNABLE, and its jobId appears in ListJobs(jobQueue=<queue>, jobStatus='RUNNABLE').jobSummaryList; A then reaches SUCCEEDED with container.exitCode 0 and a 'batch/...' stream containing DONE=FIRST; B is then placed without re-submission, reaches SUCCEEDED, and its own distinct stream holds exactly ['BEGIN=SECOND','DONE=SECOND'] with BEGIN=SECOND timestamped no earlier than A's DONE=FIRST.

Actual (emulator): none of those observations is reachable — no job status timeline, no RUNNABLE listing, no log stream for either job. The scenario produces no verdict at all.

## Steps to Reproduce
1. Boot the emulator from this checkout. CreateLogGroup; create an IAM role trusted by ecs-tasks.amazonaws.com allowing the ECR Public pull actions plus logs:CreateLogStream and logs:PutLogEvents.
2. CreateComputeEnvironment type MANAGED, computeResources.type FARGATE, computeResources.maxvCpus=1 over a VPC with two subnets; poll DescribeComputeEnvironments until VALID. CreateJobQueue over it; poll until VALID.
3. RegisterJobDefinition: containerProperties.command ["sh","-c","echo BEGIN=$MARKER; sleep $HOLD; echo DONE=$MARKER"], resourceRequirements VCPU "1" / MEMORY "2048", executionRoleArn set, logConfiguration awslogs naming the log group with an awslogs-stream-prefix.
4. SubmitJob #1 with containerOverrides.environment MARKER=FIRST, HOLD=150; poll DescribeJobs until status RUNNING.
5. SubmitJob #2 with containerOverrides.environment MARKER=SECOND, HOLD=1; while job #1 is RUNNING, poll DescribeJobs for both jobs and ListJobs(jobQueue=<queue>, jobStatus='RUNNABLE').
6. Observe: job #1 never reaches RUNNING, job #2 is never reported RUNNABLE nor returned by ListJobs, neither job reaches SUCCEEDED, and no awslogs stream is created for either attempt.
7. Re-replay the check id in trace_ids to confirm the fix.
