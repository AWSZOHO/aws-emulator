Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle|_drain#6|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 1e6403c2010f417837fa8b1ea9a49cfb11221d58

# cloudwatch: the metric-stream estate lifecycle (CFN-deployed exclude/include streams, ListMetricStreams+GetMetricStream walk, StopMetricStreams, destroy) reaches no verdict — the check is killed at its budget

> _Note: this issue was identified against the code base at commit `1e6403c2010f417837fa8b1ea9a49cfb11221d58`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricStream

## Description
1 net-new root cause in the CloudWatch metric-stream lifecycle: the end-to-end deploy / walk / stop / destroy scenario over two CloudFormation-provisioned AWS::CloudWatch::MetricStream resources never reaches a verdict — the check is killed after 60.0 s with no assertion having fired, so every behaviour it covers (exclude-filter fidelity, the ListMetricStreams+GetMetricStream derivation, StopMetricStreams leaving State=stopped, and the post-destroy ResourceNotFoundException with an empty message) is unverified.

Cause 1 of 1: the metric-stream estate does not settle inside the check's budget. The check's first phase polls CloudFormation DescribeStacks for a terminal stack status and then immediately reads GetMetricStream for both streams; against the emulator the process is killed mid-phase.
  AWS:      Smithy (com.amazonaws.cloudwatch): GetMetricStream answers Name/Arn/FirehoseArn/RoleArn/IncludeFilters/ExcludeFilters/State/OutputFormat for a stream, ListMetricStreams pages Entries, StopMetricStreams takes Names and leaves the stream readable with State=stopped, and GetMetricStream on a deleted stream answers ResourceNotFoundException. A stream created with ExcludeFilters must read back with exactly those filters and no IncludeFilters, and vice-versa. Recorded behavior: on real AWS this lifecycle completes inside the check's budget (the budget is the recorded headroom), reaching the walk, the stop and the destroy legs.
  Emulator: "Check timed out after 60.0s" — the process is killed before any of the check's own assertions fire, so either the stack never reaches a terminal status or one of the calls in the deploy phase does not answer in time. No error code, no status, no payload is produced for the check to compare.
  Why:      a client driving metric streams through CloudFormation gets no settled estate to read: it cannot confirm that its exclude filter landed, cannot derive which of its streams is the exclude stream, and cannot observe the stop/destroy transitions. The whole metric-stream surface is effectively unusable end to end even though individual operations may answer in isolation.
  Emulator-side note: nothing runner-attributable is involved — no missing tool, no TLS/name-resolution failure of the runner, and no assertion on an account-specific or live-only value; the check simply never gets a settled answer.
  Fix:      the metric-stream lifecycle in this service's state together with the CloudFormation provisioning path for AWS::CloudWatch::MetricStream (the resource must reach a terminal, readable state promptly, with its filters, FirehoseArn and State as created), not the GetMetricStream serializer alone.
  Traces:   failing check cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 1259/1343 passed, 58 mismatched, 26 errored, bootstrap_signal false.

Service heading `### cloudwatch`: 737/744 (99%), 7 failed — six of them OWNED by open issues; the one below is NOT marked ALREADY FILED and NOT marked OWNED.

[mismatch] cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle
  Error: Check timed out after 60.0s

Expected (AWS): the check reaches a verdict within its budget, having read back the exclude stream with ExcludeFilters == [{Namespace: 'AWS/EC2', MetricNames: [the five template names, in template order]}] and no IncludeFilters, the include stream with IncludeFilters == [{Namespace: 'AWS/EC2'}, {Namespace: 'AWS/Lambda'}] and no ExcludeFilters, both with State 'running' and FirehoseArn equal to the stack's delivery-stream ARN; then ListMetricStreams + GetMetricStream deriving exactly the exclude stream; then StopMetricStreams leaving both at State 'stopped'; then after the stack delete, DescribeStackResources answering ValidationError with message 'Stack with id <stack> does not exist' and GetMetricStream answering ResourceNotFoundException with an EMPTY message.
Actual: nothing is compared — the process is killed at the 60.0 s budget. The stack/stream/bucket names in any one run are generated per run and are not part of the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateStack a template containing an S3 bucket + bucket policy, a Firehose delivery stream (S3 destination) and its role, two IAM roles, and two AWS::CloudWatch::MetricStream resources: one with ExcludeFilters=[{Namespace: AWS/EC2, MetricNames: [CPUUtilization, NetworkIn, NetworkOut, DiskReadBytes, DiskWriteBytes]}] and p99 StatisticsConfigurations, one with IncludeFilters=[{Namespace: AWS/EC2}, {Namespace: AWS/Lambda}] and p95 StatisticsConfigurations.
3. Poll DescribeStacks until the stack reaches a terminal status; expected CREATE_COMPLETE.
4. GetMetricStream for both stream names and compare ExcludeFilters/IncludeFilters/FirehoseArn/State as above.
5. Walk ListMetricStreams (following NextToken) and GetMetricStream each entry to derive the one stream carrying ExcludeFilters.
6. StopMetricStreams(Names=[both]) and read both back expecting State 'stopped'.
7. DeleteStack, then DescribeStackResources (expect ValidationError 'Stack with id <stack> does not exist') and GetMetricStream on the deleted stream (expect ResourceNotFoundException with an empty message).
Observed: the run never produces any of these comparisons — it is killed after 60.0 s.

## Resolution

Cause 1 of 1 — DECLINED: no emulator divergence. The report's own hypothesis ("either the stack
never reaches a terminal status or one of the calls in the deploy phase does not answer in time")
is disproved by measurement, and the wait that consumes the check's budget is in the check's own
teardown, whose span is the buffering interval the check's own template declares.

Measured in-tree over the assembled router, with the estate the check deploys — ONE `CreateStack`
with four template parameters and `CAPABILITY_IAM`, an `AWS::S3::Bucket` beside its
`AWS::S3::BucketPolicy`, IAM roles the template does and does not name, an
`AWS::KinesisFirehose::DeliveryStream` in both spellings of its Amazon S3 destination with a
1 MB / 60 s buffer, and two `AWS::CloudWatch::MetricStream` resources carrying
`StatisticsConfigurations` and `IncludeLinkedAccountsMetrics`:

* the deployment reaches `CREATE_COMPLETE` in a few seconds, and the whole recorded walk after it
  answers from state — both `GetMetricStream` reads (the declared filter half in template order,
  the other half absent entirely, `FirehoseArn` the stack's own delivery stream, `State`
  `running`), the paginated `ListMetricStreams` + `GetMetricStream` walk with and without
  `MaxResults`, `StopMetricStreams` moving both streams to `stopped`, emptying the destination,
  `DeleteStack`, and the post-destroy `ResourceNotFoundException` and `ValidationError "Stack with
  id <name> does not exist"` (`core/router/tests/all/cloudformation_metric_stream_estate_lifecycle.rs`
  — two whole lifecycles in 34 s);
* the destination's own span is pinned by
  `core/router/tests/all/cloudformation_metric_stream_destination_buffering_window.rs`: records a
  running stream exports are HELD for the interval the destination declares, written when it
  turns, and — because a stop does not reach into the delivery stream's buffer — the ones accepted
  before the stop are written at the NEXT turn of that same interval, after which the destination
  stays empty for several further turns.

What the check cannot fit is its own arithmetic, as its predecessors recorded its constants
(`_STACK_DEADLINE_S` 900 s polled every 10 s, `_DRAIN_DEADLINE_S` 600 s, `_QUIET_S` 90 s) against a
harness that kills it at 60 s: deploy and solve already cost ~12 s of the cap at the check's own
10 s `DescribeStacks` poll granularity, and its `_drain` loop — the frame this report's replay key
names, sleeping 2 s a pass — then needs the emptied destination to STAY empty for 90 s, longer than
the whole cap on its own and longer than the 60 s `BufferingHints$IntervalInSeconds` the template
asks for. No emulator behaviour shortens either: a documented wait keeps the value the request gave
it, so the destination holds its records for the interval it was configured with rather than for
however long a reader happens to be waiting. Same budget-exhaustion shape as the two predecessors of
this very replay key (`20261129T132236Z-…-listmetricstreams.md`,
`20261204T205410Z-…-metric-stream-lifecycle-never.md`), both resolved the same way.

Added here, because the report names it as a requirement and no end-to-end suite asked it: the
post-destroy `GetMetricStream` refusal is now asserted to carry NO message text, beside its code and
status, in `core/router/tests/all/cloudformation_metric_stream_estate_lifecycle.rs`.
