Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-cbor-error-encoding-and-serialization-exception
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-cbor-error-encoding-and-serialization-exception kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|PutRecord|4xx->2xx|$.Message
Issue-Key: kinesis|PutRecord|4xx->2xx|$.__type
Issue-Key: kinesis|PutRecord|4xx->2xx|status
Issue-Key: kinesis|GetRecords|2xx->2xx|$.Records[*]
Issue-Key: kinesis|GetShardIterator|4xx->2xx|$.Message
Issue-Key: kinesis|GetShardIterator|4xx->2xx|$.__type
Issue-Key: kinesis|GetShardIterator|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: b92067ee075cc63ddbf693c2e4e1676a8374db91

# kinesis malformed request-body scalars accepted instead of SerializationException refusal

> _Note: this issue was identified against the code base at commit `b92067ee075cc63ddbf693c2e4e1676a8374db91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRecord

## Description
Kinesis (awsJson1_1, CBOR encoding) must refuse a request whose body carries a scalar that cannot be deserialized into the modelled member type, answering HTTP 400 with __type SerializationException before the operation is ever dispatched. The emulator instead coerces the scalar, answers 200, and — for PutRecord — commits the undecodable value to stream state where a later read returns it. This bundle carries 3 net-new causes that share that one fault: the request deserializer is permissive where AWS is strict.

Cause 1 of 3 — PutRecord accepts a Data blob value that is not a byte string (fixture kinesis-cbor-error-encoding-and-serialization-exception, step task#4).
AWS: Smithy: PutRecord.Data targets blob `Data`, @required, @length min 0 max 10485760; service protocol awsJson1_1 with the CBOR content-type variant. A Data member supplied as a text scalar cannot be decoded into the blob, so AWS rejects the whole request with HTTP 400 and body __type = "SerializationException", Message = "'<value>' can not be converted to a ByteBuffer". The fixed text of that message is " can not be converted to a ByteBuffer"; the single variable part is the rejected scalar, quoted from the request's Data member. SerializationException is not in PutRecord's modelled error list (the model lists AccessDeniedException, InvalidArgumentException, ResourceNotFoundException, the KMS* errors, ProvisionedThroughputExceededException, DryRunOperationException, InternalFailureException) — recorded behavior only for the error shape, because it is a protocol framing failure raised ahead of operation dispatch.
Emulator: HTTP 200 with an ordinary PutRecordOutput (ShardId + SequenceNumber); no __type and no Message. The malformed value is accepted and written to the shard.
Why: a client that sends a wrongly encoded or undecodable blob is told its write succeeded and is handed a sequence number. Corrupt payloads enter the stream instead of being refused at the edge, and the SDK's SerializationException path — which is what tells the caller to re-encode rather than retry — is never reached.
Fix: the request deserializer for the awsJson1_1/CBOR request body (blob member decoding), ahead of the PutRecord handler; it must fail the entire request rather than coerce a non-byte-string scalar into a blob.
Traces: kinesis-cbor-error-encoding-and-serialization-exception#task#4.

Cause 2 of 3 — GetRecords returns the record that the malformed PutRecord should never have created (fixture kinesis-cbor-error-encoding-and-serialization-exception, step task#8).
AWS: Smithy: GetRecords.Records targets RecordList, @required. Because AWS refused the PutRecord in Cause 1, nothing was appended to the shard, so a read at the iterator covering that position returns Records as an empty list. Recorded response: HTTP 200 with no Records[0] present.
Emulator: HTTP 200 with Records[0] present, carrying the undecodable Data value back verbatim, alongside a generated SequenceNumber and ApproximateArrivalTimestamp. (Those two are per-run values and are not themselves a requirement; the requirement is that the element is absent.)
Why: stream state diverges from AWS from this point on. A consumer sees a record AWS never accepted, so record counts, sequence-number progression and checkpoint positions all drift, and any consumer that trusts Data to be decodable bytes fails on read instead of the producer failing on write.
Fix: follows from Cause 1 — nothing may be appended for a request that should have been refused; the fix belongs in the same request deserializer plus the PutRecord stream-state write it guards, not in the GetRecords serializer.
Traces: kinesis-cbor-error-encoding-and-serialization-exception#task#8.

Cause 3 of 3 — GetShardIterator accepts an integer where a Timestamp is modelled (fixture kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record, step task#4).
AWS: Smithy: GetShardIterator.Timestamp targets the timestamp shape `Timestamp`; ShardIteratorType is @required. Under the CBOR encoding a bare integer is not a timestamp value, so AWS refuses with HTTP 400 and body __type = "SerializationException", Message = "class java.lang.Long can not be converted to a Timestamp". That message is entirely fixed text for this error class — it names the offending wire type and the target type and interpolates nothing from the request or from state. SerializationException is likewise unmodelled for GetShardIterator (recorded behavior only). The same AT_TIMESTAMP request expressed in the JSON encoding IS accepted and reads the record, which the fixture's remaining steps assert and which the emulator gets right — the divergence is specific to the strictness of timestamp decoding.
Emulator: HTTP 200 with a ShardIterator; the integer is coerced into a timestamp and an iterator is issued.
Why: a client that encodes Timestamp wrongly receives a usable iterator that silently begins at a position it never asked for, so it reads from the wrong point in the stream instead of getting the 400 that tells it to fix its encoding.
Fix: the request deserializer for the awsJson1_1/CBOR request body (timestamp member decoding) on the GetShardIterator path, before the handler runs.
Traces: kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record#task#4.

Relation to open issues: 20261022T141000Z-vendor-cbor-serializer-reemits-member-key-in-a-list-of-scalars.md concerns the CBOR SERIALIZER emitting a spurious member key on the response path; these three causes are request-path DESERIALIZER strictness gaps and are not covered by it. The replay report marks all 35 other kinesis clusters in this sweep as owned by existing open issues; these 3 were reported unowned.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 967 passed, score 91.1%).

Cause 1 — PutRecord, kinesis-cbor-error-encoding-and-serialization-exception#task#4:
  expected status 400, actual 200
  $.__type: expected 'SerializationException', got None
  $.Message: expected "'notbytes' can not be converted to a ByteBuffer", got None
  ('notbytes' is the Data scalar from that recording — the fixed text is " can not be converted to a ByteBuffer" and the quoted value comes from the request.)

Cause 2 — GetRecords, kinesis-cbor-error-encoding-and-serialization-exception#task#8:
  status 200 on both sides
  $.Records[0]: extra — expected None, got {'SequenceNumber': '491797722193023000000000000000000', 'ApproximateArrivalTimestamp': 1797722193.546, 'Data': 'notbytes', 'PartitionKey': 'pk-1'}
  (SequenceNumber and ApproximateArrivalTimestamp are per-run values; the requirement is that Records is empty.)

Cause 3 — GetShardIterator, kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record#task#4:
  expected status 400, actual 200
  $.__type: expected 'SerializationException', got None
  $.Message: expected 'class java.lang.Long can not be converted to a Timestamp', got None
  (This message has no variable parts.)

Model citations: Kinesis 2013-12-02, protocol awsJson1_1, sigv4Name kinesis. PutRecord.Data = blob Data, @required, @length 0..10485760. GetShardIterator.Timestamp = timestamp Timestamp; ShardIteratorType @required. GetRecords.Records = RecordList, @required. SerializationException appears in none of the three operations' modelled error lists — it is a protocol-level framing error, so its status/code/message are taken from the recorded responses.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. replay_wire_corpus() against trace set simparity-wire-aws-v1.
3. Cause 1: replay fixture kinesis-cbor-error-encoding-and-serialization-exception and stop at step task#4 — a PutRecord whose Data member is a text scalar that is not a decodable byte string. AWS answers 400 / SerializationException / "'<value>' can not be converted to a ByteBuffer"; the emulator answers 200 with a PutRecordOutput.
4. Cause 2: continue that same fixture to step task#8 — GetShardIterator + GetRecords over the shard that received the step-4 write. AWS returns Records: []; the emulator returns one Record echoing the undecodable Data.
5. Cause 3: replay fixture kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record and stop at step task#4 — GetShardIterator with ShardIteratorType AT_TIMESTAMP and Timestamp encoded as a bare integer. AWS answers 400 / SerializationException / "class java.lang.Long can not be converted to a Timestamp"; the emulator answers 200 with a ShardIterator.
6. Confirming a fix: re-replay kinesis-cbor-error-encoding-and-serialization-exception#task#4 and #task#8 and kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record#task#4 — all three must pass before this issue is closed.
