Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative
Issue-Key: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative|run#19|Timeout|time.sleep(10)
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.s3#AmazonS3
Issue-Commit: a2a46e87fceb3a57a996473fb9c68ad3dd7326c9

# firehose__kinesis__s3: a KinesisStreamAsSource delivery stream whose source role lacks kinesis:GetRecords is never faulted — no Kinesis.AccessDenied delivery-error event is ever written to its CloudWatch log stream, so the negative-permission check hangs to the 60 s cap

> _Note: this issue was identified against the code base at commit `a2a46e87fceb3a57a996473fb9c68ad3dd7326c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Cause 1 of 1: Firehose does not model the Kinesis-source authorization failure path of a delivery stream, and emits no delivery-error telemetry for it.

AWS: Smithy (com.amazonaws.firehose): KinesisStreamSourceConfiguration has required members KinesisStreamARN and RoleARN, RoleARN documented as "The ARN of the role that provides access to the source Kinesis data stream"; S3DestinationConfiguration.CloudWatchLoggingOptions{Enabled, LogGroupName, LogStreamName} "Enables or disables CloudWatch logging" for the stream. The content of the delivery-error log event is recorded behavior only (the model declares no shape for it): on real AWS a KinesisStreamAsSource stream whose source role is granted kinesis:DescribeStream, DescribeStreamSummary, GetShardIterator and ListShards but NOT kinesis:GetRecords assumes that role, is denied on GetRecords, therefore delivers no record to its S3 destination, and writes a delivery-error event into the configured log group/log stream whose JSON body carries "errorCode":"Kinesis.AccessDenied" (the Kinesis-read error code Firehose documents for its data-delivery errors) alongside an errorMessage. In that event the fixed text is the errorCode token "Kinesis.AccessDenied" and the JSON member names (errorCode/errorMessage); the variable parts are the role ARN and source stream ARN taken from the stream's own KinesisStreamSourceConfiguration. A sibling delivery stream in the SAME stack reading the SAME Kinesis stream with kinesis:GetRecords granted delivers normally, and granting kinesis:GetRecords in place to the deficient role (same role name, same delivery stream, nothing recreated) restores delivery for that stream.

Emulator: the recorded state is never reached. The replay produced a bare hard stop — "Check timed out after 60.0s" — with no bounded assertion message, i.e. a poll ran to the suite cap instead of reporting a value. The two polls that can run to the cap here are (a) the positive control, the fully permissioned sibling's marker landing under the good/ prefix, and (b) the deficient stream's delivery-error event carrying an "errorCode" field in the configured log group/log stream. At least one of those never materialized; nothing in the emulator writes a Firehose delivery-error event for a denied Kinesis read, and nothing refuses the read, so the "errorCode":"Kinesis.AccessDenied" event the check greps for can never appear and the deficient stream is indistinguishable from the permissioned one. No open issue carries this path: the nearest open items are logs-side destination-permission items (20261212T162241Z-iam-kinesis-logs-a-subscription-filter-with-a.md, 20261208T053524Z-kinesis-lambda-logs-...) and firehose delivery items for Lambda/HTTP/OpenSearch destinations, none of which concern Firehose's Kinesis-source read authorization or its delivery-error logging.

Why: a client using this emulator to validate least-privilege IAM for a Kinesis-sourced Firehose stream gets the opposite answer from AWS. A role missing kinesis:GetRecords appears to work (or at least is never reported as broken), so an under-permissioned deployment passes the emulator and then silently delivers nothing in the real account; and any runbook or alarm keyed on Firehose's CloudWatch delivery-error events (errorCode Kinesis.AccessDenied) can never be exercised, because the emulator writes no delivery-error events at all.

Fix: the Firehose Kinesis-source ingestion path — assume KinesisStreamSourceConfiguration.RoleARN and authorize the kinesis:GetRecords call against that role's policy before pulling records, stopping delivery for that stream when it is denied — plus the delivery-stream state/telemetry component that emits delivery-error events into CloudWatchLoggingOptions' log group/stream, which must publish an event with errorCode "Kinesis.AccessDenied" for that denial and must pick the grant up again, for the same stream, once the policy is amended in place.

Traces: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative (mismatch, hard 60 s timeout). Note for the fixer: this check also contains its own hardcoded 150 s effect-absent window that is not bounded by the remaining budget, so confirming the fix needs the delivery-error event and the positive-control delivery to be observable early in the run; the emulator-side gap is the absent Kinesis.AccessDenied event and the unenforced GetRecords denial.

## Evidence
Failing check: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative — verdict mismatch, detail "Check timed out after 60.0s" (no assertion text, so a poll ran to the cap rather than reporting a value).

Expected (AWS): after two kinesis:PutRecord calls to the CFN-created source stream, (1) the sibling GoodDeliveryStream (role holds kinesis:GetRecords) writes its marker under the good/ prefix of the destination bucket; (2) the BadDeliveryStream's configured log stream receives an event whose body matches "errorCode" : "Kinesis.AccessDenied"; (3) the bad marker never appears under the bad/ prefix; (4) after iam:PutRolePolicy grants kinesis:GetRecords to the same role in place, a newly put record is delivered under bad/.

Actual (emulator): step (1) and/or step (2) never happen inside the budget — the check's poll for the "errorCode" field in logGroupName/logStreamName from the stack Outputs (LogGroupName, BadLogStreamName) runs until the harness kills the check at 60 s. No Firehose delivery-error event with any errorCode is produced for a Kinesis read the source role is not permitted to make, and the missing kinesis:GetRecords grant is not enforced at ingestion.

Stack under test (from the check's template): AWS::Kinesis::Stream (1 shard), AWS::S3::Bucket, AWS::Logs::LogGroup + two AWS::Logs::LogStream, two AWS::IAM::Role (GoodRole with kinesis:DescribeStream/DescribeStreamSummary/GetShardIterator/ListShards/GetRecords, BadRole identical minus GetRecords), two AWS::KinesisFirehose::DeliveryStream of DeliveryStreamType KinesisStreamAsSource with S3DestinationConfiguration prefixes good/ and bad/, BufferingHints {IntervalInSeconds: 0, SizeInMBs: 1} and CloudWatchLoggingOptions Enabled.

## Steps to Reproduce
1. CreateStack with the template above (Capabilities CAPABILITY_IAM, CAPABILITY_NAMED_IAM) and wait for CREATE_COMPLETE; read Outputs BucketName, StreamName, LogGroupName, BadLogStreamName, BadRoleName.
2. kinesis:PutRecord two records to StreamName (distinct marker payloads, partition keys pk-good and pk-bad).
3. Poll s3:ListObjectsV2 + GetObject under prefix good/ for the first marker — AWS delivers it (positive control).
4. Poll logs:GetLogEvents(logGroupName=LogGroupName, logStreamName=BadLogStreamName, startFromHead=true) for an event whose message contains "errorCode":"<code>" — AWS yields Kinesis.AccessDenied; the emulator yields no such event and the poll runs to the harness cap.
5. Poll prefix bad/ for the second marker — AWS never delivers it while the grant is missing.
6. iam:PutRolePolicy on BadRoleName re-granting the same policy plus kinesis:GetRecords on the stream ARN, PutRecord a third marker, then poll prefix bad/ — AWS now delivers it with no resource recreated.
