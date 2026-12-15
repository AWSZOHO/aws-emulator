Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-vfd-firehose-destination-mistakes
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-vfd-firehose-destination-mistakes ec2-vfd-log-format-field-name-refusals ec2-vfd-s3-destination-mistakes-then-recovery ec2-vfd-resource-and-flow-log-id-mistakes-are-atomic
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateFlowLogs|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateFlowLogs|4xx->4xx|$.Response.Errors.Error.Code
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 64050c50de05479e6b5d2aa4f78eb47876ade8de

# ec2 CreateFlowLogs refusal code and message text diverge for LogGroupName and LogFormat

> _Note: this issue was identified against the code base at commit `64050c50de05479e6b5d2aa4f78eb47876ade8de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFlowLogs

## Description
CreateFlowLogs refuses two malformed requests with the right HTTP status but the wrong error code and/or the wrong message text, so a client cannot tell from the response which parameter AWS objected to. 2 causes, both in the CreateFlowLogs request validation.

Cause 1 of 2: LogGroupName supplied with a non-CloudWatch-Logs destination type (fixture ec2-vfd-firehose-destination-mistakes, step task#6).
AWS: Smithy: CreateFlowLogsRequest.LogGroupName documentation - "The name of a new or existing CloudWatch Logs log group where Amazon EC2 publishes your flow logs. This parameter is valid only if the destination type is cloud-watch-logs." The recorded response is HTTP 400 with Response.Errors.Error.Code 'InvalidParameterValue' and the message 'LogDestination type must be cloud-watch-logs if LogGroupName is provided.' That message is entirely fixed text for this error class - it names no request value and no state value, so it must be reproduced verbatim whatever LogDestinationType was actually sent (kinesis-data-firehose, s3, ...).
Emulator: returns HTTP 400 and the correct code InvalidParameterValue, but the message 'LogGroupName is not supported when LogDestinationType is kinesis-data-firehose' - different fixed text, and it interpolates the submitted destination type, which AWS's message does not.
Why: a client (or a test asserting the documented refusal) matching AWS's message text for this misconfiguration sees an unrecognised string, and a client that surfaces the message to an operator gets guidance AWS never emits; because the emulator's wording varies with LogDestinationType, text matching cannot be repaired client-side either.
Fix: CreateFlowLogs input validation - the branch that rejects LogGroupName against the resolved LogDestinationType must emit AWS's fixed sentence.
Traces: ec2-vfd-firehose-destination-mistakes#task#6 (also clustered: ec2-vfd-log-format-field-name-refusals#task#6, ec2-vfd-s3-destination-mistakes-then-recovery#task#7).

Cause 2 of 2: LogFormat whose field list is not in the documented ${field-id} space-separated form (fixture ec2-vfd-log-format-field-name-refusals, step task#7).
AWS: Smithy: CreateFlowLogsRequest.LogFormat documentation - "Specify the fields using the ${field-id} format, separated by spaces." The recorded response is HTTP 400 with Response.Errors.Error.Code 'InvalidParameterValue' and the message "1 validation error detected: Value '${srcaddr},${dstaddr}' at 'logFormat' has an invalid format". The fixed text of that message is "1 validation error detected: Value '<value>' at 'logFormat' has an invalid format"; the only variable part is <value>, which is the LogFormat string exactly as submitted (the recording's '${srcaddr},${dstaddr}' is one such request value, not part of the template), and 'logFormat' is the wire member name.
Emulator: returns HTTP 400 but classifies the refusal as code 'InvalidParameter' and reports "Unknown fields provided: 'srcaddr},${dstaddr'" - a different error code, a different fixed text, and a value produced by splitting the format string on commas and stripping the ${} syntax, which leaks a mangled fragment rather than echoing the submitted value.
Why: the error code is part of the wire contract; a client branching on InvalidParameterValue (retry/report classification, and every SDK error-shape mapping) does not match InvalidParameter, so a well-formed refusal is seen as an unknown failure, and the message does not identify logFormat as the offending member.
Fix: CreateFlowLogs input validation - classify a malformed LogFormat as InvalidParameterValue and emit AWS's validation-error sentence, echoing the submitted LogFormat value unmodified.
Traces: ec2-vfd-log-format-field-name-refusals#task#7 (also clustered: ec2-vfd-resource-and-flow-log-id-mistakes-are-atomic#task#4, ec2-vfd-s3-destination-mistakes-then-recovery#task#3 and #task#4).

Neither cause is covered by any open issue: 20261127T205235Z-ec2-accepts-invalid-volume-snapshot-cidr-attribute-and.md concerns requests the emulator ACCEPTS that AWS refuses, and the two flow-log delivery issues (20261124T052905Z, 20261209T071435Z) concern records never being delivered, not the refusal classification of CreateFlowLogs input.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator built from this checkout:

Cause 1 - ec2-vfd-firehose-destination-mistakes#task#6, CreateFlowLogs, expected 400 / actual 400:
  $.Response.Errors.Error.Message: expected 'LogDestination type must be cloud-watch-logs if LogGroupName is provided.'
                                  actual   'LogGroupName is not supported when LogDestinationType is kinesis-data-firehose'
  Error.Code matches ('InvalidParameterValue'). Cluster also covers ec2-vfd-log-format-field-name-refusals#task#6 and ec2-vfd-s3-destination-mistakes-then-recovery#task#7 (3 steps).

Cause 2 - ec2-vfd-log-format-field-name-refusals#task#7, CreateFlowLogs, expected 400 / actual 400:
  $.Response.Errors.Error.Code:    expected 'InvalidParameterValue', actual 'InvalidParameter'
  $.Response.Errors.Error.Message: expected "1 validation error detected: Value '${srcaddr},${dstaddr}' at 'logFormat' has an invalid format"
                                  actual   "Unknown fields provided: 'srcaddr},${dstaddr'"
  Cluster also covers ec2-vfd-resource-and-flow-log-id-mistakes-are-atomic#task#4 and ec2-vfd-s3-destination-mistakes-then-recovery#task#3, #task#4 (4 steps).

Model evidence: Smithy CreateFlowLogsRequest.LogGroupName ("valid only if the destination type is cloud-watch-logs") and CreateFlowLogsRequest.LogFormat ("Specify the fields using the ${field-id} format, separated by spaces"); CreateFlowLogs declares no operation-specific error shapes, so the ec2Query Response.Errors.Error Code/Message pair is the only contract a client has.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or drive the ec2 endpoint directly.
2. Cause 1: POST Action=CreateFlowLogs with ResourceType=VPC, a valid ResourceId, TrafficType=ALL, LogDestinationType=kinesis-data-firehose, a LogDestination ARN and LogGroupName=<any name>. Observe HTTP 400 with Code InvalidParameterValue and message 'LogGroupName is not supported when LogDestinationType is kinesis-data-firehose'; AWS answers 'LogDestination type must be cloud-watch-logs if LogGroupName is provided.' Replay fixture ec2-vfd-firehose-destination-mistakes step task#6.
3. Cause 2: POST Action=CreateFlowLogs with ResourceType=VPC, a valid ResourceId, TrafficType=ALL, LogDestinationType=cloud-watch-logs, LogGroupName=<group> and LogFormat='${srcaddr},${dstaddr}' (comma-separated instead of space-separated). Observe HTTP 400 with Code InvalidParameter and message "Unknown fields provided: 'srcaddr},${dstaddr'"; AWS answers Code InvalidParameterValue with "1 validation error detected: Value '${srcaddr},${dstaddr}' at 'logFormat' has an invalid format". Replay fixture ec2-vfd-log-format-field-name-refusals step task#7.
4. Re-replay ec2-vfd-firehose-destination-mistakes, ec2-vfd-log-format-field-name-refusals, ec2-vfd-s3-destination-mistakes-then-recovery and ec2-vfd-resource-and-flow-log-id-mistakes-are-atomic to confirm both causes.
