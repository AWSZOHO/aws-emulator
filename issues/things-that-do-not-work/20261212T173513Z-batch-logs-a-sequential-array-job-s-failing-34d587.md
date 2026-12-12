Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-sequential-array-child-failure-leaves-remaining-children-blocked
Issue-Key: batch__logs.batch-sequential-array-child-failure-leaves-remaining-children-blocked|<lambda>#6|Timeout|_delete_while_in_use(lambda: bat.delete_compute_environment(computeEnvironment=name))
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 64f84bc4ac7fff4fc5cd3c40e964f02ef9757a47

# batch__logs: a SEQUENTIAL array job's failing child is never executed, so its own exit code is never carried back and the blocking of the children after it reaches no verdict (1 cause)

> _Note: this issue was identified against the code base at commit `64f84bc4ac7fff4fc5cd3c40e964f02ef9757a47`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
One net-new root cause, grounded in the single failing behavioral check the suite lists under `### batch__logs` that it marks neither ALREADY FILED nor OWNED. The other three failures under that heading are OWNED by existing issues and are skipped.

Naming the open issues that look similar but were NOT reported in this replay as carrying this check's replay key (so this face is filed here rather than skipped): 20261124T031653Z-batch-logs-in-a-sequential-array-job-no.md and 20261202T015042Z-batch-logs-a-sequential-array-job-s-failing.md both record the negative (failing-child) face of SEQUENTIAL array jobs but neither was reported as owning this check's key in this run; 20261211T102137Z-batch-logs-sequential-array-job-children-are-never.md, 20261207T221315Z-batch-logs-a-sequential-array-job-s-children--r2.md and 20261211T183025Z-batch-logs-a-sequential-array-job-never-expands.md cover only the POSITIVE ordering face (one-at-a-time ascending-index execution of children that all succeed); 20261203T014434Z-batch-logs-the-maxvcpus-capacity-cap-scenario-reaches.md covers the capacity-cap face; 20261107T153156Z-batch-logs-a-placed-batch-job-ends-failed.md covers a placed non-array job ending FAILED. This failure is a never-settling job, not a refusal, so no fixed issue is reopened here.

=== Cause 1 of 1: an array job's children (and the non-array control job on the same definition) are never placed or run, so a failing child's exit code and the blocking of its successors are unobservable ===

AWS: Smithy (com.amazonaws.batch): `SubmitJob.arrayProperties` is `ArrayProperties{size:Integer}` ("The size of the array job"); `SubmitJob.dependsOn` is a list of `JobDependency{jobId:String, type:ArrayJobDependency}` and `ArrayJobDependency` is the enum [N_TO_N, SEQUENTIAL]. A `JobDependency` carrying `type=SEQUENTIAL` and NO `jobId` is the self-referential sequential-array form: the dependency holds between the children of that same submission. `ArrayPropertiesDetail.index` is "The job index within the array that's associated with this job. This parameter is returned for array job children"; `ArrayPropertiesDetail.statusSummary` is "A summary of the number of array job children in each available job status... returned for parent array jobs". `AttemptDetail` records a job attempt (startedAt/stoppedAt/container), and `JobDetail.container.exitCode` reports the container's own exit status. In AWS, for a size-N array job submitted with a self-referential SEQUENTIAL dependency onto a managed Fargate compute environment whose maxVcpus can run every child at once (so capacity is demonstrably not what serialises them): the submission expands into children `<arrayJobId>:0 .. :N-1`; child 0 is placed, runs its container, and when that container exits with a non-zero status the child settles `status=FAILED` with `container.exitCode` equal to that exact status unchanged, and the stdout it produced before exiting is delivered to its own awslogs stream; because the dependency is SEQUENTIAL, the failure of child i stops the array — children i+1..N-1 are never attempted: each settles `FAILED` with an EMPTY `attempts` list, NO log stream reported on `container`, and `container.exitCode` absent (null), and nothing those containers would have printed appears anywhere in the log group; ListJobs/DescribeJobs still enumerate all N children, and the parent settles `FAILED`. A non-array control job submitted from the SAME job definition (no `AWS_BATCH_JOB_ARRAY_INDEX` in its environment) runs to `SUCCEEDED` with `container.exitCode == 0` and delivers its full stdout to its own stream. No HTTP status or error code is at issue — in the recording every API call succeeds (2xx) and the divergence is entirely in the job state the emulator converges to.

Emulator: the scenario never progresses. The replayed check is cut off by the runner cap with `Error: Check timed out after 60.0s`, having observed no array expansion, no placement of the plain control job, no terminal state on any child or on the array parent, and no delivered log events. Consequently not one of the assertions is ever evaluated: the control job's `SUCCEEDED`/exitCode 0, the failing child's `FAILED` with its own non-zero `container.exitCode` carried back unchanged, the never-attempted successors' empty `attempts`/absent stream/absent exitCode, the all-children enumeration, the parent's `FAILED`, or the log group holding exactly the two streams that actually ran. The emulator returns no non-2xx, no error code and no error message — the jobs simply never settle.

Why: a client that submits an array job with a SEQUENTIAL dependency and waits on it — DescribeJobs polling on the parent or on `<arrayJobId>:<i>`, or tailing the children's awslogs streams — waits forever. The parent never goes terminal, so any pipeline stage gated on the array finishing deadlocks. Because `container.exitCode` is never reported, a client cannot distinguish an application failure from an infrastructure one, and because the successors never reach a state at all, the entire point of choosing SEQUENTIAL — that a failure stops the chain and the remaining work is provably not run (no partial side effects, no duplicate work) — cannot be relied on. The same submission on real AWS yields a definite, inspectable failure within minutes.

Fix: the Batch array-job placement and execution path behind SubmitJob — expansion of `arrayProperties.size` into `<arrayJobId>:<i>` children, the self-referential SEQUENTIAL dependency scheduler that must release child i only once child i-1 is terminal and must stop releasing children once one fails, the job runtime that drives a job RUNNABLE -> STARTING -> RUNNING -> FAILED/SUCCEEDED and records `attempts` and `container.exitCode` from the container's own exit status, the awslogs delivery that writes a container's output to its own stream in the configured log group (and writes nothing for a child that was never attempted), and the DescribeJobs/ListJobs state projection of `arrayProperties.index`/`statusSummary`, `attempts` and `container`.

Traces: batch__logs.batch-sequential-array-child-failure-leaves-remaining-children-blocked.

## Evidence
Suite: 286/317 passed (90.2%); 28 mismatched, 3 errored, 0 skipped. Service `batch__logs` 6/10 (60%), 4 failed; three of those are marked OWNED by existing issues, the one below is marked neither ALREADY FILED nor OWNED.

[mismatch] batch__logs.batch-sequential-array-child-failure-leaves-remaining-children-blocked

Expected (AWS), from the check body:
  - a non-array control job on the same job definition, image, role and queue settles `status == "SUCCEEDED"` with `container.exitCode == 0`, reports its own awslogs stream, and that stream holds both of the lines its container printed;
  - the array child `<arrayJobId>:0`, whose container exits with a non-zero status, settles `status == "FAILED"` with `container.exitCode` equal to that exact non-zero status (the check's input is 7; the requirement is that whatever code the container exits with is carried back unchanged, not that it is 7), reports its own log stream, and that stream holds the line the container printed before exiting;
  - every child after the failing one settles `status == "FAILED"` with an EMPTY `attempts` list, NO log stream on `container`, and `container.exitCode` absent (None);
  - ListJobs/DescribeJobs still enumerate all children of the array, and the array parent settles `status == "FAILED"`;
  - the log group holds EXACTLY the two streams belonging to the containers that actually ran (the control job's and the failing child's), and no line that an unattempted child's container or the failing child's post-exit code path would have printed appears anywhere in the group.

Actual (emulator): `Error: Check timed out after 60.0s`. Neither the control job nor the array reaches a terminal JobStatus, no child is enumerated or described, and no log event is delivered to the group, so none of the above is produced. No HTTP status, error code or error message is returned — the jobs never settle.

The 60 s figure is this run's harness budget; the array size (3), the chosen non-zero exit code, the 0.25-vCPU child size and the maxVcpus=4 compute environment are the check's inputs and not part of the requirement. The requirement is that array children and plain jobs are dispatched and executed at all, that a failing child's own exit code is reported unchanged, and that under a SEQUENTIAL dependency the children after a failure are never attempted and produce no attempt, stream or exit code.

## Steps to Reproduce
1. CreateLogGroup for an awslogs destination, and create an IAM Fargate task execution role permitting ecr:* image pull actions plus logs:CreateLogStream and logs:PutLogEvents.
2. CreateComputeEnvironment (MANAGED/FARGATE, computeResources.maxVcpus=4) and poll it to VALID; CreateJobQueue attached to it and poll to VALID/ENABLED. (4 vCPUs against three 0.25-vCPU children means capacity is never the reason anything fails to run.)
3. RegisterJobDefinition (container, resourceRequirements VCPU 0.25 / MEMORY 512) with logConfiguration logDriver=awslogs pointed at that log group and command ["sh","-c","echo BEGIN=$AWS_BATCH_JOB_ARRAY_INDEX; if [ \"$AWS_BATCH_JOB_ARRAY_INDEX\" = \"0\" ]; then exit <N>; fi; echo END=$AWS_BATCH_JOB_ARRAY_INDEX"] for some non-zero <N>.
4. SubmitJob once with no arrayProperties (the control job), and once with arrayProperties={"size":3} and dependsOn=[{"type":"SEQUENTIAL"}] — a dependency with a type and NO jobId, the self-referential sequential-array form.
5. Poll DescribeJobs on the control job id until terminal, then on `<arrayJobId>:0`, `:1`, `:2` and on the array parent id.
6. ListJobs scoped to the array job across every JobStatus; FilterLogEvents/DescribeLogStreams the log group and compare its stream set and its lines.

Observed: nothing goes terminal — neither the control job nor any array child — ListJobs enumerates no children, no log event is ever delivered, and the run is cut off by the harness cap at 60 s. In AWS the control job settles SUCCEEDED with exitCode 0 and both its lines in its own stream; child :0 settles FAILED with container.exitCode == <N> and its pre-exit line in its own stream; children :1 and :2 settle FAILED with no attempt, no stream and no exit code; the parent settles FAILED; and the log group holds exactly the control job's and child :0's streams.
