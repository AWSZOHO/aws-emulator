Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle|_drain#6|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 248d435b3696e58d4734dbbae9d2bd0c95dc3e69

# cloudwatch: the CloudFormation-provisioned metric-stream estate lifecycle reaches no verdict — the check hangs to its 60 s cap before the List/GetMetricStream walk can be graded

> _Note: this issue was identified against the code base at commit `248d435b3696e58d4734dbbae9d2bd0c95dc3e69`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricStream

## Description
Cause 1 of 1: the end-to-end metric-stream estate lifecycle never produces an answer — the run is killed at its 60 s budget, so none of the CloudWatch metric-stream assertions (filter projection, State, the ListMetricStreams+GetMetricStream derivation, StopMetricStreams) is ever reached.

AWS: the scenario deploys one CloudFormation stack carrying an S3 bucket, a Firehose delivery stream, two IAM roles and two AWS::CloudWatch::MetricStream resources (one with IncludeFilters [{Namespace: AWS/EC2}, {Namespace: AWS/Lambda}], one with ExcludeFilters [{Namespace: AWS/EC2, MetricNames: [CPUUtilization, NetworkIn, NetworkOut, DiskReadBytes, DiskWriteBytes]}]). On AWS the stack settles in a terminal state and then: GetMetricStream (Smithy: GetMetricStreamOutput carries Arn, Name, IncludeFilters, ExcludeFilters, FirehoseArn, RoleArn, State, CreationDate, LastUpdateDate, OutputFormat, StatisticsConfigurations; errors include ResourceNotFoundException @404) reports each stream's filters verbatim in template order, its FirehoseArn as the stack's delivery stream, and State 'running'; ListMetricStreams (Smithy: paginated on NextToken, Entries) enumerates both streams so a walk can select the one carrying ExcludeFilters; StopMetricStreams (Smithy: Names required, empty output, no error for a name that does not exist) leaves both streams reading State 'stopped'; after the stack is destroyed GetMetricStream answers ResourceNotFoundException. Each of those calls is answered promptly and the whole estate reaches a terminal state without an operator waiting.

Emulator: the check produces no verdict at all. It is terminated by the 60 s per-check cap while still in flight, so the harness records only 'Check timed out after 60.0s' — the emulator never settles the scenario far enough for a single metric-stream assertion to be graded. The phases the check journals stop short of its four phases (deploy / solve / cleanup / destroy); every poll loop in the check is otherwise bounded far above the cap (stack deadline 900 s, drain deadline 600 s), so the hang is in the operations it is waiting on, not in the check's own bookkeeping.

Why: a client that provisions metric streams through CloudFormation and then walks them with ListMetricStreams/GetMetricStream — the documented way to discover which stream excludes which namespace — gets no answer on the emulator at all. Nothing in this entire estate (filter round-trip, State transitions through StopMetricStreams, the post-destroy ResourceNotFoundException) can be relied on, and automation written against it blocks instead of failing fast.

Fix: the metric-stream lifecycle path — the CloudWatch state backing MetricStream records plus the resource handlers that provision them from a stack (AWS::CloudWatch::MetricStream and the AWS::KinesisFirehose::DeliveryStream it depends on) must each reach a terminal, readable state so that GetMetricStream/ListMetricStreams/StopMetricStreams answer immediately rather than leaving the caller polling. Note this is a distinct defect from the open issue 20261127T225047Z-cloudformation-cloudwatch-2-net-new-causes-an-alarm.md (which covers Fn::GetAtt State being null on a stream that IS provisioned): here no verdict is reached at all.

Traces: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle.

## Evidence
Failing check: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle [mismatch]

Expected (AWS): the four phases complete — deploy reads back ExcludeFilters == [{Namespace: AWS/EC2, MetricNames: [CPUUtilization, NetworkIn, NetworkOut, DiskReadBytes, DiskWriteBytes]}] and State 'running' on both streams; solve walks exactly the stack's two streams via ListMetricStreams and selects the exclude stream via GetMetricStream; cleanup's StopMetricStreams leaves both at State 'stopped'; destroy leaves GetMetricStream answering ResourceNotFoundException (error code 'ResourceNotFoundException', empty message) and DescribeStackResources answering ValidationError 'Stack with id <stack-name> does not exist' (fixed text with the stack name from the request).

Actual (emulator): no assertion is ever evaluated — the harness reports only:
  Check timed out after 60.0s
with the check still in flight, i.e. the scenario never settles into the states the walk reads.

## Steps to Reproduce
1. CreateStack with a template containing an S3 bucket + bucket policy, an IAM role for Firehose, an AWS::KinesisFirehose::DeliveryStream with an S3DestinationConfiguration, two IAM roles for metric streams, and two AWS::CloudWatch::MetricStream resources — one with IncludeFilters [{Namespace: AWS/EC2}, {Namespace: AWS/Lambda}] and p95 StatisticsConfigurations, one with ExcludeFilters [{Namespace: AWS/EC2, MetricNames: [CPUUtilization, NetworkIn, NetworkOut, DiskReadBytes, DiskWriteBytes]}] and p99 StatisticsConfigurations.
2. Poll DescribeStacks until the stack reaches a terminal status — expect CREATE_COMPLETE.
3. GetMetricStream on each stream name: expect the filters verbatim in template order, FirehoseArn equal to the stack's delivery-stream ARN, and State 'running'.
4. Walk ListMetricStreams (following NextToken) and call GetMetricStream per entry to select the stream carrying ExcludeFilters.
5. StopMetricStreams on both names, then GetMetricStream: expect State 'stopped' for both.
6. DeleteStack to DELETE_COMPLETE, then GetMetricStream on the exclude stream: expect ResourceNotFoundException with an empty message.
Observed: the run never gets through these steps and is killed at the 60 s cap with no verdict.
