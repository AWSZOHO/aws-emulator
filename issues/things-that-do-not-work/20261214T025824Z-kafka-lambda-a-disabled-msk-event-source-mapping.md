Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records
Issue-Key: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records|_invoke#3|Timeout|return out
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 55070da431af7da68e025b65f32086531755f461

# kafka__lambda: a disabled MSK event source mapping and its re-enable catch-up reach no verdict — the MSK→Lambda path never delivers a record, so the check is killed at its budget

> _Note: this issue was identified against the code base at commit `55070da431af7da68e025b65f32086531755f461`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEventSourceMapping

## Description
One net-new root cause, grounded in a failing behavioral check whose replay key is not carried by any open issue.

Cause 1 of 1: the MSK→Lambda event-source-mapping delivery path never produces an invocation, so the whole disable/re-enable contract (a Disabled mapping withholds records and its poller leaves the consumer group; a re-enabled mapping resumes from the committed offset and delivers exactly the records produced during the outage window) is never exercised at all — the check is killed by its 60.0s budget before any phase reaches an assertion.

AWS: recorded behavior only for the timing; the model states the control-plane shape — Lambda UpdateEventSourceMapping is PUT /2015-03-31/event-source-mappings/{UUID} returning 202 with EventSourceMappingConfiguration (members State, StateTransitionReason, LastProcessingResult, Topics, EventSourceArn, FunctionArn, FilterCriteria), errors InvalidParameterValueException/ResourceConflictException/ResourceInUseException/ResourceNotFoundException (400/409/400/404). AWS's documented rule for a Kafka source is that Enabled=false moves the mapping through Disabling to State Disabled, at which point the managed poller leaves the mapping's consumer group on the broker and commits nothing further, records continue to accumulate in the topic's log, and Enabled=true moves it through Enabling to Enabled, where the poller rejoins the same group, resumes from its last committed offset and delivers the backlog to the function. Each delivered record carries eventSource "aws:kafka", eventSourceArn equal to the cluster ARN the mapping was created against, its own topic/partition/offset, timestampType CREATE_TIME, and its Kafka headers as an ordered list that may repeat a key. The recording shows all of that completing inside the check's budget on real AWS.

Emulator: the check is killed with "Check timed out after 60.0s". No record ever reaches the sink, so the first delivery barrier (_await_items for the first batch) is never satisfied and nothing after it runs: the Disabled-state poller departure, the outage-window produce, the twin-mapping control record, the unchanged-offset assertion and the re-enable catch-up are all unreached. "Delivers nothing while disabled" is therefore indistinguishable from "delivers nothing ever", and the resume-from-committed-offset behavior is entirely unproven.

Why: a client wiring MSK→Lambda gets no events at all; disable cannot be used as a back-pressure or maintenance control and re-enable does not replay the backlog, so an application or an integration test that waits for the first invocation hangs instead of failing with a diagnosis, and the offsets a consumer group reports cannot be trusted.

Fix: the Lambda event-source-mapping poller for Amazon MSK sources — its Enabled/Disabling/Disabled/Enabling state machine in the UpdateEventSourceMapping handler and state, its poll/invoke loop with real consumer-group membership and offset commits, and the MSK broker data-plane reachability (SASL/IAM over TLS on 9098 for a Serverless cluster) the poller and the in-VPC producer both depend on.

Related open issue 20261210T220840Z-kafka-lambda-both-msk-event-source-mapping-delivery.md describes the same contract reaching no verdict, but the replay suite does not report it as owning this check's replay key, so it is named here rather than relied on; it does not cover this failure.

Traces: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records.

## Evidence
Check kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records [mismatch]
  expected: the first produced batch is delivered to the sink coordinate-for-coordinate and byte-for-byte (eventSource "aws:kafka", eventSourceArn = the cluster ARN, timestampType CREATE_TIME, ordered repeated headers), the mapping's consumer group holds committed offsets summing to the batch size and reports at least one member; after UpdateEventSourceMapping(Enabled=false) and State Disabled the poller's group has 0 members and its committed offsets do not move while a second batch is acked into the log; after UpdateEventSourceMapping(Enabled=true) and State Enabled the sink holds both batches and the committed offsets sum to the total.
  actual:   "Check timed out after 60.0s" — no record is ever delivered, so the very first delivery barrier is never satisfied and every assertion after it is unreached.

The check runs against MSK Serverless' only listener, SASL/IAM over TLS on port 9098, from an in-VPC client, and reads the mapping's group back over the native protocol — so the absence is observed from outside the poller, not inferred from the control plane.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite against the built emulator.
2. Create an MSK Serverless cluster, a multi-partition topic, a DynamoDB sink table, a Lambda function and an event source mapping over that topic with an explicit consumer group id; wait for the mapping to report State Enabled.
3. Produce a batch of keyed records with repeated binary headers from an in-VPC client over SASL/IAM:9098 and wait for them at the sink: observe no invocation ever occurs and the check is killed at 60.0s.
4. (Unreached) Call UpdateEventSourceMapping(UUID, Enabled=false), wait for State Disabled, confirm the poller left its consumer group, produce a second batch, verify the records are in the log via a native read-back and that the sink still holds only the first batch; then call UpdateEventSourceMapping(UUID, Enabled=true) and verify the backlog is delivered from the committed offset.
