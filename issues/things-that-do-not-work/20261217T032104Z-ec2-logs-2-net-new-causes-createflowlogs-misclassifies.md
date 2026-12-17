Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__logs.flow-log-cloudwatch-destination-naming-another-service-arn-rejected ec2__logs.flow-log-event-ingestion-time-follows-the-record-end-and-timestamp-is-its-start
Issue-Key: ec2__logs.flow-log-cloudwatch-destination-naming-another-service-arn-rejected|run#23|AssertionError|assert (code, message) == expected, (
Issue-Key: ec2__logs.flow-log-event-ingestion-time-follows-the-record-end-and-timestamp-is-its-start|run#46|AssertionError|raise AssertionError(f"only {len(mine)} record(s) of the caused connection reached the group")
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ec2#AmazonEC2
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# ec2__logs: 2 net-new causes — CreateFlowLogs misclassifies a non-logs destination ARN (InvalidParameter + emulator wording), and an accepted cloud-watch-logs flow log delivers no records

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFlowLogs

## Description
Two independent defects in VPC flow logs with a cloud-watch-logs destination.

Cause 1 of 2: the refusal for a destination ARN of another service has the wrong error code and an emulator-authored message.
AWS: recorded behavior only for the exact text — CreateFlowLogs with LogDestinationType=cloud-watch-logs and a LogDestination ARN that is not a log-group ARN is refused with code `InvalidParameterValue` and the standard validation sentence `1 validation error detected: Value '<logDestination ARN>' at 'logDestination' has an invalid format`. Fixed text: "1 validation error detected: Value '" … "' at 'logDestination' has an invalid format"; the only variable part is the ARN copied from the request.
Emulator: it answers code `InvalidParameter` with its own sentence `Invalid cloud-watch-logs destination: <arn>`.
Why: a client that branches on the error code (InvalidParameterValue is EC2's validation class) does not match, and a client that parses the 'N validation error(s) detected' envelope to report which member failed gets nothing; both the code and the wording are part of the contract.
Fix: CreateFlowLogs' request validation/error construction in the ec2 handler.
Traces: ec2__logs.flow-log-cloudwatch-destination-naming-another-service-arn-rejected

Cause 2 of 2: an accepted cloud-watch-logs flow log never delivers a record for traffic it covers.
AWS: recorded behavior only — a flow log on a VPC with a cloud-watch-logs destination writes one record per captured flow to the destination log group, with the event's `timestamp` at the record's capture-window start and its ingestion time following the window end.
Emulator: zero records reach the group for the connection the check causes, so neither the record's presence nor its timestamp/ingestion-time relationship can be observed.
Why: a client that depends on flow log delivery (security review, traffic accounting, metric filters over flow records) sees an empty log group and cannot tell a correctly-configured flow log from a broken one; the configuration is accepted, so nothing reports the failure.
Fix: the ec2 flow-log delivery path that writes captured records into the destination CloudWatch Logs group (including the timestamp/ingestion-time derivation from the capture window).
Traces: ec2__logs.flow-log-event-ingestion-time-follows-the-record-end-and-timestamp-is-its-start

## Evidence
Cause 1 — ec2__logs.flow-log-cloudwatch-destination-naming-another-service-arn-rejected:
  expected = ("InvalidParameterValue", "1 validation error detected: Value '<sqs arn>' at 'logDestination' has an invalid format")
  AssertionError: a cloud-watch-logs destination naming an SQS ARN gave ('InvalidParameter', 'Invalid cloud-watch-logs destination: arn:aws:sqs:us-west-2:000000000000:sim2real-fl-dst-f56579bf047a')

Cause 2 — ec2__logs.flow-log-event-ingestion-time-follows-the-record-end-and-timestamp-is-its-start:
  AssertionError: only 0 record(s) of the caused connection reached the group
  Expected: at least one flow log record for the caused connection in the destination log group, timestamp = capture-window start, ingestion time after the window end.
  Actual: the group holds no record at all.

## Steps to Reproduce
1. Create a log group and a vpc-flow-logs delivery role, then call CreateFlowLogs(ResourceType='VPC', LogDestinationType='cloud-watch-logs', LogDestination=<an SQS ARN>) — the emulator answers InvalidParameter 'Invalid cloud-watch-logs destination: <arn>' instead of InvalidParameterValue "1 validation error detected: Value '<arn>' at 'logDestination' has an invalid format".
2. Call CreateFlowLogs with the log group's own ARN (accepted), cause traffic on the VPC, and poll the group — no flow log record ever arrives.
