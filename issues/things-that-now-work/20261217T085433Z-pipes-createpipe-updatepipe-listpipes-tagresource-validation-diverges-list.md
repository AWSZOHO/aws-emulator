Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes.create-pipe-ecs-target-sixth-placement-strategy-rejected pipes.ecs-target-placement-constraints-above-ten-rejected pipes.ecs-target-placement-strategies-above-five-rejected pipes.update-pipe-six-filters-rejected-and-the-installed-filter-keeps-gating pipes.create-pipe-sns-topic-target-batch-size-above-10-rejected pipes.update-pipe-batch-size-above-sns-target-cap-rejected-pipe-keeps-its-batch pipes.update-pipe-target-swap-to-a-lower-cap-target-rejected-until-batch-fits pipes.create-pipe-kinesis-at-timestamp-without-starting-position-timestamp-rejected pipes.update-pipe-kinesis-maximum-record-age-below-sixty-seconds-rejected pipes.s3-log-destination-non-json-output-format-rejected pipes.list-pipes-next-token-with-changed-arguments-rejected pipes.tag-resource-invalid-key-rejected
Issue-Shape-Id: com.amazonaws.pipes#Pipes
Issue-Key: pipes.create-pipe-ecs-target-sixth-placement-strategy-rejected|run#28|AssertionError|assert got == ("ValidationException", too_long), (
Issue-Key: pipes.ecs-target-placement-constraints-above-ten-rejected|run#32|AssertionError|assert got == expected, f"CreatePipe with 11 placement constraints returned {got!r}, expected {expected!r}"
Issue-Key: pipes.ecs-target-placement-strategies-above-five-rejected|run#32|AssertionError|assert got == expected, f"CreatePipe with 6 placement strategies returned {got!r}, expected {expected!r}"
Issue-Key: pipes.update-pipe-six-filters-rejected-and-the-installed-filter-keeps-gating|run#20|AssertionError|assert (code, message) == (
Issue-Key: pipes.create-pipe-sns-topic-target-batch-size-above-10-rejected|_refused#13|AssertionError|raise AssertionError(f"expected a refusal, got a success: {out!r}")
Issue-Key: pipes.update-pipe-batch-size-above-sns-target-cap-rejected-pipe-keeps-its-batch|_refused#9|AssertionError|raise AssertionError(f"the call was accepted where a refusal was expected: {reply!r}")
Issue-Key: pipes.update-pipe-target-swap-to-a-lower-cap-target-rejected-until-batch-fits|_refusal#12|AssertionError|raise AssertionError(f"a refusal was expected, but the call returned {value!r}")
Issue-Key: pipes.create-pipe-kinesis-at-timestamp-without-starting-position-timestamp-rejected|_error#29|AssertionError|raise AssertionError(f"expected the call to be refused, it returned {result!r}")
Issue-Key: pipes.update-pipe-kinesis-maximum-record-age-below-sixty-seconds-rejected|_refusal#17|AssertionError|raise AssertionError(f"expected UpdatePipe to be refused, it returned {result!r}")
Issue-Key: pipes.s3-log-destination-non-json-output-format-rejected|_refusal#29|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: pipes.list-pipes-next-token-with-changed-arguments-rejected|_refusal#17|AssertionError|raise AssertionError(f"expected ListPipes to refuse the token, it answered {got.get('Pipes')!r}")
Issue-Key: pipes.tag-resource-invalid-key-rejected|run#18|AssertionError|assert message == expected_message, f"unexpected TagResource message {message!r}"
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes
Issue-Commit: 43c32ac38ea1c0ffd39e2c4c65cd556907c216e2

# pipes: CreatePipe/UpdatePipe/ListPipes/TagResource validation diverges — list-length errors reported as string-length, target batch-size cap, Kinesis AT_TIMESTAMP, record-age floor, S3 log OutputFormat and NextToken all unenforced, and TagResource's message double-encoded

> _Note: this issue was identified against the code base at commit `43c32ac38ea1c0ffd39e2c4c65cd556907c216e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
Seven distinct validation root causes in the pipes emulator. Each is numbered with its own failing check ids; all seven must be closed before this issue is submitted.

Cause 1 of 7: a list @length violation is reported as if the list were a STRING.
AWS: Smithy (com.amazonaws.pipes) PlacementStrategies @length max 5, PlacementConstraints @length max 10, FilterList @length max 5. A request exceeding one of those is refused with HTTP 400 ValidationException whose message is the constraint-engine form `[array is too long: must have at most <max> elements but instance has <n> elements]` — fixed text `[array is too long: must have at most `, ` elements but instance has `, ` elements]`, with <max> taken from the model's @length max for that member and <n> from the number of elements in the request. The refused CreatePipe must leave no pipe behind (DescribePipe -> NotFoundException `Pipe <name> does not exist.`), and a refused UpdatePipe must leave the stored list untouched.
Emulator: returns ValidationException but with a string-length message built from the Debug rendering of the list, e.g. `[string "[PlacementStrategy(type=spread, field=attribute:ecs.availability-zone), ...]" is too long (length: 311, maximum allowed: 5)]` and `[string "[PlacementConstraint(type=memberOf, expression=attribute:slot0 == blue), ...]" is too long (length: 793, maximum allowed: 10)]` — the reported length is the number of CHARACTERS of the rendered list, not its element count, and the whole rendered list leaks into the message.
Why: a client matching on AWS's array-too-long message (or parsing the element counts out of it) sees an unrecognised string-constraint error, and the message leaks a debug rendering of its own request payload.
Fix: the shared list-length constraint validation used by the CreatePipe/UpdatePipe input validators — a list member must be graded by element count with the array message, not handed to the string-length check.
Traces: pipes.create-pipe-ecs-target-sixth-placement-strategy-rejected, pipes.ecs-target-placement-constraints-above-ten-rejected, pipes.ecs-target-placement-strategies-above-five-rejected, pipes.update-pipe-six-filters-rejected-and-the-installed-filter-keeps-gating.

Cause 2 of 7: the per-target batch-size cap is not enforced at all.
AWS: recorded behavior only (the model's BatchSize range is wider than the per-target cap — e.g. PipeSourceSqsQueueParameters.BatchSize allows up to 10000). A pipe whose TARGET is an SNS topic caps BatchSize at 10; a request above it is refused with HTTP 400 ValidationException whose message is the compact JSON `{"ValidationErrorFields":[{"Name":"BatchSize","Message":"The configured batch size <n> is greater than the max supported batch size <cap> for target <target-kind>."}]}` — fixed text as written, with <n> the BatchSize in the request, <cap> the target kind's maximum (10 for sns) and <target-kind> the lowercase target token. This applies on CreatePipe, on UpdatePipe raising the batch size, and on an UpdatePipe that SWAPS the target to a lower-cap target while the stored batch size exceeds the new cap. A refused CreatePipe leaves no pipe; a refused UpdatePipe leaves both Target and SourceParameters unchanged.
Emulator: returns HTTP 200 and accepts the pipe/update — CreatePipe with BatchSize 11 to an SNS target answers 200 with CurrentState CREATING, UpdatePipe to BatchSize 11 answers 200 CurrentState UPDATING, and swapping a BatchSize-100 pipe onto an SNS topic answers 200 UPDATING. No cap is ever applied.
Why: a configuration AWS refuses is accepted and reported as a live pipe, so a client never learns its batch size is impossible for the chosen target and its deployment diverges silently.
Fix: the CreatePipe and UpdatePipe handlers' target-parameter validation (the target-kind batch-size cap table), applied to the post-update combination of target and source parameters. The open issue 20261216T215331Z-kinesis-pipes-sns-createpipe-accepts-a-batchsize-above.md reports the same refusal under the kinesis__pipes__sns service token; it does not cover these pipes-service checks.
Traces: pipes.create-pipe-sns-topic-target-batch-size-above-10-rejected, pipes.update-pipe-batch-size-above-sns-target-cap-rejected-pipe-keeps-its-batch, pipes.update-pipe-target-swap-to-a-lower-cap-target-rejected-until-batch-fits.

Cause 3 of 7: StartingPosition AT_TIMESTAMP without StartingPositionTimestamp is accepted.
AWS: Smithy PipeSourceKinesisStreamParameters.StartingPositionTimestamp is documented as the time to read from `With StartingPosition set to AT_TIMESTAMP`; omitting it with that starting position is refused with HTTP 400 ValidationException and the compact JSON message `{"ValidationErrorFields":[{"Name":"SourceParameters.KinesisStreamParameters.StartingPositionTimestamp","Message":"Missing required parameter."}]}` (fixed text; the Name is the dotted path of the missing member). The refused pipe does not exist afterwards (DescribePipe -> NotFoundException `Pipe <name> does not exist.`).
Emulator: answers HTTP 200 and creates the pipe (CurrentState CREATING).
Why: a client gets a pipe that can never resolve its starting point, instead of the modelled refusal naming the missing member.
Fix: CreatePipe's Kinesis source-parameter validation (the conditional requirement tied to StartingPosition).
Traces: pipes.create-pipe-kinesis-at-timestamp-without-starting-position-timestamp-rejected.

Cause 4 of 7: MaximumRecordAgeInSeconds below the 60 s floor is accepted by UpdatePipe.
AWS: Smithy MaximumRecordAgeInSeconds @range min -1 max 604800, so a value such as 59 passes the model range but the service refuses it with HTTP 400 ValidationException and the compact JSON message `{"ValidationErrorFields":[{"Name":"MaximumRecordAgeInSeconds","Message":"MaximumRecordAgeInSeconds must be either -1 (forever) or between 60 and 604800 (inclusive)"}]}` (fixed text exactly; the bounds are the service's, not request values). The refused update leaves the stored age as it was, and 60 is accepted.
Emulator: answers HTTP 200 (CurrentState UPDATING) for MaximumRecordAgeInSeconds 59.
Why: a value AWS rejects is persisted, so the pipe's discard policy differs from anything AWS would allow.
Fix: UpdatePipe's Kinesis source-parameter validation (the -1-or-[60,604800] rule), and the same rule on CreatePipe.
Traces: pipes.update-pipe-kinesis-maximum-record-age-below-sixty-seconds-rejected.

Cause 5 of 7: an S3 log destination with a non-json OutputFormat is accepted.
AWS: Smithy S3OutputFormat enumerates json|plain|w3c but S3LogDestination.OutputFormat is documented `EventBridge currently only supports json formatting`; plain and w3c are refused with HTTP 400 ValidationException and the compact JSON message `{"ValidationErrorFields":[{"Name":"LogConfiguration.S3LogDestination","Message":"w3c and plain output formats are not supported by Pipes. Only json is supported as an S3 output format"}]}` (fixed text exactly). The refused CreatePipe leaves no pipe under that name.
Emulator: answers HTTP 200 and creates the pipe for both plain and w3c.
Why: a client believes a log format Pipes cannot produce has been configured, and finds no usable log output.
Fix: CreatePipe/UpdatePipe LogConfiguration validation for S3LogDestination.OutputFormat.
Traces: pipes.s3-log-destination-non-json-output-format-rejected.

Cause 6 of 7: ListPipes does not bind a NextToken to the arguments that minted it.
AWS: recorded behavior only. A NextToken replayed with a different NamePrefix, with NamePrefix dropped, or with DesiredState added is refused with HTTP 400 ValidationException and the message `Parameter NextToken is not valid. Reason: Token invalid.` (fixed text exactly). The refused calls do not spend the token: replaying it with the ORIGINAL filters still returns the next page.
Emulator: answers HTTP 200 and returns a page of pipes for the mismatched arguments (e.g. it answered a one-element Pipes list for a token minted under a different NamePrefix).
Why: a paginating client that changes its filters mid-walk silently gets results from the wrong query instead of the refusal that tells it to restart the walk.
Fix: ListPipes' pagination-token handling — the token must encode the filter arguments it was minted with and the handler must compare them.
Traces: pipes.list-pipes-next-token-with-changed-arguments-rejected.

Cause 7 of 7: TagResource's validation message is the serialized error BODY, not the message.
AWS: Smithy TagMap key target TagKey @length min 1 max 128. A key of 129 characters is refused with HTTP 400 BadRequestException whose Message is the plain text `1 validation error detected: Value '{<key>=<value>}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]` — fixed text as written, with <key>=<value> the offending entry from the request and the bounds taken from the model's @length. The offending tag is not persisted and earlier valid tags are unaffected.
Emulator: returns the right code (BadRequestException) but Message is the whole JSON envelope re-encoded, i.e. the literal string `{"message": "1 validation error detected: Value \'{kkk...=irrelevant}\' at \'addedTags\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}` — the message text is wrapped in a `{"message": ...}` object and escaped, so the body is double-encoded.
Why: every client reads Error.Message as `{"message": "..."}` instead of the sentence AWS sends, so message matching and log output are wrong for every pipes validation refusal serialized this way.
Fix: the pipes error serializer for BadRequestException/validation errors — the message member must carry the sentence, not a re-serialized body. Distinct from the open issue 20261122T181839Z-pipes-empty-body-tagging-responses-omit-the-content.md, which is about a missing Content-Length on tagging responses.
Traces: pipes.tag-resource-invalid-key-rejected.

## Evidence
Cause 1 — expected ('ValidationException', '[array is too long: must have at most 5 elements but instance has 6 elements]'); got ('ValidationException', '[string "[PlacementStrategy(type=spread, field=attribute:ecs.availability-zone), ... ]" is too long (length: 311, maximum allowed: 5)]'). Same shape for 11 placement constraints (expected 'must have at most 10 elements but instance has 11 elements', got 'string "..." is too long (length: 793, maximum allowed: 10)') and for six filters (got 'string "[Filter(pattern={"body": {"kind": ["k0"]}}), ...]" is too long (length: 264, maximum allowed: 5)').
Cause 2 — expected ('ValidationException', '{"ValidationErrorFields":[{"Name":"BatchSize","Message":"The configured batch size 11 is greater than the max supported batch size 10 for target sns."}]}'); got HTTP 200 {'Name': ..., 'DesiredState': 'STOPPED', 'CurrentState': 'CREATING'} from CreatePipe, HTTP 200 CurrentState 'UPDATING' from UpdatePipe, and HTTP 200 'UPDATING' from the target swap (where the stored batch size was 100 and the expected message names 100).
Cause 3 — expected ('ValidationException', '{"ValidationErrorFields":[{"Name":"SourceParameters.KinesisStreamParameters.StartingPositionTimestamp","Message":"Missing required parameter."}]}'); got HTTP 200 with CurrentState 'CREATING'.
Cause 4 — expected ('ValidationException', '{"ValidationErrorFields":[{"Name":"MaximumRecordAgeInSeconds","Message":"MaximumRecordAgeInSeconds must be either -1 (forever) or between 60 and 604800 (inclusive)"}]}'); got HTTP 200 with CurrentState 'UPDATING'.
Cause 5 — expected ('ValidationException', '{"ValidationErrorFields":[{"Name":"LogConfiguration.S3LogDestination","Message":"w3c and plain output formats are not supported by Pipes. Only json is supported as an S3 output format"}]}') for OutputFormat=plain and OutputFormat=w3c; got HTTP 200 and a created pipe.
Cause 6 — expected ('ValidationException', 'Parameter NextToken is not valid. Reason: Token invalid.'); got HTTP 200 and a Pipes page (the check reports: "expected ListPipes to refuse the token, it answered [{'Name': ..., 'CurrentState': 'CREATING', ...}]").
Cause 7 — expected Message "1 validation error detected: Value '{<129-char key>=irrelevant}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"; got the JSON envelope '{"message": "1 validation error detected: ... "}' as the Message (code BadRequestException was correct).

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Cause 1: CreatePipe with an ECS task target carrying 6 PlacementStrategy entries (and separately 11 PlacementConstraint entries), and UpdatePipe with a FilterCriteria of 6 Filters; read Error.Message.
3. Cause 2: CreatePipe with an SNS topic target and SqsQueueParameters.BatchSize=11; UpdatePipe the same pipe to BatchSize 11; and UpdatePipe a BatchSize-100 pipe's Target onto an SNS topic.
4. Cause 3: CreatePipe with KinesisStreamParameters {BatchSize:1, StartingPosition:"AT_TIMESTAMP"} and no StartingPositionTimestamp.
5. Cause 4: UpdatePipe with KinesisStreamParameters {BatchSize:5, MaximumRecordAgeInSeconds:59}.
6. Cause 5: CreatePipe with LogConfiguration.S3LogDestination.OutputFormat="plain" (then "w3c").
7. Cause 6: create three pipes sharing a NamePrefix, ListPipes(NamePrefix=p, Limit=1) to mint a NextToken, then replay that token with a different NamePrefix, with no NamePrefix, and with DesiredState added; then replay it with the original filters.
8. Cause 7: TagResource on a pipe with a 129-character tag key and inspect Error.Message.
9. Replay the checks in trace_ids.
