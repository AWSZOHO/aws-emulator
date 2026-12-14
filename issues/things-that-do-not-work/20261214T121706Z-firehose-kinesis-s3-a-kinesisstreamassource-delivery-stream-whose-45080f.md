Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative
Issue-Key: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative|run#19|Timeout|found = _find_marker_in_bucket(ctx, bucket_name, "bad/", bad_marker)
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.s3#AmazonS3
Issue-Commit: f06b125029519071184d63686cdb33543ab8a3ef

# firehose__kinesis__s3: a KinesisStreamAsSource delivery stream whose source role lacks kinesis:GetRecords is never faulted — no Kinesis.AccessDenied delivery-error event reaches its CloudWatch log stream, so the negative-permission check runs to the 60 s cap

> _Note: this issue was identified against the code base at commit `f06b125029519071184d63686cdb33543ab8a3ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Cause 1 of 1: Firehose does not model the authorization of the Kinesis-source read path of a KinesisStreamAsSource delivery stream, and emits no delivery-error telemetry when that read is denied. Failing check: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative.

NOTE ON OVERLAP: the open issue 20261213T122637Z-firehose-kinesis-s3-a-kinesisstreamassource-delivery-stream-whose--r2.md describes this same path (its Issue-Trace-Ids names this check id), but the replay report did NOT mark this check as OWNED by it — its recorded replay key (…|run#19|Timeout|time.sleep(10)) no longer matches where the check now stops — so the failure is filed here rather than dropped. A fixer closing one should re-replay this check for both.

AWS: Smithy (com.amazonaws.firehose#Firehose_20150804): KinesisStreamSourceConfiguration has required members KinesisStreamARN (pattern ^arn:.*:kinesis:[a-zA-Z0-9\-]+:\d{12}:stream/[a-zA-Z0-9_.-]+$) and RoleARN, documented as "The ARN of the role that provides access to the source Kinesis data stream"; S3DestinationConfiguration.CloudWatchLoggingOptions{Enabled, LogGroupName, LogStreamName} "Enables or disables CloudWatch logging" for the stream. The shape of the delivery-error log event itself is recorded behavior only — the model declares no shape for it. On real AWS, a KinesisStreamAsSource stream whose source role holds kinesis:DescribeStream, DescribeStreamSummary, GetShardIterator and ListShards but NOT kinesis:GetRecords assumes the role, is denied on GetRecords, therefore delivers nothing to its S3 destination, and writes an event into the configured log group/log stream whose JSON body carries "errorCode":"Kinesis.AccessDenied" together with an errorMessage. In that event the fixed text is the errorCode token "Kinesis.AccessDenied" and the JSON member names errorCode/errorMessage; the variable parts are the role ARN and the source stream ARN, taken from that stream's own KinesisStreamSourceConfiguration. A sibling delivery stream in the same stack reading the same Kinesis stream with kinesis:GetRecords granted delivers normally, and granting kinesis:GetRecords in place to the deficient role (same role name, same delivery stream, nothing recreated) restores delivery for that stream.

Emulator: the check never reaches an assertion — the replay reports a bare "Check timed out after 60.0s" with no assertion text, i.e. a poll ran to the suite cap instead of reporting a value. The polls that can run to the cap here are the positive control (the fully permissioned sibling's marker landing under the good/ prefix) and the deficient stream's delivery-error event carrying an "errorCode" field in the configured log group/log stream. Nothing in the emulator authorizes the Kinesis GetRecords read against KinesisStreamSourceConfiguration.RoleARN, and nothing writes a Firehose delivery-error event for a denied read, so the "errorCode":"Kinesis.AccessDenied" event the check greps for can never appear and the deficient stream is indistinguishable from the permissioned one.

Why: a client using this emulator to validate least-privilege IAM for a Kinesis-sourced Firehose stream gets the opposite answer from AWS. A role missing kinesis:GetRecords is never reported as broken, so an under-permissioned deployment passes here and then silently delivers nothing in a real account; and any alarm or runbook keyed on Firehose's CloudWatch delivery-error events (errorCode Kinesis.AccessDenied) can never be exercised, because the emulator publishes no delivery-error events at all.

Fix: the Firehose Kinesis-source ingestion path — assume KinesisStreamSourceConfiguration.RoleARN and authorize the kinesis:GetRecords call against that role's policy before pulling records, halting delivery for that stream when it is denied — plus the delivery-stream state/telemetry component that publishes delivery-error events into CloudWatchLoggingOptions' log group/stream, which must emit the Kinesis.AccessDenied event for that denial and must pick the grant up again, for the same stream and role, once the policy is amended in place.

Traces: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative (mismatch, hard 60 s timeout). Fixer caveat: this check also contains a hardcoded 150 s effect-absent window that is not bounded by the remaining budget, so confirming a fix needs the positive-control delivery and the Kinesis.AccessDenied event to be observable early in the run; the emulator-side gap is the unenforced GetRecords denial and the absent delivery-error event.

## Evidence
Failing check: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative — verdict mismatch, detail "Check timed out after 60.0s" (no assertion text, so a poll ran to the cap rather than reporting a value).

Expected (AWS): after two kinesis:PutRecord calls to the CFN-created source stream, (1) the sibling GoodDeliveryStream (role holds kinesis:GetRecords) writes its marker under the good/ prefix of the destination bucket; (2) the BadDeliveryStream's configured log stream receives an event whose body matches "errorCode":"Kinesis.AccessDenied"; (3) the bad marker never appears under the bad/ prefix; (4) after iam:PutRolePolicy grants kinesis:GetRecords to the same role in place, a newly put record is delivered under bad/.

Actual (emulator): step (1) and/or step (2) never happen inside the budget — the poll for an "errorCode" field in logs:GetLogEvents(LogGroupName, BadLogStreamName) runs until the harness kills the check at 60 s. No Firehose delivery-error event with any errorCode is produced for a Kinesis read the source role is not permitted to make, and the missing kinesis:GetRecords grant is not enforced at ingestion.

Stack under test (from the check's template): AWS::Kinesis::Stream (1 shard), AWS::S3::Bucket, AWS::Logs::LogGroup + two AWS::Logs::LogStream, two AWS::IAM::Role (GoodRole with kinesis:DescribeStream/DescribeStreamSummary/GetShardIterator/ListShards/GetRecords; BadRole identical minus GetRecords), two AWS::KinesisFirehose::DeliveryStream of DeliveryStreamType KinesisStreamAsSource with S3DestinationConfiguration prefixes good/ and bad/, BufferingHints {IntervalInSeconds: 0, SizeInMBs: 1}, CloudWatchLoggingOptions Enabled.

## Steps to Reproduce
1. CreateStack with the template above (Capabilities CAPABILITY_IAM, CAPABILITY_NAMED_IAM), wait for CREATE_COMPLETE, read Outputs BucketName, StreamName, LogGroupName, BadLogStreamName, BadRoleName.
2. kinesis:PutRecord two records to StreamName with distinct marker payloads (partition keys pk-good and pk-bad).
3. Poll s3:ListObjectsV2 + GetObject under prefix good/ for the first marker — AWS delivers it (positive control).
4. Poll logs:GetLogEvents(logGroupName=LogGroupName, logStreamName=BadLogStreamName, startFromHead=true) for an event whose message contains "errorCode":"<code>" — AWS yields Kinesis.AccessDenied; the emulator yields no such event and the poll runs to the harness cap.
5. Poll prefix bad/ for the second marker — AWS never delivers it while the grant is missing.
6. iam:PutRolePolicy on BadRoleName re-granting the same policy plus kinesis:GetRecords on the stream ARN, kinesis:PutRecord a third marker, then poll prefix bad/ — AWS now delivers it with nothing recreated.
