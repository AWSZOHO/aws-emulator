Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order
Issue-Key: batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order|_await_group_settled#6|Timeout|return view
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 835d9048498e92936632bb4d757b2c108fae73b2

# batch__logs: the one-at-a-time SEQUENTIAL array-job ordering scenario still reaches no verdict — the array never settles inside the check budget

> _Note: this issue was identified against the code base at commit `835d9048498e92936632bb4d757b2c108fae73b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubmitJob

## Description
Cause 1 of 1: a SEQUENTIAL array job never progresses to a terminal state, so the ordering contract is ungradeable.
AWS: a SubmitJob with arrayProperties.size N and a SEQUENTIAL dependency expands into N children that run strictly one at a time in ascending index order — child k starts only after child k−1 reaches SUCCEEDED, each child writes its own CloudWatch Logs stream, and the parent reaches SUCCEEDED; the recorded run observes that sequence and settles inside the check's budget.
Emulator: the check's process outlived its 60 s budget and was killed with no verdict at all — the submit → child expansion → per-child run → terminal parent sequence never completes, so neither the one-at-a-time behavior nor the per-child log streams can be read.
Why: a client submitting a sequential array job gets no terminal state and no child logs in bounded time; every downstream read (log stream per child, exit codes, ordering) is unreachable.
Fix: the array-job expansion and SEQUENTIAL dependency handling in SubmitJob's state/scheduler, and the per-child job execution that writes log streams. The open issue 20261211T183025Z-batch-logs-a-sequential-array-job-never-expands.md describes the same family of failure for this scenario and the fixed issues 20261215T192330Z-batch-logs-a-sequential-array-job-never-expands-b006d1.md and 20261207T114511Z-batch-logs-the-sequential-array-job-ordering-scenario.md claimed it; the check still reaches no verdict.
Traces: the check below.

## Evidence
batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order — Error: Check timed out after 60.0s. No child job, no terminal parent status and no log stream were observed before the kill; the recorded AWS run completes the same sequence.

## Steps to Reproduce
Replay batch__logs.batch-sequential-array-children-run-one-at-a-time-in-index-order: register a container job definition, create a compute environment and queue, SubmitJob with arrayProperties.size>1 and a SEQUENTIAL dependency, then poll ListJobs/DescribeJobs for the children and CloudWatch Logs for each child's stream.
