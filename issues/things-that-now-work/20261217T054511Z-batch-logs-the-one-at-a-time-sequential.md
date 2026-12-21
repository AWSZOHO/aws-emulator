Issue-Resolution: PARTIAL
Issue-Resolution-Note: Every FACT this check grades is served and is now pinned end to end,
 including the one read path no suite covered — the group SEARCH the check reads the children's
 output through. The new suite
 services/service-com-amazonaws-batch-awsbatchv20160810/tests/all/sequential_array_output_is_searchable.rs
 submits size-2 and size-3 arrays with dependsOn=[{"type":"SEQUENTIAL"}], waits for the parent to
 settle SUCCEEDED, and then walks FilterLogEvents over the array's log group to the end of its
 pagination: the group holds exactly one stream per child with exactly that child's own BEGIN=i /
 END=i lines, each event served once and in one timestamp order, the per-child searches add up to
 the whole group's, and child i's first event never predates child i-1's last. The same suite
 asserts the CHAIN's cost off the children's own startedAt/stoppedAt windows: strictly less than
 the seconds the programs named together and never less than the work each link really did.
 The wall clock a client waiting on such a chain pays was also cut, by two spans per link: a job
 held PENDING on a dependency is now RUNNABLE at the instant that dependency reached its terminal
 status rather than a span later (PENDING is where a job waits on what it depends on and RUNNABLE
 where the scheduler may place it, so nothing of this service's clock stands between those two
 facts; the released job still pays the placement's own span), and the attach of an awsvpc task's
 interface now takes ONE task transition in total with each documented step a share of it, exactly
 as that crate already reads the RELEASE of the same interface. A measured three-child chain of
 `sleep 15` children went from 20.34 s to 17.84 s.
 The replay key above still times out, and that half is OPEN — but it is NOT the array's cost, which
 is what 20261130T122116Z-batch-logs-a-sequential-array-job-s-index.md and
 20261207T114511Z-batch-logs-the-sequential-array-job-ordering-scenario.md assumed. Measured here:
 with every span this chain pays collapsed to 100 ms (the Amazon ECS transition span, this service's
 phase span, the reading of a named wait and the span an attempt's declared work runs for), the array
 settles in about 1.5 s end to end and the crate's own array suites still pass — and the check is
 STILL killed at its 60 s budget. Forcing the parent terminal-but-FAILED showed the check does reach
 `run#6` ("every child exits 0, so the array parent must end SUCCEEDED") with
 arrayProperties.statusSummary.SUCCEEDED == 3 inside the budget, so what outlives the budget is the
 work the check does AFTER the array has settled (its own convergence gate over the log group, three
 identical reads 10 s apart) plus its own setup polling, neither of which any emulator-side change
 reaches. No further array-side speed-up is available without cutting this project's 2-5 s transient
 spans, which would make a running job unobservable to a client polling at AWS's own cadence and
 regress 20261127T172359Z-batch-logs-a-container-job-s-running-window.md.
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
