Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range list-shards-exclusive-start-shard-id-length-bounds
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|2xx->4xx|$.Failed
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|2xx->4xx|$.Successful
Issue-Key: kinesis|UpdateDeadLetterQueueRecordsVisibility|2xx->4xx|status
Issue-Key: kinesis|ListShards|2xx->4xx|$.Shards
Issue-Key: kinesis|ListShards|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: 30130524703634cb56c1992e655db1ce8d01cd00

# Requests AWS accepts are refused with 400: ListShards start shard id and a per-entry visibility update

> _Note: this issue was identified against the code base at commit `30130524703634cb56c1992e655db1ce8d01cd00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListShards

## Description
This issue bundles 2 net-new root causes in which the emulator refuses with HTTP 400 a request AWS answers with HTTP 200. In both the whole successful response body is lost, not merely re-worded, so the divergence is a behavioral one a client cannot work around.

Cause 1 of 2: UpdateDeadLetterQueueRecordsVisibility rejects the WHOLE batch on an out-of-range visibility timeout instead of first reporting the entry's unissued receipt handle under Failed.
  AWS:      Smithy (model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json): the operation's output carries required Successful and Failed lists, and UpdateQueueRecordsVisibilityRequestEntry.VisibilityTimeoutSeconds is @range 0..43200 while ReceiptHandle is required @length 1..1024. For an entry that is BOTH unissued and at/past the upper edge of the timeout range, AWS answers HTTP 200 with Successful = [] and Failed = [{ReceiptHandle: <echoed from the request entry>, ErrorCode: "InvalidArgumentException", ErrorMessage: "The receipt handle is not valid."}] — i.e. the receipt handle is checked BEFORE the timeout range, and the result is reported per entry inside a 200, never as a request-level refusal.
  Emulator: HTTP 400 with no Successful and no Failed member at all — the entry-level report the API is shaped around is never produced, and any well-formed sibling entry in the same batch is discarded with it.
  Why:      a batching client loses every good entry it sent beside one bad entry, and never observes the per-entry Failed report; worse, it is handed a request-level error for a condition AWS reports as a successful call with a failed entry, so its error handling takes the wrong branch entirely.
  Fix:      UpdateDeadLetterQueueRecordsVisibility's entry validation — the receipt-handle lookup must run ahead of the per-entry range check, and both must populate Failed inside a 200 rather than being raised as a request-level constraint refusal.
  Traces:   kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range#task#5 (cluster of 3: also #task#6 and #task#8).
  Related:  the open behavioral issue 20261217T031006Z-kinesis-queues-7-causes-in-the-queue-dead.md records the same precedence/entry-reporting fault under its Cause 4, but it was filed from the behavioral corpus (Issue-Corpus: simparity-behavioral-aws-v1) and carries no wire fixture/step binding, so this wire cluster is not exercised by its replay pointer and the replay reports it as unowned.

Cause 2 of 2: ListShards refuses an ExclusiveStartShardId at the edges of its modelled @length range.
  AWS:      Smithy: ListShards.ExclusiveStartShardId targets ShardId with @length 1..128 and pattern ^[a-zA-Z0-9_.-]+$, and is NOT required to name an existing shard — it is an exclusive paging cursor. A value that satisfies those constraints is accepted and the call answers HTTP 200 with the Shards that sort after it; for a single-shard stream the recorded answer carries the stream's one shard, with its HashKeyRange (StartingHashKey "0", EndingHashKey "340282366920938463463374607431768211455" — the full 2^128-1 range of an unsplit shard), its SequenceNumberRange.StartingSequenceNumber (per-run, not asserted) and its ShardId.
  Emulator: HTTP 400; the Shards member is absent from the response. The replay compared only the status and the Shards member for this step, so the emulator's error code and message are not recorded here — the defect established by the recording is that the request is refused at all.
  Why:      a paginating consumer that passes a boundary-length cursor (1 or 128 characters, both inside the modelled constraint) cannot enumerate the stream's shards on the emulator although AWS serves it, so shard discovery — the entry point to every consumer — fails for inputs AWS admits.
  Fix:      ListShards' input validation / cursor handling — an ExclusiveStartShardId that satisfies ShardId's @length and @pattern must be treated as a paging cursor and the shards after it returned, not rejected.
  Traces:   list-shards-exclusive-start-shard-id-length-bounds#task#3 (cluster of 2: also #task#4).

No open issue carries either replay key.

## Evidence
Replay of trace set simparity-wire-aws-v1 (134 fixtures, 1061 steps, 937 passed, 124 mismatched, 88.3%).

Cause 1 — kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range#task#5, operation UpdateDeadLetterQueueRecordsVisibility, verdict mismatch, divergence key service=kinesis|UpdateDeadLetterQueueRecordsVisibility|status=200->400|keys=$.Failed,$.Successful,status:
  status       expected 200, got 400
  $.Failed     expected [{'ErrorCode': 'InvalidArgumentException', 'ErrorMessage': 'The receipt handle is not valid.', 'ReceiptHandle': 'unissued-handle-upper'}], got None
  $.Successful expected [], got None
  cluster also covers #task#6 and #task#8 ('unissued-handle-upper' is this recording's request value; the requirement is the 200 envelope with the handle echoed and the fixed code/message).

Cause 2 — list-shards-exclusive-start-shard-id-length-bounds#task#3, operation ListShards, verdict mismatch, key service=kinesis|ListShards|status=200->400|keys=$.Shards,status:
  status   expected 200, got 400
  $.Shards expected [{'HashKeyRange': {'EndingHashKey': '340282366920938463463374607431768211455', 'StartingHashKey': '0'}, 'SequenceNumberRange': {'StartingSequenceNumber': '<shaped-not-asserted>'}, 'ShardId': 'shardId-000000000000'}], got None
  cluster also covers #task#4.

Model evidence: smithy_query query=operation operation=ListShards,UpdateQueueRecordsVisibility (model_path services/service-com-amazonaws-kinesis-kinesis-20131202/smithy-model/com-amazonaws-kinesis-kinesis-20131202.json) — ListShards.ExclusiveStartShardId targets ShardId @length 1..128 pattern ^[a-zA-Z0-9_.-]+$ and is optional, output Shards is an optional ShardList; UpdateQueueRecordsVisibility output has required Successful and Failed lists. query=shape shape=UpdateQueueRecordsVisibilityRequestEntry — ReceiptHandle required @length 1..1024, VisibilityTimeoutSeconds required @range 0..43200. query=shape shape=AcknowledgeQueueRecordsErrorEntry — ErrorCode doc "One of ResourceNotFoundException, InvalidArgumentException, ThrottlingException, or InternalFailureException", confirming InvalidArgumentException as the modelled per-entry code.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: create a stream and a dead-letter-configured queue on it; call UpdateDeadLetterQueueRecordsVisibility with one entry whose ReceiptHandle the queue never issued and whose VisibilityTimeoutSeconds sits at/past the upper edge of the 0..43200 range. Expect HTTP 200 with Successful = [] and Failed = [{ReceiptHandle: <that handle>, ErrorCode: 'InvalidArgumentException', ErrorMessage: 'The receipt handle is not valid.'}]; observe HTTP 400 with neither member present.
3. Cause 2: create a single-shard stream, wait ACTIVE, then call ListShards with an ExclusiveStartShardId at the boundary of ShardId's @length (1 character, and 128 characters) that still matches ^[a-zA-Z0-9_.-]+$ and sorts before the stream's shard id. Expect HTTP 200 with the stream's shard in Shards; observe HTTP 400 with no Shards.
4. Equivalently replay fixtures kinesis-dead-letter-visibility-update-checks-the-receipt-handle-before-the-timeout-range (task#5) and list-shards-exclusive-start-shard-id-length-bounds (task#3).
