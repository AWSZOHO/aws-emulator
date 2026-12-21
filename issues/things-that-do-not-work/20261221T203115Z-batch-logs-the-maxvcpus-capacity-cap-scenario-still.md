Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 854e795800d59204974f83fe0339ca1339833c9d

# batch__logs: the maxvCpus capacity cap scenario still reaches no verdict — a submitted job's RUNNING window, the held job's RUNNABLE wait and its release never become observable

> _Note: this issue was identified against the code base at commit `854e795800d59204974f83fe0339ca1339833c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1 — a FARGATE compute environment capped at computeResources.maxvCpus=1 with two 1-vCPU jobs produces no observable capacity-serialisation timeline at all; the check is killed with no verdict.
The open issue 20261203T014434Z-batch-logs-the-maxvcpus-capacity-cap-scenario-reaches.md describes this same scenario and carries this check id, but the replay does not mark this failure as OWNED by it (its recorded replay key is a different one, _poll_until#6|Timeout, whereas this run is killed outright), so the current behavior is recorded here; a fixer should close both together. The open issue 20261107T153156Z-batch-logs-a-placed-batch-job-ends-failed.md documents the underlying placement defect (a placed job ends FAILED with an emulator-authored no-container-runtime reason and never reaches RUNNING) and also lists this check id.
AWS: Smithy com.amazonaws.batch#SubmitJob answers 200 with jobId/jobArn; JobStatus walks SUBMITTED -> PENDING -> RUNNABLE -> STARTING -> RUNNING -> SUCCEEDED. A compute environment's vCPU ceiling serialises placement: with maxvCpus=1 and a 1-vCPU job definition, the second submitted job is held in RUNNABLE — never STARTING/RUNNING, never FAILED — for as long as the first container holds the only vCPU, and ListJobs(jobQueue=<queue>, jobStatus="RUNNABLE") includes its jobId. The first job stays RUNNING for as long as its container process runs (command `sh -c 'echo BEGIN=$MARKER; sleep $HOLD; echo DONE=$MARKER'`, HOLD bound per job through containerOverrides.environment), then reaches SUCCEEDED with container.exitCode 0 and an awslogs stream named from the job definition's awslogs-stream-prefix ('batch/...'). Only then is the held job placed, runs to SUCCEEDED and writes its OWN stream holding exactly BEGIN=SECOND and DONE=SECOND, whose first event timestamp cannot predate the first container's DONE=FIRST. Recorded behavior only for absolute timings — the requirement is the state sequence and the ordering, not any number of seconds.
Emulator: the scenario never advances to any of those states. The replay reports only that the check outlived its budget and was killed, with no status timeline, no RUNNABLE listing and no awslogs stream readable for either job.
Why: a client that sizes a compute environment by maxvCpus and relies on Batch to queue the overflow gets no queueing behavior it can observe: nothing confirms that an unplaceable job waits in RUNNABLE instead of failing, that ListJobs(jobStatus=RUNNABLE) reports the backlog a scheduler or dashboard reads, that the held job is later placed without being re-submitted, or that the two containers were never co-resident.
Fix: the job placement/lifecycle state machine in the batch crate behind SubmitJob — debit the compute environment's vCPU budget on placement, hold unplaceable jobs in RUNNABLE, drive a placed attempt's RUNNING->terminal transition from the container actually finishing, credit the vCPUs back so the held job is placed, and create/deliver each attempt's awslogs stream — and it must advance promptly enough for those states to be read.
Traces: batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) against this checkout, service heading `batch__logs` (6/10 passed).

batch__logs.batch-maxvcpus-cap-holds-second-job-runnable-then-runs-it [mismatch]:
Error: the check timed out: its process outlived its 60s budget and was killed.
No status timeline, no ListJobs(jobStatus=RUNNABLE) membership and no log stream for either job could be read. (The budget figure is the runner's, not a requirement; what is filed is that the scenario never advances to its observable states.)
Expected (AWS): job A (MARKER=FIRST) reaches RUNNING and stays RUNNING for its container's duration; job B (MARKER=SECOND) is seen only in SUBMITTED/PENDING/RUNNABLE while A runs and its jobId is in ListJobs(jobQueue, jobStatus='RUNNABLE'); A then SUCCEEDED with container.exitCode 0 and a 'batch/...' stream holding DONE=FIRST; B is then placed, SUCCEEDED, with its own distinct stream holding exactly ['BEGIN=SECOND','DONE=SECOND'] and BEGIN=SECOND no earlier than A's DONE=FIRST.

## Steps to Reproduce
1. Boot the emulator from this checkout. CreateLogGroup; create an ecs-tasks execution role allowing the ECR pull and logs:CreateLogStream/PutLogEvents.
2. CreateComputeEnvironment MANAGED/FARGATE with computeResources.maxvCpus=1; wait for VALID. CreateJobQueue over it; wait for VALID.
3. RegisterJobDefinition: command ["sh","-c","echo BEGIN=$MARKER; sleep $HOLD; echo DONE=$MARKER"], vcpu "1", memory "2048", awslogs logConfiguration naming the group with an awslogs-stream-prefix.
4. SubmitJob #1 (MARKER=FIRST, HOLD=150) and poll DescribeJobs for RUNNING; then SubmitJob #2 (MARKER=SECOND, HOLD=1) and poll both jobs plus ListJobs(jobQueue, jobStatus='RUNNABLE').
5. Observe: the sequence never reaches those states — no RUNNING window, no RUNNABLE hold, no release, no awslogs streams.
6. Re-replay the check id in trace_ids.
