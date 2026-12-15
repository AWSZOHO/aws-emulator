Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records
Issue-Key: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records|_esm_state#3|Timeout|return {
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka com.amazonaws.lambda#AWSGirApiService
Issue-Commit: b3a0d2060c7824e5d4060161bfc09ec7a911efec

# kafka__lambda: a disabled/re-enabled MSK event source mapping reaches no verdict — nothing is ever delivered to the sink, so the check is killed at its 60.0s budget

> _Note: this issue was identified against the code base at commit `b3a0d2060c7824e5d4060161bfc09ec7a911efec`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEventSourceMapping

## Description
One net-new root cause, grounded in a failing behavioral check.

Cause 1 of 1: the MSK -> Lambda event-source-mapping poller never delivers a record, so the whole disable/re-enable catch-up contract is unobservable and the check is killed by its budget rather than reaching a verdict.

Note: open issue 20261210T220840Z-kafka-lambda-both-msk-event-source-mapping-delivery.md describes the same contract reaching no verdict, but it does not carry this run's replay key for this check, so this run's failure is filed here and that issue is named rather than relied on. Open issues 20261209T013101Z-kafka-lambda-an-msk-event-source-mapping-s.md and 20261210T203131Z-kafka-lambda-an-msk-event-source-mapping-s-0e7bc2.md are in the same area and are likewise named, not relied on.

AWS: recorded behavior only for the poller's timing; the documented rules the check exercises are: an event source mapping created against an MSK cluster reaches State "Enabled", its poller joins a REAL consumer group on the broker (visible to an independent client via ListGroups/DescribeGroups, with >= 1 member) and commits that group's offsets as it delivers; each delivered record carries eventSource "aws:kafka", eventSourceArn equal to the cluster ARN the mapping was created against, the broker-assigned topic/partition/offset, timestampType "CREATE_TIME", the key and value byte-for-byte as produced, and Kafka headers as an ORDERED list that may repeat a key (header values rendered as JSON arrays of signed bytes). UpdateEventSourceMapping(UUID, Enabled=false) moves the mapping to State "Disabled" and its poller LEAVES the consumer group (0 members), after which records acked into the topic are not delivered and the group's committed offsets do not move; UpdateEventSourceMapping(UUID, Enabled=true) returns it to "Enabled" and the poller resumes from the committed offset and delivers exactly the records produced during the disabled window, byte for byte, while a native consumer in a different group still reads the whole log (the poller's commits consume the group's offsets, not the log).

Emulator: the check never reaches any of those assertions. It is killed by its budget — "Check timed out after 60.0s" — before a single record reaches the sink, so none of the enabled-delivery, group-membership, disabled-silence, frozen-offset or re-enable-catch-up assertions ever run. Whatever the control plane reports for the mapping's State, the data path produces no invocation: an MSK Serverless cluster whose only listener is SASL/IAM over TLS on 9098, a topic, a sink Lambda and an ESM over them yield an empty sink.

Why: a client wired MSK -> Lambda receives no events at all. It cannot distinguish "disabled, correctly withholding" from "permanently dead poller", cannot rely on Enabled=false as a back-pressure or maintenance control, and cannot rely on re-enable replaying the backlog from the committed offset. Worse than a wrong answer, the call does not fail with a diagnosis: anything that waits for the first invocation hangs until its own deadline, which is exactly the symptom a user would be debugging.

Fix: the Lambda event-source-mapping poller for MSK/self-managed-Kafka sources — its enable/poll/invoke loop, its real consumer-group join and offset commits, its event-payload serializer (eventSource/eventSourceArn/partition/offset/timestampType/ordered repeated headers), and its Enabled/Disabling/Disabled/Enabling state machine including leaving the group on disable and resuming from the committed offset on re-enable — together with the MSK broker data-plane reachability and bring-up that the poller and the in-VPC producer both depend on.

Traces: kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records.

## Evidence
Check kafka__lambda.msk-lambda-event-source-mapping-disabled-delivers-nothing-then-reenabled-delivers-the-missed-records
  expected: the mapping reaches Enabled and its poller joins the broker group (>= 1 member, the only group on the cluster) and delivers the first batch of records to the sink at the broker-assigned coordinates with key/value/headers byte-exact and timestampType CREATE_TIME; UpdateEventSourceMapping(Enabled=false) -> State Disabled and the poller leaves the group (0 members), records acked during that window are NOT delivered and the group's committed offsets stay put while a native consumer still reads them from the log; UpdateEventSourceMapping(Enabled=true) -> State Enabled and exactly the missed records are delivered from the committed offset, with the group's committed offsets summing to the full count.
  actual:   "Check timed out after 60.0s" — the check is killed before the first record ever reaches the sink, so none of the above is ever observed; the emulator's MSK->Lambda path is indistinguishable from a poller that never runs.

The check uses MSK Serverless' only listener, SASL/IAM over TLS on port 9098, from an in-VPC client; the sibling check kafka__lambda.msk-lambda-esm-filter-criteria-... fails the same way and is already owned by 20261210T220840Z-kafka-lambda-both-msk-event-source-mapping-delivery.md.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite against the built emulator.
2. Create an MSK Serverless cluster and a 3-partition topic; create a sink Lambda function that writes each received Kafka record to DynamoDB, and create an event source mapping from the cluster/topic to that function with a batch size of 10.
3. Wait for the mapping to report State Enabled, produce 30 keyed records (round-robined across the 3 partitions, each with two binary 'trace' headers) from an in-VPC client over SASL/IAM:9098, and wait for them in the sink — observe nothing arrives and the check is killed at 60.0s.
4. The remainder of the contract never runs: call UpdateEventSourceMapping(UUID, Enabled=false), wait for State Disabled and for the poller to leave its consumer group, produce 10 more records, verify the sink still holds only the first 30 and the group's committed offsets are unchanged, then call UpdateEventSourceMapping(UUID, Enabled=true) and verify exactly the 10 missed records are delivered byte-for-byte from the committed offset.
