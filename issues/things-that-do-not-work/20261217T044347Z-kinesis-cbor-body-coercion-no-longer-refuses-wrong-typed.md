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
Issue-Key: kinesis|GetShardIterator|4xx->4xx|$.Message
Issue-Key: kinesis|GetShardIterator|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 30130524703634cb56c1992e655db1ce8d01cd00

# CBOR body coercion no longer refuses wrong-typed blob and timestamp members, so bad values are stored and served

> _Note: this issue was identified against the code base at commit `30130524703634cb56c1992e655db1ce8d01cd00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRecord

## Description
This issue bundles 4 net-new root causes in the Kinesis awsJson1_1/CBOR request deserializer's type-coercion path. AWS refuses a scalar whose JSON/CBOR kind does not match the modelled member type with HTTP 400 SerializationException BEFORE the operation runs; the emulator either accepts the request outright (causes 1, 3), serves the resulting bad value back on a later read (cause 2), or refuses with the wrong error code and an internal parser message (cause 4). SerializationException is a protocol-level error and is not in any operation's modelled error list, so its exact text is recorded behavior only; the HTTP status and the error code, however, are plain in the recordings.

Cause 1 of 4: PutRecord accepts a non-blob scalar for the blob member Data.
  AWS:      Smithy (model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): PutRecord.Data targets the blob shape Data (required). The recorded response is HTTP 400 with __type "SerializationException" and Message "'<offending-value>' can not be converted to a ByteBuffer" — fixed text "' can not be converted to a ByteBuffer" with the single-quoted scalar the client sent for Data as the only variable part (in the recording the string notbytes, which is this run's request value and not part of the requirement).
  Emulator: HTTP 200. The request is accepted, no __type and no Message are emitted at all, and the record is written.
  Why:      a client sending a malformed Data member is told its write succeeded. The record is accepted into the stream with a value that is not a blob, so the error surfaces (if at all) only to a downstream consumer, and a producer's retry/validation logic never fires. This is a regression in kind from a message-only divergence: the refusal itself is now absent.
  Fix:      the request deserializer / body-coercion layer of the Kinesis AWS-JSON(+CBOR) front door — the scalar-to-blob coercion must raise SerializationException instead of passing the value through to PutRecord's handler.
  Traces:   kinesis-cbor-error-encoding-and-serialization-exception#task#4.

Cause 2 of 4: the record accepted by cause 1 is then served by GetRecords, so the bad value is persisted in stream state.
  AWS:      because the PutRecord above is refused, the shard holds no such record and GetRecords returns Records = [] for that iterator.
  Emulator: GetRecords returns one Record carrying the un-coerced value in Data (alongside a SequenceNumber, ApproximateArrivalTimestamp and PartitionKey — those three are per-run values and not the divergence).
  Why:      the deserializer defect has become a state defect: every consumer of the stream now reads a record AWS would never have admitted, so a differential test of the consumer side diverges even for code paths that never sent the bad request.
  Fix:      follows from cause 1 (refuse before the write); listed separately because it is a distinct replay step on a distinct operation and must be re-run to confirm the state is clean.
  Traces:   kinesis-cbor-error-encoding-and-serialization-exception#task#8.

Cause 3 of 4: GetShardIterator accepts an integer where the timestamp member Timestamp is modelled.
  AWS:      Smithy: GetShardIterator.Timestamp targets the timestamp shape Timestamp. The recorded response is HTTP 400, __type "SerializationException", Message "class java.lang.Long can not be converted to a Timestamp" — fixed text "class " + <runtime class of the value the client sent> + " can not be converted to a Timestamp". For this coercion class AWS names the runtime CLASS of the supplied value (java.lang.Long for an integer), not the value itself.
  Emulator: HTTP 200 — the iterator is issued, with no __type and no Message.
  Why:      an AT_TIMESTAMP read whose timestamp the client encoded as a bare integer is silently honoured, so the client never learns its encoding is wrong and its reads diverge against real AWS; the emulator also admits an iterator AWS would not have minted.
  Fix:      the same coercion layer — the integer-to-timestamp case must refuse, not coerce.
  Traces:   kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record#task#4.

Cause 4 of 4: GetShardIterator refuses a STRING for the same timestamp member, but with the wrong error code and an internal parser message.
  AWS:      HTTP 400, __type "SerializationException", Message "class java.lang.String can not be converted to a Timestamp" — the same template as cause 3 with the string runtime class.
  Emulator: HTTP 400 (status correct) but __type "ValidationException" and Message "invalid input: unexpected type string at position 113: expected tag" — a CBOR-parser diagnostic that names a byte offset in the request body.
  Why:      ValidationException is an operation-level modelled error meaning the request's VALUES were rejected; SerializationException is a protocol-level error meaning the body could not be read. A client that catches ValidationException to re-validate its parameters will re-send the same malformed encoding, and the "position 113" offset is an artefact of the emulator's parser that tells the caller nothing about which member was wrong.
  Fix:      the same coercion layer — the string-to-timestamp failure must be reported as SerializationException with the runtime-class template, not leaked as the raw CBOR decoder error under a ValidationException envelope.
  Traces:   kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record#task#5.

Relation to open issues: 20261208T182914Z-kinesis-2-net-new-causes-serializationexception-coercion-messages.md is the open wire issue for this coercion layer, and it OWNS the DescribeStreamSummary step (task#5 of kinesis-cbor-error-encoding-and-serialization-exception), which the replay reports as owned and which is therefore excluded here. It does NOT own any of the four causes above: its PutRecord binding describes a 400-with-the-wrong-message, whereas PutRecord now answers 200 with no refusal at all (a different divergence key, status=400->200), and it says nothing about GetRecords or the timestamp member of GetShardIterator. None of these four clusters is reported as owned by it.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 937 passed, 124 mismatched, 88.3%).

Cause 1 — kinesis-cbor-error-encoding-and-serialization-exception#task#4, operation PutRecord, verdict mismatch, divergence key service=kinesis|PutRecord|status=400->200|keys=$.Message,$.__type,status:
  status    expected 400, got 200
  $.__type  expected 'SerializationException', got None (absent)
  $.Message expected "'notbytes' can not be converted to a ByteBuffer", got None (absent)

Cause 2 — kinesis-cbor-error-encoding-and-serialization-exception#task#8, operation GetRecords, expected_status 200 / actual_status 200, key service=kinesis|GetRecords|status=200->200|keys=$.Records[0]:
  $.Records[0] expected None (no record), got {'SequenceNumber': '491797481957985000000000000000000', 'ApproximateArrivalTimestamp': 1797481958.51, 'Data': 'notbytes', 'PartitionKey': 'pk-1'}
  (the sequence number and timestamp are per-run; the divergence is that a record exists at all and that its Data is the un-coerced scalar.)

Cause 3 — kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record#task#4, operation GetShardIterator, key service=kinesis|GetShardIterator|status=400->200|keys=$.Message,$.__type,status:
  status    expected 400, got 200
  $.__type  expected 'SerializationException', got None
  $.Message expected 'class java.lang.Long can not be converted to a Timestamp', got None

Cause 4 — kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record#task#5, operation GetShardIterator, expected_status 400 / actual_status 400, key service=kinesis|GetShardIterator|status=400->400|keys=$.Message,$.__type:
  $.__type  expected 'SerializationException', got 'ValidationException'
  $.Message expected 'class java.lang.String can not be converted to a Timestamp', got 'invalid input: unexpected type string at position 113: expected tag'

Model evidence: smithy_query query=operation operation=GetShardIterator (model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json) — Timestamp targets the timestamp shape Timestamp; the operation's modelled errors are AccessDenied, DryRunOperation, InternalFailure, InvalidArgument, ProvisionedThroughputExceeded and ResourceNotFound, i.e. neither SerializationException (protocol-level, hence recorded behavior only) nor ValidationException is modelled on it — so the ValidationException the emulator serves in cause 4 is not even in the operation's error set. PutRecord.Data targets the blob shape Data (required).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: against the Kinesis AWS-JSON/CBOR front door, send PutRecord with a non-blob scalar (e.g. the string "notbytes") in Data. Expect HTTP 400 __type 'SerializationException' with Message "'notbytes' can not be converted to a ByteBuffer"; observe HTTP 200 and an accepted record.
3. Cause 2: GetShardIterator (TRIM_HORIZON) on that shard and GetRecords. Expect Records = []; observe one record whose Data is the un-coerced scalar.
4. Cause 3: send GetShardIterator with ShardIteratorType AT_TIMESTAMP and Timestamp encoded as a bare integer. Expect 400 'SerializationException' / 'class java.lang.Long can not be converted to a Timestamp'; observe HTTP 200 with an iterator.
5. Cause 4: send the same with Timestamp encoded as a string. Expect 400 'SerializationException' / 'class java.lang.String can not be converted to a Timestamp'; observe 400 'ValidationException' / 'invalid input: unexpected type string at position 113: expected tag'.
6. Equivalently replay fixtures kinesis-cbor-error-encoding-and-serialization-exception (task#4, task#8) and kinesis-cbor-integer-timestamp-refused-json-at-timestamp-reads-record (task#4, task#5).
