Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative
Issue-Key: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative|run#19|Timeout|time.sleep(10)
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.firehose#Firehose_20150804 com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.s3#AmazonS3
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# firehose__kinesis__s3: the CFN-deployed Firehose-from-Kinesis negative-permission scenario reaches no verdict — the whole per-check budget is spent before the stack's first delivery is observable

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDeliveryStream

## Description
Cause 1 of 1: the deploy-and-deliver path for a CloudFormation-provisioned Firehose delivery stream sourced from Kinesis does not reach its first observable delivery inside the harness's per-check budget, so the scenario produces no verdict at all.
AWS: recorded behavior only — the model says nothing about timing. Against real AWS the check deploys one stack holding a Kinesis stream, an S3 bucket, a CloudWatch log group and two Firehose delivery streams (one role fully permissioned, one role lacking exactly kinesis:GetRecords), writes one record for each, and then observes three things: the well-permissioned sibling delivers its marker under good/, the broken stream's CloudWatch delivery-error log records error code "Kinesis.AccessDenied", and the broken stream's marker stays absent from bad/; granting kinesis:GetRecords in place on the SAME role then restores delivery. Each of those waits has its own generous window (240 s for the positive control, 180 s for the error-log read, 150 s for the absence window, 240 s for the restore).
Emulator: the check ends with "Check timed out after 60.0s" — the entire budget is consumed before the first of those observations can be made, so none of the three assertions, and none of the restore beat, is ever evaluated. Nothing in the run reports which stage was slow.
Why: this is the only negative-delivery scenario covering Firehose's Kinesis-source read permission, and it silently reaches no verdict: neither the Kinesis.AccessDenied delivery-error log nor the "denied read delivers nothing" guarantee is exercised against the emulator, so a regression in either would not be caught. Every other check in this service group passes within the same budget, so the cost is specific to this deploy-then-deliver path.
Fix: the latency of the stack-deploy plus first-delivery path for a Kinesis-sourced AWS::KinesisFirehose::DeliveryStream — the CloudFormation stack settle and the Firehose consumer's first poll of its Kinesis source. Whichever of the two dominates should reach its first observable effect fast enough for the scenario to render a verdict; if a stage cannot be made fast, it should at least report progress rather than stalling silently.
Traces: firehose__kinesis__s3.cfn-deploy-firehose-missing-kinesis-permission-negative.

## Evidence
The only output is "Error: Check timed out after 60.0s" — no AWS call in the check returned a wrong answer, and no assertion was reached. The check's own waits are 240 s (good-role marker under good/), 180 s (Kinesis read error logged for <log group>/<bad log stream>), 150 s (absence window for the bad-role marker under bad/) and 240 s (restored marker after granting kinesis:GetRecords), each clamped to the remaining budget, so with 60 s total none of them can complete. The sibling checks in firehose__kinesis__s3 pass (24/25), so the emulator answers these services; it is this deploy-plus-delivery path that does not become observable in time.

## Steps to Reproduce
1. Deploy a CloudFormation stack containing: a Kinesis stream, an S3 bucket, a CloudWatch log group with a log stream for the bad delivery stream, a fully-permissioned Firehose role, a second role identical except that it lacks kinesis:GetRecords, and two AWS::KinesisFirehose::DeliveryStream resources (KinesisStreamAsSource on the same stream, S3 prefixes good/ and bad/).
2. PutRecord twice on the stream (one marker for each prefix).
3. Poll S3 under good/ for the good marker; poll the bad stream's CloudWatch delivery-error log stream for an error code and expect 'Kinesis.AccessDenied'; then confirm the bad marker stays absent under bad/.
4. PutRolePolicy on the SAME bad role granting kinesis:GetRecords, PutRecord again, and poll for that marker under bad/.
5. Observe that the run ends at the 60 s per-check budget before step 3 produces any reading.
