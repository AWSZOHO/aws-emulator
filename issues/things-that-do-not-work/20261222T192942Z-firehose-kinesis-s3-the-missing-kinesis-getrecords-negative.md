Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative
Issue-Key: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative|run#19|Timeout|time.sleep(10)
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.s3#AmazonS3
Issue-Commit: be2dca35320be712064cda64545681d4eb1ebb24

# firehose__kinesis__s3: the missing-kinesis:GetRecords negative-delivery check reaches no verdict — it is killed at the 60 s harness cap in the CloudFormation stack-create wait

> _Note: this issue was identified against the code base at commit `be2dca35320be712064cda64545681d4eb1ebb24`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause: a whole behavioral scenario in the firehose/kinesis/s3 estate produces no answer at all, so none of the Firehose-role permission behaviour it covers can be observed on the emulator.

Not covered by an open issue. The open Firehose delivery issues name different destinations or different beats (20261129T054559Z-… a Lambda ProcessingConfiguration stream never delivering, 20261220T212033Z-… an ExtendedS3 record in the nine-stack estate, 20261028T050836Z-… an HttpEndpointDestination), and none carries this check's replay key or its CloudFormation-deploy wait.

Cause 1 of 1: the check is cut off by the harness with no assertion and no verdict, which localises the stall to the one wait in it that is not clamped to the harness budget — the CloudFormation stack-create poll.
AWS: recorded behavior only (the scenario is a deploy-and-observe flow, not a single modeled call). On AWS, CreateStack for this template followed by DescribeStacks reaches a terminal StackStatus (CREATE_COMPLETE for a valid template) and the check then goes on to assert the modeled behaviour: the fully-permissioned sibling delivery stream reading the same Kinesis stream delivers its record under good/, the delivery stream whose role holds kinesis:DescribeStream, DescribeStreamSummary, GetShardIterator and ListShards but NOT kinesis:GetRecords delivers nothing under bad/ and writes a delivery-error event to its CloudWatch log stream whose JSON carries "errorCode": "Kinesis.AccessDenied", and granting kinesis:GetRecords in place on the SAME role restores delivery for a later record.
Emulator: the check never reaches any of those assertions. The suite reports exactly "Check timed out after 60.0s" with no traceback, i.e. the harness killed the process rather than an assertion firing. Every polling helper in this check that is given ctx clamps its own deadline to ctx.time_left() - 5 s and would therefore have raised an AssertionError ("… not met within …s. Last result: …") inside the budget; the ONLY wait that is not clamped is the CREATE_COMPLETE/CREATE_FAILED/ROLLBACK_* poll inside the check's _deploy_cfn helper, which is called without ctx and with timeout_s=300. Hypothesis: the stack does not reach a terminal StackStatus within the harness budget, so the process is killed in that poll; whether the stall is in the stack's resource provisioning or in DescribeStacks' status reporting must be established from the emulator's own CloudFormation state.
Why: a client gets no answer at all for this estate. Beyond the lost verdict, the Firehose IAM-boundary behaviour this scenario exists to pin — delivery refused for exactly the one missing Kinesis read permission, the Kinesis.AccessDenied delivery-error event, and the restore after the grant — is entirely unobservable, so nothing stops that permission gap from silently delivering (or silently never delivering, which is indistinguishable here).
Fix: the CloudFormation stack provisioning for this template's resource set (AWS::S3::Bucket, AWS::IAM::Role with inline policies, AWS::Logs::LogGroup/LogStream and two AWS::KinesisFirehose::DeliveryStream resources over one AWS::Kinesis::Stream) and the DescribeStacks status it reports — whichever resource handler leaves the stack short of a terminal status; then the Firehose Kinesis-source read path and its delivery-error logging, which the check asserts once the deploy returns.
Traces: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative.

## Evidence
firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative — the suite's entire failure detail is "Error: Check timed out after 60.0s". No Python frame, no assertion message, so the check did not get far enough to compare any value.
What was expected, in order, once the deploy returns: (1) DescribeStacks(StackName=<the created stack>) reports StackStatus CREATE_COMPLETE with Outputs BucketName, StreamName, LogGroupName, BadLogStreamName and BadRoleName; (2) after PutRecord of a good-marker and a bad-marker record to the one Kinesis stream, ListObjectsV2/GetObject under prefix good/ contains the good marker; (3) GetLogEvents(logGroupName=<LogGroupName>, logStreamName=<BadLogStreamName>, startFromHead=True) yields an event whose message JSON holds "errorCode": "Kinesis.AccessDenied" — the check asserts that exact code; (4) nothing under prefix bad/ contains the bad marker across a 150 s absence window; (5) after PutRolePolicy grants the same role kinesis:GetRecords on the same stream ARN, a further record's marker does appear under bad/.
Actual: none of (1)-(5) was ever evaluated. The structural evidence for where it stalled is in the check itself: its _poll_until clamps to `max(1.0, min(timeout_s, ctx.time_left() - 5.0))` whenever ctx is passed, and every delivery/log poll passes ctx — so any of those failing would have surfaced as an AssertionError naming the unmet condition, not as a harness kill. _deploy_cfn calls _poll_until for the stack status WITHOUT ctx at timeout_s=300.0, which can block past the 60 s cap; that is the only such call in the check.
The stack name, bucket name, markers and log-stream name in this scenario are per-run generated values and are not part of the requirement.

## Steps to Reproduce
1. CreateStack with the check's template: one AWS::Kinesis::Stream; one AWS::S3::Bucket; one AWS::Logs::LogGroup with two AWS::Logs::LogStream children; two AWS::IAM::Role resources for Firehose, one with the full Kinesis read set (DescribeStream, DescribeStreamSummary, GetShardIterator, ListShards, GetRecords) plus the S3 write set, the other identical but WITHOUT kinesis:GetRecords; and two AWS::KinesisFirehose::DeliveryStream resources with KinesisStreamSourceConfiguration on that stream, delivering to prefixes good/ and bad/ respectively, each with CloudWatchLoggingOptions pointing at its own log stream. Capabilities CAPABILITY_IAM, CAPABILITY_NAMED_IAM.
2. Poll DescribeStacks(StackName) for a terminal StackStatus. Expected: CREATE_COMPLETE well inside a 60 s budget, with the five Outputs listed above. Observed today: the scenario is killed at the 60 s cap while waiting here — capture the stack's StackStatus and DescribeStackEvents at that moment to see which resource is not settling.
3. Once the stack settles, PutRecord two JSON records (good/bad markers) to the stream.
4. Poll ListObjectsV2(Bucket, Prefix='good/') + GetObject for the good marker — the fully-permissioned sibling must deliver.
5. Poll GetLogEvents(logGroupName, logStreamName=<the bad stream's log stream>, startFromHead=True) and extract "errorCode" from the event message; expect exactly "Kinesis.AccessDenied".
6. Re-check ListObjectsV2(Bucket, Prefix='bad/') repeatedly for 150 s: the bad marker must NOT appear.
7. PutRolePolicy on the SAME bad role granting kinesis:GetRecords (plus the rest of the read set) on the stream ARN, PutRecord a further record, and poll prefix bad/ — the new marker must now appear, with nothing recreated.
