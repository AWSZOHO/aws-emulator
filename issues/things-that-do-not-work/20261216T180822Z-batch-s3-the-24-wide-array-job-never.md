Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 9b96871596662865eaed576e10decae326292b35

# batch__s3: the 24-wide array job never settles — no child is expanded, run or placed, so the per-shard S3 writes and the out-of-scope PUT denial are never observable

> _Note: this issue was identified against the code base at commit `9b96871596662865eaed576e10decae326292b35`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a Batch array job of 24 children submitted against a Fargate queue never reaches a terminal state, so nothing the check grades is ever produced. Failing check: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

AWS: Smithy (com.amazonaws.batch#AWSBatchV20160810) binds SubmitJob as POST /v1/submitjob with required jobName, jobQueue and jobDefinition plus optional arrayProperties, and DescribeJobs as POST /v1/describejobs with required `jobs`; both model only ClientException (400) and ServerException (500), so the array-expansion and scheduling semantics are recorded/documented behavior only (AWS Batch array jobs). AWS expands an arrayProperties.size=N submission into N child jobs: DescribeJobs on the parent reports arrayProperties.statusSummary with SUCCEEDED == N and FAILED == 0 once they finish; ListJobs with arrayJobId enumerates exactly N children whose arrayProperties.index is exactly 0..N-1 with no gap and no duplicate; each child carries its OWN container.taskArn (N children are N distinct ECS tasks, never one execution reported N times), container.exitCode 0 and exactly one entry in attempts, and each reports both startedAt and stoppedAt. maxvCpus on the compute environment is a hard constraint, not advice: 24 children at 0.25 vCPU against maxvCpus=4 caps concurrency at 16, so at least one child must have a startedAt at or after the earliest child's stoppedAt. The containers run, so exactly the 24 intended output objects exist under the out/ prefix and nothing else, and a second job under the same jobRole gets AccessDenied on a PUT outside the role's allowed prefix while its in-scope PUT succeeds.

Emulator: no verdict at all. The replay records only `Error: the check timed out: its process outlived its 60s budget and was killed` — no statusSummary, no children, no taskArns, no exit codes and no S3 objects were observed, and no assertion in the check was ever reached. Hypothesis: the array submission is accepted but never expanded into children and/or the placed children never run, so DescribeJobs never reports SUCCEEDED/FAILED and the check's terminal-state poll spins until the budget expires. The divergence is the absence of any terminal answer, not a wrong one.

Why: every client of Batch array jobs — a waiter, a pipeline step, an orchestration Lambda — polls DescribeJobs for a terminal status. Against this emulator that poll never ends: the caller can distinguish neither success from failure nor a queued child from a lost one, the fan-out side effects the array exists to produce never appear, and an IAM scoping mistake in the jobRole is never surfaced because nothing ever executes under it.

Fix: the batch crate's SubmitJob array-expansion path (it must mint one child job per index 0..size-1), the job placement/scheduler that must respect the compute environment's maxvCpus and drive each child to a terminal status with its own taskArn, exitCode, attempts, startedAt and stoppedAt, and the container execution seam that performs the job's side effects under the jobRole so the role's prefix scoping is actually enforced.

Relation to open issues: 20261106T090000Z-batch-s3-a-placed-job-s-container-is-never-run.md records a placed single job's container never being run, and 20261104T041055Z-batch-logs-array-job-submission-is-unimplemented-and.md / 20261215T192330Z-batch-logs-a-sequential-array-job-never-expands-b006d1.md record array expansion under the batch__logs heading. None of them carries this check's replay key — the replay report marks this check neither ALREADY FILED nor OWNED — so it is filed here.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 3088/3434 passed (89.9%); 290 mismatched, 56 errored. The check appears under the report's `### batch__s3` heading with no ALREADY FILED and no OWNED by marker.

[mismatch] batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (from the check's own constants and assertions: _ARRAY_SIZE = 24, _MAX_VCPUS = 4, _VCPU = "0.25"): DescribeJobs on the parent reports arrayProperties.statusSummary with SUCCEEDED = 24 and FAILED = 0; ListJobs across every status enumerates 24 children; their arrayProperties.index values are exactly 0..23; the 24 children report 24 DISTINCT container.taskArn values and none is null; every child has container.exitCode == 0 and exactly 1 attempt; every child reports startedAt and stoppedAt, and at least one child's startedAt is >= the earliest stoppedAt (concurrency really capped at 16 by maxvCpus=4); exactly the keys out/shard-0 .. out/shard-23 exist and nothing else under out/shard-; each out/shard-i holds the SHA-256 of in/shard-i; a probe job under the same jobRole is answered AccessDenied for a PUT outside the role's arn:aws:s3:::<bucket>/out/* grant while its in-scope PUT succeeds.

Actual: nothing — the process was killed at the budget with no assertion reached, so there is no status, no code and no message to compare. The bucket name, role names, job ids and shard bodies are per-run values and are not requirements; the graded parts are the 24/0 statusSummary, the 0..23 index set, the 24 distinct taskArns, exitCode 0 with one attempt each, the queued-wave ordering, the exact out/ key set and the AccessDenied refusal of the out-of-scope PUT.

## Steps to Reproduce
1. CreateBucket and PutObject 24 input objects under in/shard-0 .. in/shard-23, recording each body's SHA-256.
2. Create an IAM jobRole granting only s3:GetObject on arn:aws:s3:::<bucket>/in/* and s3:PutObject on arn:aws:s3:::<bucket>/out/*, plus a task execution role and a CloudWatch log group.
3. Create a Fargate compute environment with maxvCpus=4 and a job queue associated with it; wait for the queue to be VALID.
4. RegisterJobDefinition twice (shard mode and probe mode) at 0.25 vCPU / 1024 MiB, naming the jobRole and execution role.
5. SubmitJob the shard definition with arrayProperties={"size": 24}, and SubmitJob the probe definition as a single job.
6. Poll DescribeJobs on the array parent until status is SUCCEEDED/FAILED or statusSummary reports a FAILED child. Expect SUCCEEDED = 24, FAILED = 0.
7. ListJobs the children across every status and assert: 24 children, indexes 0..23, 24 distinct container.taskArn values, exitCode 0 and one attempt each, startedAt/stoppedAt on every child with at least one child starting only after another stopped.
8. ListObjectsV2 and assert exactly out/shard-0..out/shard-23 exist, each carrying the SHA-256 of its own input shard; assert the probe job's out-of-scope PUT was AccessDenied and its in-scope PUT succeeded.
9. Against the emulator the check never reaches step 6's terminal state and is killed at its budget.
10. Re-replay: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.
