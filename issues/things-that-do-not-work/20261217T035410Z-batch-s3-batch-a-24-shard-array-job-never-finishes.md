Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 52bd24759de4ffb5143a7c74fcd8724d6d6a62e2

# batch: a 24-shard array job never finishes within the check budget

> _Note: this issue was identified against the code base at commit `52bd24759de4ffb5143a7c74fcd8724d6d6a62e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: an AWS Batch array job of 24 shards, each writing its own S3 object, never reaches a terminal state within the replay budget.
AWS: recorded behavior only — a SubmitJob with `arrayProperties.size = 24` runs every child job; each shard writes exactly its own object to the bucket and a put outside its assigned scope is denied by the job role; the whole array reaches SUCCEEDED and the bucket holds one object per shard.
Emulator: the check's process outlived its 60-second budget and was killed, so the array never reached a terminal state and the per-shard objects were never observed.
Why: a client that submits an array job and waits on its terminal state waits indefinitely; nothing downstream of the array (the shard objects and the out-of-scope denial) can happen.
Fix: the Batch array-job scheduler/runner — child-job creation and progression to a terminal state.
Traces: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied. Note for the fixer: this is a timeout, not an asserted value, so the first thing to establish on re-replay is whether the array makes any progress at all.

## Evidence
`Error: the check timed out: its process outlived its 60s budget and was killed`. Expected: the array job reaching a terminal state with 24 child jobs, one S3 object per shard, and an out-of-scope PutObject denied by the job role.

## Steps to Reproduce
1. Create a compute environment, job queue and job definition.
2. SubmitJob with arrayProperties.size=24 where each shard writes `shard-<index>` to a bucket and also attempts a put outside its scoped prefix.
3. Poll DescribeJobs for the array's terminal state and list the bucket.
