Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records
Issue-Key: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records|_esm_state#3|Timeout|return {
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.kafka#Kafka com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 0d95e0d5a13d0c0f973fb89b60d222926c05f3e3

# kafka__lambda: an MSK event source mapping that is disabled and then re-enabled never completes — the missed records are never delivered

> _Note: this issue was identified against the code base at commit `0d95e0d5a13d0c0f973fb89b60d222926c05f3e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEventSourceMapping

## Description
Cause 1 of 1: an MSK (Kafka) event source mapping that is disabled, written to while disabled, and then re-enabled never delivers the records it missed; the sequence never completes at all.
AWS: recorded behavior only for the delivery semantics (Smithy: UpdateEventSourceMapping carries Enabled, and the mapping's State moves Enabled -> Disabling -> Disabled -> Enabling -> Enabled). While the mapping is Disabled, Lambda polls nothing and the function is not invoked; the records written in that window stay at the topic's committed offset, and when the mapping is re-enabled Lambda resumes from that offset and delivers every missed record to the function exactly once. The open issue 20261210T220840Z-kafka-lambda-both-msk-event-source-mapping-delivery.md is adjacent but does not carry this replay key.
Emulator: the sequence never completes — `Check timed out after 60.0s`, so neither the "nothing delivered while disabled" observation nor the catch-up delivery after re-enable is produced. Hypothesis: the MSK event source mapping never reaches a usable state (the cluster's SASL/IAM listener on 9098, the mapping's enable/disable transitions, or the poller's offset resumption does not complete), so no invocation ever occurs.
Why: a client cannot pause and resume a Kafka consumer: disabling a mapping and re-enabling it silently loses the window's records (and in the emulator produces no answer at all), so the at-least-once guarantee a Kafka-triggered application depends on does not hold.
Fix: the MSK event source mapping's enable/disable state transitions and the Kafka poller's committed-offset resumption in the Lambda event-source plane.
Traces: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records.

## Evidence
Expected: with the mapping Disabled, records produced to the topic cause no invocation; after UpdateEventSourceMapping(Enabled=True) the mapping returns to State Enabled and the function receives every record produced during the disabled window. Actual: `Error: Check timed out after 60.0s` — the sequence produced no delivery observation at all.

## Steps to Reproduce
1. Create an MSK Serverless cluster (SASL/IAM over TLS on port 9098 is the only listener) and a topic.
2. CreateEventSourceMapping from the topic to a Lambda function and let it deliver once.
3. UpdateEventSourceMapping(Enabled=False) and wait for State Disabled; produce records to the topic -> expect no invocation.
4. UpdateEventSourceMapping(Enabled=True) and wait for State Enabled -> expect the records produced in step 3 to be delivered. The sequence never completes.
