Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kinesis.subscribe-to-shard-with-shard-id-from-another-stream-rejected
Issue-Shape-Id: com.amazonaws.kinesis#Kinesis_20131202
Issue-Key: kinesis.subscribe-to-shard-with-shard-id-from-another-stream-rejected|run#31|AssertionError|assert error.get("Message") == want, f"expected message {want!r}, got {error.get('Message')!r}"
Issue-Finder-Service: com.amazonaws.kinesis#Kinesis_20131202
Issue-Trace-Services: com.amazonaws.kinesis#Kinesis_20131202
Issue-Commit: e73b465feab967013af5b77506cedb3822d73865

# kinesis: SubscribeToShard's unknown-shard refusal now words a canonical-form foreign shard id with the "Could not find shard" sentence instead of AWS's "Shard <id> in stream <name> under account <acct> does not exist"

> _Note: this issue was identified against the code base at commit `e73b465feab967013af5b77506cedb3822d73865`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SubscribeToShard

## Description
One net-new root cause, grounded in the single failing check listed under the `kinesis` heading that is not marked owned by an open issue.

Cause 1 of 1: SubscribeToShard words its unknown-shard ResourceNotFoundException with the "Could not find shard ..." sentence for every unknown ShardId, including a ShardId in Kinesis's canonical `shardId-%012d` form that exists only in another stream of the same account and region, where AWS answers the subject-first "Shard ... does not exist" sentence.
  AWS: Smithy (service com.amazonaws.kinesis#Kinesis_20131202): SubscribeToShard input { ConsumerARN (required), ShardId (required, @length 1..128, pattern ^[a-zA-Z0-9_.-]+$), StartingPosition (required) }; modeled errors include ResourceNotFoundException (client error, HTTP 400, doc "The requested resource could not be found. The stream might not be specified correctly."). The model does not state message text, so for the text this is recorded behavior only: when ConsumerARN names an ACTIVE consumer of stream A and ShardId is a well-formed, canonical shard id (`shardId-000000000001`) that is a shard of a different stream B and not of A, AWS answers HTTP 400 ResourceNotFoundException with the message `Shard <ShardId> in stream <streamName> under account <accountId> does not exist`. Fixed text of that template: `Shard `, ` in stream `, ` under account `, ` does not exist` — subject-first, and with NO terminating period. Variable parts, taken from the request and the emulator's state: ShardId from the request, the stream name resolved from the request's ConsumerARN (the consumer's OWN stream, not the stream the shard really belongs to), and the caller's account id from the emulator's identity state. The refusal must also leave the consumer untouched (still ACTIVE, same ConsumerARN).
  Emulator: status 400 and error code ResourceNotFoundException are right, but the message is `Could not find shard <ShardId> in stream <streamName> under account <accountId>.` — the other wording of this class: leading `Could not find shard `, no `does not exist` tail, and a terminating period AWS does not emit here. The handler's own module doc (services/service-com-amazonaws-kinesis-kinesis-20131202/src/ops/subscribe_to_shard.rs, Errors section) states this choice deliberately: the pre-flight unknown-shard refusal is routed through `crate::state::could_not_find_shard_message` while only the in-band event-stream member uses `crate::state::shard_not_found_message`. That split is the defect: it applies one sentence to every unknown-ShardId class.
  NOTE for the fixer — this collides with open issue 20261215T095035Z-kinesis-subscribetoshard-s-unknown-shard-resourcenotfoundexception-reuses-the.md, which is grounded in a recording where ShardId was an arbitrary 128-character string naming no shard anywhere and AWS answered `Could not find shard ... .`. Both recordings are AWS. Hypothesis: AWS words this class by input shape — a ShardId that is a syntactically parseable Kinesis shard id (canonical `shardId-%012d`) which the resolved stream does not hold yields the subject-first `Shard ... does not exist` sentence, while a ShardId that is not a shard id at all yields `Could not find shard ... .`. A single shared helper cannot satisfy both; the handler must choose per input class, so fixing this one by reverting the other issue's fix will simply swap which check fails.
  Why: the message is part of the contract for an error class. A client, SDK wrapper or operator tool that matches AWS's `Shard ... does not exist` text to tell "this shard id is not in my consumer's stream" from the other refusals SubscribeToShard raises does not recognise the refusal, and a consumer bootstrapping enhanced fan-out across several streams cannot classify a cross-stream shard-id mistake from the response text as it can against AWS. The divergence is in the fixed text, not in a per-run value.
  Fix: the SubscribeToShard handler's unknown-shard refusal path (the branch that resolves the request's ShardId against the shard map of the stream behind ConsumerARN) and the message helpers it calls in the service's state module — it must select the per-input-class sentence rather than applying one helper to all unknown-ShardId cases, filling ShardId from the request, the stream name from the consumer's own stream and the account id from the emulator's identity state.
  Traces: kinesis.subscribe-to-shard-with-shard-id-from-another-stream-rejected. Emulator source: services/service-com-amazonaws-kinesis-kinesis-20131202/src/ops/subscribe_to_shard.rs (Errors doc at lines 133-140 names both helpers and the routing).

## Evidence
Check kinesis.subscribe-to-shard-with-shard-id-from-another-stream-rejected, verdict mismatch.
Assertion: `assert error.get("Message") == want` where `want = f"Shard {foreign_shard['ShardId']} in stream {own} under account {ctx.account} does not exist"`.
AssertionError: expected message 'Shard shardId-000000000001 in stream <own-stream> under account <account> does not exist', got 'Could not find shard shardId-000000000001 in stream <own-stream> under account <account>.'
(The shard id, stream name and account id in that line are per-run values filling the template; the requirement is the template — fixed text `Shard `/` in stream `/` under account `/` does not exist`, no trailing period, with the three values taken from the request and the emulator's identity/state. The HTTP status 400 and the error code ResourceNotFoundException already agree; only the message's fixed text diverges. The check's earlier assertion that the error Code is ResourceNotFoundException passed, and the consumer-untouched assertions were never reached.)

## Steps to Reproduce
1. CreateStream two PROVISIONED streams A (`own`) and B (`other`) with ShardCount=1 each and wait for both to be ACTIVE with addressable shards.
2. ListShards on B and note its shard id (`shardId-000000000001`); ListShards on A so you can see A's own shard ids.
3. RegisterStreamConsumer against A's StreamARN and wait for the consumer to be ACTIVE. Confirm SubscribeToShard(ConsumerARN=<consumer>, ShardId=<A's own shard>, StartingPosition={'Type':'TRIM_HORIZON'}) is accepted.
4. Call SubscribeToShard(ConsumerARN=<the same consumer on A>, ShardId=<B's shard id>, StartingPosition={'Type':'TRIM_HORIZON'}).
5. Observe HTTP 400 ResourceNotFoundException whose message is `Could not find shard <shardId> in stream <A> under account <account>.` where AWS answers `Shard <shardId> in stream <A> under account <account> does not exist` (no trailing period).
6. Replay: kinesis.subscribe-to-shard-with-shard-id-from-another-stream-rejected.
