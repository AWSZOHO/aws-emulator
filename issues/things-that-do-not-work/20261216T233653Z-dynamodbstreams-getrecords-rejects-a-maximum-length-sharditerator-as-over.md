Issue-Source: trace-sweep-divergence
Issue-Trace: dynamodbstreams-get-records-shard-iterator-length-edge
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: dynamodbstreams-get-records-shard-iterator-length-edge
Issue-Shape-Id: com.amazonaws.dynamodbstreams#DynamoDBStreams_20120810
Issue-Key: dynamodbstreams|GetRecords|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.dynamodbstreams#DynamoDBStreams_20120810
Issue-Trace-Services: com.amazonaws.dynamodbstreams#DynamoDBStreams_20120810
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# GetRecords rejects a maximum-length ShardIterator as over-limit instead of Invalid ShardIterator

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRecords

## Description
Cause 1 of 1 - GetRecords applies the ShardIterator @length upper bound exclusively, so an iterator string that is exactly at the modelled maximum is refused as a constraint violation instead of being parsed and reported as an unresolvable iterator.

AWS: Smithy: GetRecords.ShardIterator is required and targets ShardIterator with @length min 1, max 2048; the bound is inclusive, so a 2048-character value satisfies the constraint and reaches the handler, which then fails to resolve it. The recording for this edge case shows HTTP 400 with message "Invalid ShardIterator" (modelled client errors for GetRecords: ExpiredIteratorException, LimitExceededException, ResourceNotFoundException, TrimmedDataAccessException, InternalServerError - all 400 except the 500 server error). The message "Invalid ShardIterator" is entirely fixed text: it has no variable parts drawn from the request or from state. AWS reserves the constraint-violation template ("1 validation error detected: Value at 'shardIterator' failed to satisfy constraint: Member must have length less than or equal to 2048" - fixed text apart from the member name 'shardIterator' and the limit 2048, both taken from the model) for values that actually exceed 2048 characters.

Emulator: for the same request it answers HTTP 400 (status matches) but with the message "1 validation error detected: Value at 'shardIterator' failed to satisfy constraint: Member must have length less than or equal to 2048" - i.e. it treats length == max as a violation, short-circuiting before iterator resolution.

Why: a client that distinguishes a malformed/expired iterator (re-acquire a shard iterator via GetShardIterator and resume) from a client-side request-shaping bug (a value it must truncate before retrying) branches on the error message, because both arrive as 400. Against the emulator every maximum-length iterator - which is exactly what a long, legitimately encoded iterator looks like - is reported as a request-shaping bug, so the consumer aborts the shard instead of re-acquiring the iterator. It also means the emulator's accepted length range for ShardIterator is one character narrower than AWS's, so iterators AWS accepts are rejected outright.

Fix: GetRecords' input validation for ShardIterator in the dynamodbstreams GetRecords handler - make the @length max comparison inclusive (reject only length > 2048) and let a well-sized but unresolvable iterator fall through to the handler's "Invalid ShardIterator" 400 path.

Traces: dynamodbstreams-get-records-shard-iterator-length-edge#task#1.

Note: two dynamodbstreams issues are already open - "DescribeStream projection omits KeySchema __type and never emits LastEvaluatedShardId" and the dynamodbstreams read-authorization issue. Neither covers GetRecords ShardIterator length validation; this cause is net-new.

## Evidence
Fixture dynamodbstreams-get-records-shard-iterator-length-edge, step task#1, operation GetRecords, expected status 400, actual status 400.
Divergence key: service=dynamodbstreams|GetRecords|status=400->400|keys=$.message
Detail: $.message: value_mismatch (expected 'Invalid ShardIterator', got "1 validation error detected: Value at 'shardIterator' failed to satisfy constraint: Member must have length less than or equal to 2048").
Expected message (all fixed text): Invalid ShardIterator
Actual message: the generic constraint-violation template, whose only variable parts are the member name 'shardIterator' and the limit 2048 - served for a value that does NOT exceed that limit.
Smithy: GetRecordsInput.ShardIterator -> ShardIterator, required, @length {min: 1, max: 2048} (inclusive); GetRecordsOutput.NextShardIterator carries the same bound.

## Steps to Reproduce
1. Replay the wire corpus (trace set simparity-wire-aws-v1) against the emulator.
2. Replay fixture dynamodbstreams-get-records-shard-iterator-length-edge, step task#1: GetRecords with a ShardIterator string whose length is exactly the modelled maximum (2048 characters) and which does not correspond to any live iterator.
3. Observe HTTP 400 with message "1 validation error detected: Value at 'shardIterator' failed to satisfy constraint: Member must have length less than or equal to 2048"; AWS returns HTTP 400 with message "Invalid ShardIterator".
4. Confirm the bound is off by one by also sending a 2048-character iterator that IS valid - the emulator rejects it as over-limit where AWS serves records.
