Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 6a063213873bec9c5bb5d1d4ed680c66ea5f48a7

# batch__s3: a 24-wide Batch array job never reaches a terminal status, so the per-shard S3 writes and the out-of-scope PUT denial are never graded

> _Note: this issue was identified against the code base at commit `6a063213873bec9c5bb5d1d4ed680c66ea5f48a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: an array job submitted with arrayProperties.size = 24 never settles — DescribeJobs reports neither a terminal parent status nor any progress in arrayProperties.statusSummary — so the whole array/maxvCpus/jobRole-scope scenario is killed at the check's 60 s budget with no verdict reached.

NOTE: several open issues describe this same check reaching no verdict — 20261220T041048Z-batch-s3-a-24-wide-array-job-never.md, 20261220T005411Z-batch-s3-a-24-wide-batch-array-job-3600ec.md, 20261219T231344Z-batch-s3-a-24-child-array-job-over.md, 20261219T205745Z-batch-s3-batch-a-24-shard-array-job-never-completes.md, 20261217T054511Z-batch-s3-the-24-shard-array-job-still.md and earlier ones. The replay report does NOT mark this check as owned by any of them, so none of them carries its replay key; this issue files it with that key attached so a fixer can re-replay the exact check.

AWS: recorded behavior only (the Smithy model states no timing). AWS Batch expands an array job of size N into N children, each a distinct ECS task; children are placed in waves bounded by the compute environment's maxvCpus, every child reports its own startedAt/stoppedAt, container.exitCode and exactly one attempt, ListJobs enumerates exactly the N children with indexes 0..N-1, and the parent's arrayProperties.statusSummary converges to SUCCEEDED == N / FAILED == 0. The child containers' S3 traffic is authorized against the job definition's jobRoleArn: a PUT inside the role's `out/*` scope succeeds, a PUT to `other/` outside it is refused with HTTP 403 and `<Code>AccessDenied</Code>` and leaves nothing under that prefix.

Emulator: the submitted array job never reaches SUCCEEDED or FAILED and never reports a non-zero FAILED count in statusSummary, so the poll for a terminal parent runs until the check's process is killed. Replay detail: `the check timed out: its process outlived its 60s budget and was killed`. Because the parent never settles, nothing downstream is exercised at all: child enumeration, distinct taskArns, per-child exitCode/attempts, the wave behaviour under maxvCpus, the 24 `out/shard-<i>` objects and their SHA-256 contents, the probe job's out-of-scope AccessDenied and the whole-bucket negative space are all unobserved.

Why: a client that submits an array job and waits on DescribeJobs for a terminal status waits forever — no array workload can ever complete against the emulator, and every downstream contract (per-child identity, concurrency capping by maxvCpus, jobRole prefix scoping of the containers' S3 calls) is unverifiable rather than merely wrong.

Fix: the SubmitJob handler's array-job expansion and the job-state machine that advances children to RUNNING and then to a terminal status (and the parent statusSummary aggregation that is derived from them), plus the placement loop that admits children in waves bounded by the compute environment's maxvCpus.

Traces: behavioral check batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected (AWS, recorded behavior): within the check's budget, DescribeJobs on the array parent reports a terminal status with arrayProperties.statusSummary {SUCCEEDED: 24, FAILED: 0}; ListJobs enumerates 24 children with indexes 0..23, 24 distinct container.taskArn values, container.exitCode 0 and exactly 1 attempt each, and startedAt/stoppedAt showing at least one child starting only after another stopped (maxvCpus caps concurrency); S3 then holds exactly in/shard-0..23, out/shard-0..23 and out/probe-report, and the probe container's report carries DENIED_CODE=AccessDenied, DENIED_STATUS=403, REPORT=ok with nothing under other/.
Actual (emulator): the parent array job never reaches SUCCEEDED/FAILED and statusSummary never reports progress; the check is killed at its budget — `the check timed out: its process outlived its 60s budget and was killed`. No assertion past the terminal-state poll is ever evaluated.

## Steps to Reproduce
1. Create an S3 bucket and put 24 objects in/shard-0 .. in/shard-23.
2. Create an IAM job role scoped to s3:GetObject on <bucket>/in/* and s3:PutObject on <bucket>/out/*, plus an execution role and a CloudWatch log group.
3. Create a Fargate compute environment and job queue with a small maxvCpus (so 24 children at the job's vCPU cannot all run at once).
4. Register a job definition whose container hashes its own shard and writes out/shard-<index>, and submit it with arrayProperties={"size": 24}.
5. Poll DescribeJobs on the returned jobId for a terminal status / statusSummary: the emulator never settles it, so the scenario is killed at the 60 s budget before any child, object or denial can be graded.
