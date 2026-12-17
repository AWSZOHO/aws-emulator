Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: e75257449e26dfe32951eaf19960a479edf058d5

# batch__s3: the 24-wide Batch array job still never settles, so the per-shard S3 writes and the out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `e75257449e26dfe32951eaf19960a479edf058d5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: an array SubmitJob is accepted but its children are never expanded, placed, run or completed, so the scenario is killed at the harness's 60 s process cap with nothing graded.

AWS: Smithy com.amazonaws.batch#SubmitJob accepts arrayProperties.size and returns 200 {jobArn, jobName, jobId}; the lifecycle itself is recorded behavior only (the model states no timing or expansion rule). In the recording, an array SubmitJob with arrayProperties.size = 24 against a Fargate compute environment whose maxVCpus caps concurrency expands into 24 children with indices 0..23; each child runs its container, reads the shard AWS_BATCH_JOB_ARRAY_INDEX names and writes exactly one object under 'out/', the children drain in waves under the maxVCpus cap and the parent reaches SUCCEEDED. A sibling job under the same jobRole, whose policy grants s3:PutObject only on 'arn:aws:s3:::<bucket>/out/*', receives AccessDenied for a PUT under 'other/' and HTTP 200 for its in-scope PUT.

Emulator: nothing of the array lifecycle becomes observable. The check's own waits are budgeted in the hundreds of seconds, yet the run is killed at the runner's 60 s process cap before any DescribeJobs read reports a terminal status — so none of the 24 expected objects, the per-shard digests, the 'nothing else written' assertion or the AccessDenied arm is ever evaluated.

Why: a client that submits an array job and polls for completion never converges; the per-child S3 effects and the jobRole authorization boundary — the two things this scenario exists to prove — are unobservable, so no workload built on Batch array jobs can be exercised against the emulator.

Fix: the Batch job-execution path — array expansion in the SubmitJob handler and the placement/run/terminal-state progression in the job scheduler/state behind DescribeJobs — so an array job settles without operator intervention; the jobRole credential scoping applied to the container's S3 calls follows from it.

Already-open issues naming the same scenario that did NOT carry this check's replay key, so the failure resurfaced unowned in this sweep: 20261217T061836Z-batch-s3-the-24-wide-batch-array-job.md, 20261217T054511Z-batch-s3-the-24-shard-array-job-still.md, 20261217T035410Z-batch-s3-batch-a-24-shard-array-job-never-finishes.md, 20261216T180822Z-batch-s3-the-24-wide-array-job-never.md, 20261216T173305Z-batch-s3-the-24-wide-array-job-s3.md and 20261106T090000Z-batch-s3-a-placed-job-s-container-is-never-run.md. None of them covers this failure as filed; a fixer should close them together.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Behavioral replay (simparity-behavioral-aws-v1) of this checkout: service heading `batch__s3` 2/3 (67%), 1 failed. Failing check `[mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied` — "the check timed out: its process outlived its 60s budget and was killed". The report marks it neither ALREADY FILED nor OWNED.

Actual: no terminal DescribeJobs status and no S3 object observed before the kill.

Expected (recording): the array parent reaches SUCCEEDED; exactly 24 objects exist under 'out/', object i holding the SHA-256 of shard i's bytes and nothing outside that set; a sibling job under the same jobRole gets AccessDenied on a PUT to 'other/' and HTTP 200 on its in-scope PUT to 'out/'.

The check sets its own waits far above the runner cap (the array drain and per-child polling are budgeted in the hundreds of seconds), so the kill means no part of the array progressed to a readable terminal state — not that a single assertion disagreed.

## Steps to Reproduce
1. Create a bucket and seed 24 objects 'in/shard-0' .. 'in/shard-23' with distinct bodies.
2. Create an IAM jobRole granting only s3:GetObject on 'arn:aws:s3:::<bucket>/in/*' and s3:PutObject on 'arn:aws:s3:::<bucket>/out/*', plus a Fargate execution role and a CloudWatch log group.
3. Create a Fargate compute environment whose maxVCpus is below 24 x the per-child vCPU, and a job queue on it.
4. RegisterJobDefinition with that jobRole/execution role and a container that reads 'in/shard-$AWS_BATCH_JOB_ARRAY_INDEX' and writes its SHA-256 to 'out/<index>'.
5. SubmitJob with arrayProperties={'size': 24} and poll DescribeJobs for the parent's terminal status.
6. Observe that the parent never leaves its non-terminal state and no object appears under 'out/'; the run is killed at the 60 s process cap.
7. Submit a second job under the same jobRole that PUTs to 'other/<key>' and then to 'out/<key>': the first must be AccessDenied, the second must succeed.
8. Re-replay batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.
