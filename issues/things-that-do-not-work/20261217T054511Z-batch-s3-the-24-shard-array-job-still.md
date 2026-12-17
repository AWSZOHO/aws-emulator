Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.s3#AmazonS3
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# batch__s3: the 24-shard array job still reaches no verdict — no child settles, so the per-shard S3 writes and the out-of-scope PUT denial are never observable

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a 24-wide array job never settles, so nothing it was to prove about S3 access can be read.
AWS: SubmitJob with arrayProperties.size 24 expands into 24 children; each child runs, writes the one S3 object its own index addresses, and is denied (AccessDenied) when it PUTs an object outside the prefix its job role is scoped to; the parent reaches a terminal state and the 24 objects are listable. The recorded run observes all of this within its budget.
Emulator: the check's process outlived its 60 s budget and was killed with no verdict — no child is placed or run, so neither the per-shard writes nor the out-of-scope denial is ever exercised.
Why: a client fanning work out through an array job and asserting per-shard S3 effects gets neither objects nor a terminal parent in bounded time.
Fix: the array-job expansion and child placement/execution in SubmitJob's state/scheduler (the S3 side is never reached). The open issues 20261216T180822Z-batch-s3-the-24-wide-array-job-never.md, 20261216T173305Z-batch-s3-the-24-wide-array-job-s3.md and 20261217T035410Z-batch-s3-batch-a-24-shard-array-job-never-finishes.md describe this scenario; the check still reaches no verdict.
Traces: the check below.

## Evidence
batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied — Error: the check timed out: its process outlived its 60s budget and was killed. No array child, no S3 object and no AccessDenied response were observed.

## Steps to Reproduce
Replay batch__s3.batch-array-24-shards-write-own-object-and-out-of-scope-put-denied: create the bucket, job role and queue, SubmitJob with arrayProperties.size 24, then poll DescribeJobs for the parent/children and S3 for the per-shard objects.
