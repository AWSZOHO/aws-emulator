Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dynamodbstreams.at-timestamp-iterator-without-timestamp-rejected dynamodbstreams.sequence-number-with-positional-iterator-type-rejected
Issue-Shape-Id: com.amazonaws.dynamodbstreams#DynamoDBStreams_20120810
Issue-Key: dynamodbstreams.at-timestamp-iterator-without-timestamp-rejected|run#18|AssertionError|assert got == ("ValidationException", _MISSING_TIMESTAMP), (
Issue-Key: dynamodbstreams.sequence-number-with-positional-iterator-type-rejected|_refusal#18|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {sorted(result)!r}")
Issue-Finder-Service: com.amazonaws.dynamodbstreams#DynamoDBStreams_20120810
Issue-Trace-Services: com.amazonaws.dynamodbstreams#DynamoDBStreams_20120810
Issue-Commit: 9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9

# dynamodbstreams GetShardIterator: 2 net-new causes — the missing-Timestamp refusal is emulator-worded, and a SequenceNumber passed with a positional iterator type is accepted instead of refused

> _Note: this issue was identified against the code base at commit `9bf3dc849cc1c9b40d4a96992c2275b7f1561ed9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetShardIterator

## Description
THIS BUNDLE CONTAINS 2 CAUSES.

Two independent GetShardIterator input-validation defects in the dynamodbstreams service, bundled only because they share the service token `dynamodbstreams`. Each must be closed on its own. No open issue carries either replay key: the dynamodbstreams issues on file are 20261029T172902Z (DescribeStream projection) and 20261216T233653Z (GetRecords ShardIterator length refusal), and neither touches GetShardIterator's ShardIteratorType/SequenceNumber/Timestamp cross-member validation.

Cause 1 of 2: GetShardIterator with ShardIteratorType AT_TIMESTAMP and no Timestamp is refused with the emulator's own message instead of AWS's.
AWS: Smithy (dynamodbstreams-2012-08-10) — GetShardIteratorInput {StreamArn @required, ShardId @required, ShardIteratorType @required (enum AT_SEQUENCE_NUMBER | AFTER_SEQUENCE_NUMBER | TRIM_HORIZON | LATEST | AT_TIMESTAMP), SequenceNumber (optional, @length 21..40), Timestamp (optional timestamp)}; ShardIteratorType doc: "AT_TIMESTAMP - Start reading from the position denoted by a specific timestamp, provided in the parameter Timestamp". Timestamp is optional in the model because it is required only for that one type, so the cross-member rule rides on the service-common ValidationException and its wording is recorded behavior only: HTTP 400, error code `ValidationException`, message `One or more parameter values were invalid: Valid timestamp must be provided when the iterator type is AT_TIMESTAMP`. That message is entirely fixed text for this error class — the generic `One or more parameter values were invalid: ` prefix DynamoDB uses for parameter faults, followed by the clause naming the rule; it interpolates nothing from the request. The identical request with a (past) Timestamp restored is accepted on the same shard and the iterator it mints reads the shard.
Emulator: the status (400) and the error code (ValidationException) are right, but the detail clause is the emulator's own null-check sentence: `One or more parameter values were invalid: Timestamp cannot be null`.
Why: the detail clause after the shared prefix is the only thing distinguishing one parameter fault from another on this operation. Clients, CLI users and log pipelines that match AWS's clause (or merely read it) cannot tell this fault from any other null-parameter complaint, and a consumer keyed on AWS's text classifies the refusal as an unknown validation error — the opposite of the actionable "supply Timestamp for AT_TIMESTAMP" AWS gives.
Fix: the GetShardIterator handler's input validation in the dynamodbstreams service crate — render the ValidationException for a missing Timestamp under AT_TIMESTAMP from AWS's fixed sentence rather than from a generic per-member null check.
Traces (failing check id): dynamodbstreams.at-timestamp-iterator-without-timestamp-rejected.

Cause 2 of 2: GetShardIterator accepts a SequenceNumber alongside a positional iterator type (TRIM_HORIZON / LATEST) and mints an iterator, where AWS refuses the request.
AWS: Smithy (dynamodbstreams-2012-08-10) — SequenceNumber is meaningful only for the two sequence-anchored types; ShardIteratorType doc defines TRIM_HORIZON as "Start reading at the last (untrimmed) stream record, which is the oldest record in the shard" and LATEST as "Start reading just after the most recent stream record in the shard", neither of which takes a position. Supplying SequenceNumber with either is refused: HTTP 400, error code `ValidationException`, message `One or more parameter values were invalid: SequenceNumber should not be passed for this iterator type`. Fixed text, no interpolation. The legal neighbours must keep working: the same requests WITHOUT SequenceNumber, and the same SequenceNumber with AT_SEQUENCE_NUMBER (and AFTER_SEQUENCE_NUMBER), are accepted and mint iterators that read the shard.
Emulator: the request is accepted — HTTP 200 with a ShardIterator in the body (the response keys were ['ResponseMetadata', 'ShardIterator']) — so the mutually-exclusive-parameter rule is not enforced at all; no refusal is produced for either TRIM_HORIZON or LATEST.
Why: the refusal is what tells a caller its position argument is being ignored. Accepted, the iterator silently reads from the shard's trim horizon (or its tip) instead of from the sequence number the caller asked for, so a consumer resuming from a checkpoint re-reads the whole retained shard or skips everything before the tip — duplicate or lost processing — with no error anywhere to attribute it to.
Fix: the GetShardIterator handler's input validation in the dynamodbstreams service crate — reject SequenceNumber when ShardIteratorType is TRIM_HORIZON or LATEST with ValidationException and AWS's sentence, before any iterator is minted, while leaving AT_SEQUENCE_NUMBER / AFTER_SEQUENCE_NUMBER and the number-free positional requests accepted.
Traces (failing check id): dynamodbstreams.sequence-number-with-positional-iterator-type-rejected.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout: 42/47 passed. Both failures are listed under the `### dynamodbstreams` heading (25/27, 2 failed) and neither is marked ALREADY FILED or OWNED.

Cause 1 — missing Timestamp under AT_TIMESTAMP. 400 -> 400 and ValidationException -> ValidationException match; only the message diverges.
  check dynamodbstreams.at-timestamp-iterator-without-timestamp-rejected
    Setup (all passing): a streamed table, its stream ENABLED and serving shards, one record written and read back with Keys {ticket: {S: "ticket-42"}}.
    Call: GetShardIterator(StreamArn, ShardId, ShardIteratorType="AT_TIMESTAMP") with no Timestamp.
    expected: ('ValidationException', 'One or more parameter values were invalid: Valid timestamp must be provided when the iterator type is AT_TIMESTAMP')
    actual:   ('ValidationException', 'One or more parameter values were invalid: Timestamp cannot be null')
    AssertionError: AT_TIMESTAMP without a Timestamp must be refused as ('ValidationException', 'One or more parameter values were invalid: Valid timestamp must be provided when the iterator type is AT_TIMESTAMP'), got ('ValidationException', 'One or more parameter values were invalid: Timestamp cannot be null')
    Expected message is 100% fixed text for this error class — nothing in it comes from the request or state.
    Not reached: the positive control that the identical request carrying a past Timestamp mints an iterator which reads the shard.

Cause 2 — SequenceNumber with a positional iterator type is not refused.
  check dynamodbstreams.sequence-number-with-positional-iterator-type-rejected
    Setup (all passing): a streamed table whose stream serves its shards; a record located on a shard, giving a real SequenceNumber from that shard.
    Call, for each of ShardIteratorType TRIM_HORIZON and LATEST: GetShardIterator(StreamArn, ShardId, ShardIteratorType=<kind>, SequenceNumber=<the record's sequence number>).
    expected: HTTP 400, code ValidationException, message 'One or more parameter values were invalid: SequenceNumber should not be passed for this iterator type'
    actual:   HTTP 200, body keys ['ResponseMetadata', 'ShardIterator'] — an iterator is minted
    AssertionError: expected a refusal, the call succeeded: ['ResponseMetadata', 'ShardIterator']
    Not reached: the legal-neighbour assertions — AT_SEQUENCE_NUMBER with the same SequenceNumber reading the record back, and the positional types without a SequenceNumber — which must keep passing after the fix.
  Model: GetShardIteratorInput SequenceNumber @length 21..40 (optional), Timestamp (optional timestamp), ShardIteratorType @required enum; modeled errors are InternalServerError (500), ResourceNotFoundException (400) and TrimmedDataAccessException (400), so both refusals ride on the service-common ValidationException.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay the behavioral suite (simparity-behavioral-aws-v1). Both checks are under the `### dynamodbstreams` heading.

Shared setup: CreateTable with a StreamSpecification (StreamEnabled true), wait ACTIVE, PutItem one record, poll DescribeStream until the stream is ENABLED and every shard hands out a TRIM_HORIZON iterator, then read the shards to find the shard id and the SequenceNumber of that record.

Cause 1 (check dynamodbstreams.at-timestamp-iterator-without-timestamp-rejected):
1. Call GetShardIterator with StreamArn, that ShardId and ShardIteratorType "AT_TIMESTAMP", omitting Timestamp.
2. Assert HTTP 400, error code ValidationException and message EXACTLY "One or more parameter values were invalid: Valid timestamp must be provided when the iterator type is AT_TIMESTAMP". The emulator currently answers "...: Timestamp cannot be null".
3. Regression guard: the identical request with Timestamp set to a past time must still be accepted and its iterator must read the shard's records.

Cause 2 (check dynamodbstreams.sequence-number-with-positional-iterator-type-rejected):
4. Call GetShardIterator with StreamArn, that ShardId, ShardIteratorType "TRIM_HORIZON" and SequenceNumber set to the record's sequence number. Assert HTTP 400, code ValidationException, message EXACTLY "One or more parameter values were invalid: SequenceNumber should not be passed for this iterator type". The emulator currently answers 200 with a ShardIterator.
5. Repeat step 4 with ShardIteratorType "LATEST"; assert the same refusal.
6. Regression guard: GetShardIterator with ShardIteratorType "AT_SEQUENCE_NUMBER" and the same SequenceNumber must still be accepted and its iterator must deliver the record at that position; the same TRIM_HORIZON and LATEST requests without SequenceNumber must still be accepted.

7. Both causes must pass before closing.
