Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter
Issue-Key: iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter|run#33|Timeout|time.sleep(3.0)
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 40e26d195716d73fcf0334a0692b66bbe429b1bc

# iam__kinesis__logs: a subscription filter with a Kinesis destination delivers nothing, so the INFREQUENT_ACCESS refusal check hangs to the 60 s cap (1 cause)

> _Note: this issue was identified against the code base at commit `40e26d195716d73fcf0334a0692b66bbe429b1bc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutSubscriptionFilter

## Description
One root cause. Cause count: 1.

=== Cause 1 of 1: CloudWatch Logs subscription-filter delivery to a Kinesis stream destination never happens, so the check's positive control never converges and its negative assertion is never reached ===
AWS: PutSubscriptionFilter(logGroupName, filterName, filterPattern="", destinationArn=<kinesis stream ARN>, roleArn=<role trusted by logs.amazonaws.com with kinesis:PutRecord>) is accepted on a STANDARD log class group, and every subsequent PutLogEvents batch on that group is delivered to the stream as a gzip-compressed CloudWatch Logs payload with messageType="DATA_MESSAGE", logGroup=<the group name> and one logEvents entry per log event. Smithy (logs PutSubscriptionFilter): required logGroupName/filterName/filterPattern/destinationArn, optional roleArn; modeled errors InvalidOperationException, InvalidParameterException, LimitExceededException, OperationAbortedException, ResourceNotFoundException (all HTTP 400) and ServiceUnavailableException (500). The model says nothing about delivery itself — recorded behavior only: the recording shows the matching event arriving on the destination shard within the control's measured latency, read back with GetShardIterator(TRIM_HORIZON)/GetRecords.
Emulator: the check is terminated with 'Error: Check timed out after 60.0s'. The bounded poll that waits for the STANDARD control group's tagged line to appear on the Kinesis shard (120 s budget) never sees it, so the check burns its whole runner budget on a condition the emulator never reaches and is killed. No delivery to the Kinesis destination is ever observed.
Why: a client that wires log ingestion to a Kinesis stream through a subscription filter gets an accepted filter and a permanently silent stream — the pipeline is inert. Nothing distinguishes "the filter pattern excluded this event" from "nothing is ever delivered", and because the control never converges, the downstream behavior this check exists to pin is never exercised at all: PutSubscriptionFilter against an INFREQUENT_ACCESS log group (CreateLogGroup with logGroupClass="INFREQUENT_ACCESS") must be REFUSED with error code 'ValidationException' and message 'This operation is only supported on the Standard log class.' (recorded behavior only; this pair is not among the modeled errors above). That message is entirely fixed text with no variable parts. A fix that restores delivery but still accepts a filter on an INFREQUENT_ACCESS group will fail this check again on that assertion.
Fix: the PutSubscriptionFilter handler and the log-ingest delivery path for Kinesis-stream destinations in the CloudWatch Logs service (evaluate the filter on PutLogEvents ingest and PutRecord the gzip DATA_MESSAGE payload to the destination stream under the filter's roleArn), plus the log-class gate in PutSubscriptionFilter's validation. Two open issues cover the LAMBDA destination of the same feature and do NOT carry this check's replay key or the Kinesis destination: 20261024T150703Z-lambda-logs-sqs-a-cloudwatch-logs-subscription-filter.md and 20261029T182816Z-lambda-logs-sqs-the-non-matching-subscription-filter.md (see also 20261029T180026Z-dynamodb-lambda-logs-cloudwatch-logs-subscription-filter-never-invokes-its-lambda.md).
Traces: iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter.

## Evidence
Failing check iam__kinesis__logs.infrequent-access-log-group-refuses-a-subscription-filter (verdict: mismatch). Replay detail: 'Error: Check timed out after 60.0s'.
Expected (AWS): (a) PutSubscriptionFilter on the STANDARD control group is accepted and the tagged PutLogEvents line appears on the Kinesis shard as {logGroup: <standard group>, message: <tag>} inside a gzip DATA_MESSAGE payload; (b) PutSubscriptionFilter on the INFREQUENT_ACCESS twin is refused with ('ValidationException', 'This operation is only supported on the Standard log class.'); (c) nothing from the INFREQUENT_ACCESS group is ever delivered to the stream.
Actual: step (a) never happens — the shard yields no DATA_MESSAGE for the control group, the bounded poll runs to its deadline and the runner kills the check at the 60 s cap, so (b) and (c) are never evaluated.

## Steps to Reproduce
1. kinesis CreateStream(ShardCount=1); wait for StreamStatus=ACTIVE; read StreamARN and the shard id from DescribeStream.
2. iam CreateRole trusting logs.amazonaws.com for sts:AssumeRole; PutRolePolicy allowing kinesis:PutRecord on that stream ARN.
3. logs CreateLogGroup (default STANDARD class); PutSubscriptionFilter(filterName="f", filterPattern="", destinationArn=<stream ARN>, roleArn=<role ARN>) — accepted.
4. logs CreateLogStream + PutLogEvents with one uniquely tagged message on that group.
5. kinesis GetShardIterator(TRIM_HORIZON) + GetRecords; gunzip each record and look for messageType=DATA_MESSAGE with logGroup=<the group> and the tagged message.
   Observed: no such record ever arrives; the check is killed at 60 s.
   Expected: the tagged message arrives on the shard, after which PutSubscriptionFilter on an INFREQUENT_ACCESS log group must be refused with ValidationException / 'This operation is only supported on the Standard log class.' and deliver nothing.
