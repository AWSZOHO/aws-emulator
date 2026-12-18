Issue-Source: trace-sweep-divergence
Issue-Trace: subscribe-to-shard-shard-id-length-bounds
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: subscribe-to-shard-shard-id-length-bounds
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis|SubscribeToShard|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: d2307d4834e78e22fa5a429cacadd8ee26ec6093

# kinesis: SubscribeToShard's unknown-shard ResourceNotFoundException reuses the GetShardIterator wording instead of AWS's "Could not find shard" sentence

> _Note: this issue was identified against the code base at commit `d2307d4834e78e22fa5a429cacadd8ee26ec6093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubscribeToShard

## Description
One net-new root cause in the kinesis emulator, grounded in the single net-new wire divergence of this replay (the other three kinesis divergences in the report are marked OWNED by open issues 20261212T035225Z-kinesis-createchannel-never-checks-that-serviceexecutionrolearn-is-assumable.md and 20261208T182914Z-kinesis-2-net-new-causes-serializationexception-coercion-messages.md and are not restated here).

=== Cause 1 of 1: SubscribeToShard words its unknown-shard refusal with the shared shard-iterator sentence, not the sentence AWS uses for this operation ===
AWS: Smithy: SubscribeToShard input { ConsumerARN required, ShardId required (@length 1..128, pattern ^[a-zA-Z0-9_.-]+$) , StartingPosition required }, errors include ResourceNotFoundException (HTTP 400) — "The requested resource could not be found. The stream might not be specified correctly." The model does not state the message text, so for the text this is recorded behavior only: when the ShardId is syntactically valid (here a 128-character name, the maximum the @length bound allows) but names no shard of the consumer's stream, AWS answers HTTP 400 with __type 'ResourceNotFoundException' and the message "Could not find shard <shardId> in stream <streamName> under account <accountId>." The fixed text of that template is "Could not find shard ", " in stream ", " under account " and the terminating period; the variable parts are the ShardId taken from the request, the stream name resolved from the request's ConsumerARN, and the account id of the caller taken from the emulator's own identity state. Kinesis words this class per operation — the "Shard <id> in stream <name> under account <acct> does not exist" phrasing belongs to the shard-iterator/record-reading path, not to SubscribeToShard.
Emulator: the status (400) and the error code (ResourceNotFoundException) are right, but the message is the other operation's sentence: 'Shard <shardId> in stream <streamName> under account <accountId> does not exist' — the subject-first phrasing, no leading "Could not find shard", and no terminating period. The replay reports only $.message diverging for this step. The handler builds the refusal from the service-wide helper crate::state::shard_not_found_message(&input.shard_id, stream_arn_of_consumer(&input.consumer_arn)), i.e. the one sentence the crate words this class with everywhere, and the handler's own docs state that reuse as intentional ("A ShardId the consumer's stream does not hold is worded at the SHARD ([crate::state::shard_not_found_message]), the same sentence the in-band member of the event stream carries").
Why: the error message is part of the API contract for an error class. Clients, SDK retry/branching wrappers and test suites that match the refusal text — or surface it to operators — see a sentence AWS never produces for SubscribeToShard, so a matcher keyed on AWS's "Could not find shard ..." wording silently fails to classify the refusal, and a consumer bootstrapping enhanced fan-out cannot distinguish "this shard id is unknown to the consumer's stream" from the shard-iterator-path error by its text as it can in AWS. The same wording is also emitted as the in-band ResourceNotFoundException member of the event stream when the shard disappears under a live subscription, so the divergence is not confined to the pre-flight refusal.
Fix: the SubscribeToShard handler's unknown-shard refusal and its in-band ResourceNotFoundException event must carry this operation's own sentence rather than the shared shard-iterator helper's — give the operation its own message template (or parameterise the shared helper by caller) filling ShardId from the request, the stream name from the ConsumerARN and the account id from the emulator's identity state.
Traces: subscribe-to-shard-shard-id-length-bounds#task#6.

## Evidence
Cause 1 — fixture subscribe-to-shard-shard-id-length-bounds, step task#6, operation SubscribeToShard, verdict mismatch.
  Expected status 400, actual status 400 (status and __type = ResourceNotFoundException agree).
  $.message value_mismatch:
    expected: 'Could not find shard <128-char shardId> in stream <streamName> under account <accountId>.'
    actual:   'Shard <128-char shardId> in stream <streamName> under account <accountId> does not exist'
  (The concrete shard id, stream name and account id in the recording are per-run values that fill the template; the requirement is the template — fixed text "Could not find shard "/" in stream "/" under account " plus the trailing period, with the three values taken from the request and the emulator's identity state.)
  Divergence key: service=kinesis|SubscribeToShard|status=400->400|keys=$.message
  Source of the emulator text: crate::state::shard_not_found_message, called from services/service-com-amazonaws-kinesis-kinesis-20131202/src/ops/subscribe_to_shard.rs (the unknown-shard refusal and the RESOURCE_NOT_FOUND_EVENT in-band member around lines 133-137 and 1053-1068).

## Steps to Reproduce
Cause 1: CreateStream(StreamName=<name>, ShardCount=1) and wait for ACTIVE; RegisterStreamConsumer against its StreamARN and wait for the consumer to be ACTIVE. Then call SubscribeToShard(ConsumerARN=<consumer arn>, ShardId=<a syntactically valid but nonexistent shard id, e.g. 128 repetitions of 's'>, StartingPosition={'Type':'TRIM_HORIZON'}). Observe HTTP 400 with __type 'ResourceNotFoundException' and message 'Shard <shardId> in stream <streamName> under account <accountId> does not exist', where AWS answers 'Could not find shard <shardId> in stream <streamName> under account <accountId>.'
