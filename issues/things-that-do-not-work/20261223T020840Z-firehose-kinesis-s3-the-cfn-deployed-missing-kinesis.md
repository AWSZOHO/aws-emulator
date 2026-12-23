Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative
Issue-Key: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative|run#19|Timeout|time.sleep(10)
Issue-Finder-Service: com.amazonaws.firehose#Firehose_20150804
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.s3#AmazonS3
Issue-Commit: 87051d423444d3a0018641ce050cec76fd764fa5

# firehose__kinesis__s3: the CFN-deployed missing-kinesis-permission delivery scenario reaches no verdict — the whole scenario budget is consumed before any assertion reports

> _Note: this issue was identified against the code base at commit `87051d423444d3a0018641ce050cec76fd764fa5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Cause 1 of 1: the cross-service scenario that deploys a CloudFormation stack with two KinesisStreamAsSource Firehose streams — one role with kinesis:GetRecords, one without — and then checks delivery, the logged Kinesis.AccessDenied error code and the restore-after-grant path never reaches any of its assertions: the check is cut off after exhausting its wall budget. Failing check id: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative.

AWS: recorded behavior only (the Smithy model states nothing about delivery latency or delivery-error log codes). The recording shows: a Kinesis-sourced delivery stream whose role carries the full kinesis read actions delivers a record put to the source stream under the good/ prefix of the destination bucket; the sibling stream whose role lacks kinesis:GetRecords delivers nothing under bad/ and writes an error record whose ErrorCode is exactly 'Kinesis.AccessDenied' to its CloudWatch log stream; after PutRolePolicy grants the missing action in place, the same stream then delivers under bad/. Every step of that sequence completed inside the recording's budget.

Emulator: no step of the sequence is observed. The replay ends with "Check timed out after 60.0s" — the scenario's stack deploy plus its first delivery poll consume the entire budget the runner allows it, so neither the positive control (good/ marker delivered), nor the Kinesis.AccessDenied log assertion, nor the absence window, nor the restore poll ever reports. Which step consumes the budget cannot be isolated from the replay output alone; note also that the scenario's 150 s absence window is the one wait it does not clamp to its remaining budget, so part of the overrun may be scenario-side rather than emulator latency.

Why: a client cannot distinguish "this permission gap blocks delivery" from "this pipeline never delivers": the Kinesis-source read path, its delivery-error log code and its recovery after an in-place policy grant are all unverified against the emulator, and a user deploying this estate waits indefinitely for data that may never arrive.

Fix: the Kinesis-source read/delivery path of the firehose service (the KinesisStreamAsSource delivery pump in services/service-com-amazonaws-firehose-firehose-20150804/src/state/delivery.rs and src/state/kinesis_source.rs) together with the CloudFormation stack-create path for AWS::KinesisFirehose::DeliveryStream — make the deploy-then-deliver sequence settle promptly enough to reach a verdict, and surface the role-denied read as a Kinesis.AccessDenied delivery-error log record.

Traces: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative.

## Evidence
Expected (AWS, from the recording): the stack deploys; a record put to the shared Kinesis stream appears under good/ in the destination bucket; the under-permissioned sibling logs an error record with ErrorCode 'Kinesis.AccessDenied' ('Kinesis.AccessDenied' is the fixed text; the log group/stream names come from the stack's outputs) and delivers nothing under bad/; after granting kinesis:GetRecords in place, the next record appears under bad/.
Actual (emulator): "Check timed out after 60.0s" — the check is terminated before its first assertion reports. No status, error code or message is produced to compare; the divergence is that the sequence never completes.

## Steps to Reproduce
1. Deploy the scenario's CloudFormation template: an S3 bucket, a Kinesis stream, two AWS::KinesisFirehose::DeliveryStream resources of type KinesisStreamAsSource over that stream (prefixes good/ and bad/), with one role holding the full kinesis read actions and one role missing kinesis:GetRecords, plus CloudWatch log group and streams.
2. kinesis.PutRecord two records to the source stream.
3. Poll the bucket under good/ for the first marker — this is where the emulator run is still waiting when the budget is exhausted.
4. Poll the bad stream's CloudWatch log stream for a delivery error record and read its ErrorCode (expected 'Kinesis.AccessDenied').
5. PutRolePolicy the missing kinesis actions onto the bad role, put another record, and poll under bad/ for it.
6. Replay firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative to confirm the fix.
