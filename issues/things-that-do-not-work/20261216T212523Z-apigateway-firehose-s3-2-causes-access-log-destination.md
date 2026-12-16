Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__firehose__s3.access-log-stream-without-the-amazon-apigateway-prefix-rejected apigateway__firehose__s3.stage-access-logging-and-variables-take-effect-through-firehose-without-a-redeploy
Issue-Key: apigateway__firehose__s3.access-log-stream-without-the-amazon-apigateway-prefix-rejected|_refused#1|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: apigateway__firehose__s3.stage-access-logging-and-variables-take-effect-through-firehose-without-a-redeploy|_until#1|AssertionError|raise AssertionError(f"timed out after {budget_s:.0f}s waiting for {what}; last={last!r}")
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.firehose#Firehose_20150804 com.amazonaws.s3#AmazonS3
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# apigateway__firehose__s3: 2 causes — access-log destination stream name prefix not enforced, and access-log records never reach the delivery stream

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStage

## Description
Two distinct root causes. A fixer must close both.

Cause 1 of 2: UpdateStage accepts a Firehose access-log destination whose delivery stream name lacks the required prefix.
AWS: when a stage's accessLogSettings.destinationArn names a Kinesis Data Firehose delivery stream, the stream's name must begin with 'amazon-apigateway-'. A stream without that prefix is refused 400 BadRequestException whose message begins with the fixed text "Kinesis Firehose delivery stream name must begin with the characters 'amazon-apigateway-': " and ends with the refused stream's own resource name, 'deliverystream/<stream name>', taken from the request's ARN; the stage is left with no accessLogSettings at all. A prefixed stream is accepted and reads back as the stage's destinationArn and format. The model types UpdateStage's refusal as BadRequestException/400.
Emulator: the PATCH answers 200 and GetStage reads accessLogSettings back with the unprefixed arn:aws:firehose:...:deliverystream/<unprefixed name>.
Why: a client wires access logs to a stream AWS will refuse, and only finds out in production; the refusal and its message cannot be relied on.
Fix: destinationArn validation in the apigateway UpdateStage/CreateStage access-log settings handler.
Traces: apigateway__firehose__s3.access-log-stream-without-the-amazon-apigateway-prefix-rejected.

Cause 2 of 2: stage access logs are never delivered to the Firehose stream.
AWS: once a stage carries accessLogSettings pointing at an amazon-apigateway- delivery stream, invoking the stage produces access-log records in that stream (and so in its S3 destination) without a redeploy, and stage-variable changes take effect the same way.
Emulator: after invoking the stage the check waits 30 s for a first access-log record and reads none (last=[]), so nothing is ever delivered.
Why: access logging is accepted and reported on the stage but produces no data; any pipeline built on access logs is silently empty.
Fix: the access-log emitter in the execute-api data plane — it must write a record per invoke to the configured Firehose destination.
Traces: apigateway__firehose__s3.stage-access-logging-and-variables-take-effect-through-firehose-without-a-redeploy.

## Evidence
Cause 1: AssertionError: expected a refusal, but the call succeeded: HTTPStatusCode 200 ... 'accessLogSettings': {'format': '$context.requestId $context.status', 'destinationArn': 'arn:aws:firehose:us-west-2:000000000000:deliverystream/sim2real-xsvc-bare-...'}; expected BadRequestException whose message starts "Kinesis Firehose delivery stream name must begin with the characters 'amazon-apigateway-': " and ends "'deliverystream/<stream>'", with the stage left without accessLogSettings.
Cause 2: AssertionError: timed out after 30s waiting for a first access-log record; last=[].

## Steps to Reproduce
Cause 1: create two ACTIVE Firehose delivery streams, one named 'amazon-apigateway-<x>' and one without the prefix; deploy a REST API stage; UpdateStage replacing /accessLogSettings/destinationArn with the unprefixed stream's ARN and /accessLogSettings/format with a format string.
Cause 2: point the same stage at the prefixed stream, invoke the stage, and poll the stream's S3 destination for access-log records.
