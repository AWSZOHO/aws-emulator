Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: c5173d527472636fc7504a307ca78e10e7309c09

# batch: a 24-shard array job never completes, so the array-job S3 check is killed at its 60s budget

> _Note: this issue was identified against the code base at commit `c5173d527472636fc7504a307ca78e10e7309c09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: an AWS Batch array job of 24 shards never reaches a terminal state within the check's budget, so none of the per-shard S3 writes or the out-of-scope PutObject denial can be observed.

AWS: SubmitJob with an array size of 24 runs each child job, every shard writes its own object (keyed by its AWS_BATCH_JOB_ARRAY_INDEX) into the bucket, and a shard's attempt to put an object outside its IAM-scoped prefix is denied; the parent array job settles SUCCEEDED/FAILED and DescribeJobs reports each child's terminal status. Recorded behaviour: the check polls the job to a terminal state and then reads the objects back.

Emulator: the check never finishes — its process outlives the 60s budget and is killed, so the array job did not settle and no shard object or denial was read back.

Why: a client that submits an array job and waits for it gets a job that never terminates; no job-driven S3 output is ever produced and no IAM scoping of a shard can be verified.

Fix: the Batch array-job execution/settlement path (child job fan-out and terminal-status transition), which the job's S3 side effects depend on.

Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied.

## Evidence
Expected: the 24-shard array job settles, each shard's own object is present in the bucket, and a shard's put outside its scoped prefix is denied.
Actual: "Error: the check timed out: its process outlived its 60s budget and was killed" — the job never settled.

## Steps to Reproduce
1. Create a Batch compute environment, queue and job definition whose job role grants s3:PutObject only under the shard's own prefix.
2. SubmitJob with arrayProperties={size:24}.
3. Poll DescribeJobs for a terminal status — it is still non-terminal when the budget expires, and the bucket holds no shard objects.
