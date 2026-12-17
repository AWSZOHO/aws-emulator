Issue-Source: trace-sweep-divergence
Issue-Trace: opensearchmemory-create-event-message-count-limit
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: opensearchmemory-create-event-message-count-limit opensearchmemory-event-metadata-and-session-length-limits opensearchmemory-list-memories-actor-id-count-limit opensearchmemory-space-and-record-input-bounds opensearchmemory-list-spaces-next-token-length-bounds opensearchmemory-list-tags-resource-arn-length-bounds opensearchmemory-untag-resource-tag-key-count-limit opensearchmemory-untag-tag-key-length-bounds
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory|CreateEvent|4xx->4xx|$.message
Issue-Key: opensearchmemory|ListMemories|4xx->4xx|$.message
Issue-Key: opensearchmemory|UpdateMemory|4xx->4xx|$.message
Issue-Key: opensearchmemory|DeleteMemory|4xx->4xx|$.message
Issue-Key: opensearchmemory|DeleteEvent|4xx->4xx|$.message
Issue-Key: opensearchmemory|ListSpaces|4xx->4xx|$.message
Issue-Key: opensearchmemory|ListTagsForResource|4xx->4xx|$.message
Issue-Key: opensearchmemory|UntagResource|4xx->4xx|$.message
Issue-Related: 20261217T171113Z-opensearchmemory-not-found-and-conflict-refusals-answer-the-modeled.md
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 27e18af931dfdcbd75c8a1dbe7d8cc7da681bc97

# ValidationException messages render the offending value wrongly: synthesized item counts, echoed enum and string values, and abbreviated long values

> _Note: this issue was identified against the code base at commit `27e18af931dfdcbd75c8a1dbe7d8cc7da681bc97`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEvent, ListMemories, UpdateMemory, DeleteMemory, DeleteEvent, CreateSpace, ListSpaces, ListTagsForResource, UntagResource

## Description
Nine net-new causes in the opensearchmemory emulator's constraint-validation messages. The refusal class and HTTP status are right in every one of them (ValidationException, HTTP 400 - Smithy: ValidationException errorKind client, httpError 400); what diverges is how the message renders the offending VALUE. Two recorded renderings exist, and the emulator gets both wrong: on Causes 1-5 the recorded message omits the value entirely and the emulator injects one; on Causes 6-9 the recorded message echoes the value in full and the emulator does not reproduce it. A fixer must close ALL NINE before submitting.

The recorded message template throughout is "1 validation error detected: Value[ '<value>'] at '<member path>' failed to satisfy constraint: <constraint sentence>" - the counts ("1 validation error detected: "), the words "at", "failed to satisfy constraint: " and the constraint sentence form ("Member must have length less than or equal to <max>", "Member must satisfy enum value set: [<values in model order>]", "Member must have unique values") are FIXED text; the member path, the limit, the enum value set and - where present - the echoed value are taken from the request and the model.

Cause 1 of 9 - CreateEvent message-list length: the value must be omitted, the emulator synthesizes an item count (CreateEvent).
AWS: Smithy: CreateEvent.payload targets EventPayload; the offending member path is 'payload.conversational.unified.source.object.messages' with a max length of 100. Recorded message: "1 validation error detected: Value at 'payload.conversational.unified.source.object.messages' failed to satisfy constraint: Member must have length less than or equal to 100" - no value clause at all.
Emulator: "1 validation error detected: Value '101 items' at 'payload.conversational.unified.source.object.messages' failed to satisfy constraint: Member must have length less than or equal to 100" - it manufactures a "'<n> items'" value clause the service never emits.
Why: a client that matches or logs AWS's validation sentence never matches, and the injected element count is text AWS does not produce for this member class.
Fix: the list-length branch of the service's shared validation-message formatter (it must emit "Value at '<path>'", with no value clause), reached from CreateEvent's input validation.
Traces: opensearchmemory-create-event-message-count-limit#task#3 (cluster also covers #task#4 and opensearchmemory-event-metadata-and-session-length-limits#task#5).

Cause 2 of 9 - ListMemories.actorIds count: same defect on a different member (ListMemories).
AWS: Smithy: ListMemories.actorIds targets ActorIdList with @length min 1 max 10. Recorded message: "1 validation error detected: Value at 'actorIds' failed to satisfy constraint: Member must have length less than or equal to 10".
Emulator: "1 validation error detected: Value '11 items' at 'actorIds' failed to satisfy constraint: Member must have length less than or equal to 10".
Why / Fix: as Cause 1 - the same list-length formatter branch.
Traces: opensearchmemory-list-memories-actor-id-count-limit#task#5 (cluster also covers #task#6).

Cause 3 of 9 - UpdateMemory.metadataMode enum: the value must be omitted, the emulator echoes the rejected enum literal (UpdateMemory).
AWS: Smithy: UpdateMemory.metadataMode targets the MetadataMode enum. Recorded message: "1 validation error detected: Value at 'metadataMode' failed to satisfy constraint: Member must satisfy enum value set: [REPLACE, MERGE]" - the value set is fixed text in model order; no value clause.
Emulator: "1 validation error detected: Value 'APPEND' at 'metadataMode' failed to satisfy constraint: Member must satisfy enum value set: [REPLACE, MERGE]".
Why: the sentence a client asserts on carries an extra value clause AWS does not emit for enum violations.
Fix: the enum branch of the same validation-message formatter.
Traces: opensearchmemory-space-and-record-input-bounds#task#6.

Cause 4 of 9 - DeleteMemory.memoryId length: the value must be omitted, the emulator echoes the whole over-long id (DeleteMemory).
AWS: Smithy: DeleteMemory.memoryId is @required, targets MemoryId with @length min 1 max 128. Recorded message: "1 validation error detected: Value at 'memoryId' failed to satisfy constraint: Member must have length less than or equal to 128".
Emulator: "1 validation error detected: Value '<the full 129-character id>' at 'memoryId' failed to satisfy constraint: Member must have length less than or equal to 128".
Why: as above; the emulator additionally echoes caller input AWS withholds for this member.
Fix: the string-length branch of the formatter for this member class.
Traces: opensearchmemory-space-and-record-input-bounds#task#8.

Cause 5 of 9 - DeleteEvent.eventId length: identical defect on eventId (DeleteEvent).
AWS: Smithy: DeleteEvent.eventId is @required, targets EventId with @length min 1 max 128. Recorded message: "1 validation error detected: Value at 'eventId' failed to satisfy constraint: Member must have length less than or equal to 128".
Emulator: echoes the full over-long eventId in a "Value '<id>' at" clause.
Why / Fix: as Cause 4.
Traces: opensearchmemory-space-and-record-input-bounds#task#10.

Cause 6 of 9 - CreateSpace tag value length: the value must be echoed IN FULL, the emulator abbreviates it (CreateSpace).
AWS: Smithy: CreateSpace.tags targets TagList (@length max 200); the offending member path is 'tags.1.member.value' with a max length of 256. Recorded message: "1 validation error detected: Value '<the complete rejected tag value, all 257 characters>' at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256" - here the value clause IS present and the value is reproduced verbatim and untruncated.
Emulator: renders the value clipped with an emulator-authored suffix - "Value 'vvvv...vvv... [257 bytes]' at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256". The "... [<n> bytes]" marker is the emulator's own invention.
Why: a client echoing or diffing the refusal sees a mangled value and a byte-count annotation AWS never emits; the rejected value cannot be recovered from the message.
Fix: remove the value-abbreviation step from the validation-message formatter for the member classes whose recorded message echoes the value.
Traces: opensearchmemory-space-and-record-input-bounds#task#1.

Cause 7 of 9 - ListSpaces.nextToken length: the over-long token must be echoed in full (ListSpaces).
AWS: Smithy: ListSpaces.nextToken targets NextToken with @length min 1 max 4096. Recorded message: "1 validation error detected: Value '<the complete over-long token>' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 4096" - value echoed verbatim.
Emulator: the message does not reproduce that template (the replay diff for this cluster was truncated at the expected text, so only the expected side is quoted in Evidence). Hypothesis: the same abbreviation path as Cause 6, since this is the same formatter and the same over-long-string class.
Why: a client cannot recover which token it sent from the refusal, and the sentence differs from AWS's.
Fix: as Cause 6, reached from ListSpaces' input validation.
Traces: opensearchmemory-list-spaces-next-token-length-bounds#task#2.

Cause 8 of 9 - ListTagsForResource.resourceArn length: the over-long ARN must be echoed in full (ListTagsForResource).
AWS: Smithy: ListTagsForResource.resourceArn is @required, targets SpaceArn with @length min 1 max 2048 and pattern ^arn:aws:osm:[a-z0-9-]+:[0-9]{12}:space/sp-[a-f0-9]{12}$. Recorded message: "1 validation error detected: Value '<the complete over-long arn>' at 'resourceArn' failed to satisfy constraint: Member must have length less than or equal to 2048" - value echoed verbatim, and the LENGTH constraint is the one reported (the pattern violation is not also reported).
Emulator: does not reproduce that message (diff truncated at the expected text, as above). Hypothesis: the same abbreviation path as Cause 6.
Why / Fix: as Cause 6, reached from ListTagsForResource's input validation.
Traces: opensearchmemory-list-tags-resource-arn-length-bounds#task#6 (cluster also covers opensearchmemory-space-and-record-input-bounds#task#5).

Cause 9 of 9 - UntagResource.tagKeys count: the whole key list must be echoed as a bracketed list (UntagResource).
AWS: Smithy: UntagResource.tagKeys is @required and targets TagKeyList. Recorded message: "1 validation error detected: Value '[team, unset-key-001, unset-key-002, ... ]' at '<member path>' failed to satisfy constraint: Member must have length less than or equal to <max>" - the value clause carries every key, comma-and-space separated inside square brackets, in request order; the keys themselves come from the request.
Emulator: does not reproduce that rendering (diff truncated at the expected text). Hypothesis: it emits the "'<n> items'" synthesized count of Causes 1-2 or an abbreviated list, rather than the full bracketed key list.
Why: a client cannot see which keys were rejected.
Fix: the list-value rendering branch of the formatter - for this member class the value clause must be the full bracketed element list, not a count and not a clipped string.
Traces: opensearchmemory-untag-resource-tag-key-count-limit#task#3 (cluster also covers opensearchmemory-untag-tag-key-length-bounds#task#6 and #task#7).

Recorded behavior is the authority for which member classes carry a value clause: Causes 1-5 recorded NO value clause, Causes 6-9 recorded a FULL one. The emulator must reproduce the recorded rendering per class rather than applying one uniform policy.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true). All nine clusters are verdict=mismatch with status 400 -> 400; only $.message diverges.

Cause 1 - opensearchmemory-create-event-message-count-limit#task#3 (CreateEvent), affected_count=3:
  expected: "1 validation error detected: Value at 'payload.conversational.unified.source.object.messages' failed to satisfy constraint: Member must have length less than or equal to 100"
  actual:   "1 validation error detected: Value '101 items' at 'payload.conversational.unified.source.object.messages' failed to satisfy constraint: Member must have length less than or equal to 100"

Cause 2 - opensearchmemory-list-memories-actor-id-count-limit#task#5 (ListMemories), affected_count=2:
  expected: "1 validation error detected: Value at 'actorIds' failed to satisfy constraint: Member must have length less than or equal to 10"
  actual:   "1 validation error detected: Value '11 items' at 'actorIds' failed to satisfy constraint: Member must have length less than or equal to 10"

Cause 3 - opensearchmemory-space-and-record-input-bounds#task#6 (UpdateMemory):
  expected: "1 validation error detected: Value at 'metadataMode' failed to satisfy constraint: Member must satisfy enum value set: [REPLACE, MERGE]"
  actual:   "1 validation error detected: Value 'APPEND' at 'metadataMode' failed to satisfy constraint: Member must satisfy enum value set: [REPLACE, MERGE]"

Cause 4 - opensearchmemory-space-and-record-input-bounds#task#8 (DeleteMemory):
  expected: "1 validation error detected: Value at 'memoryId' failed to satisfy constraint: Member must have length less than or equal to 128"
  actual:   "1 validation error detected: Value 'qqqq...q' (the full 129-character id) at 'memoryId' failed to satisfy constraint: Member must have length less than or equal to 128"

Cause 5 - opensearchmemory-space-and-record-input-bounds#task#10 (DeleteEvent):
  expected: "1 validation error detected: Value at 'eventId' failed to satisfy constraint: Member must have length less than or equal to 128"
  actual:   "1 validation error detected: Value 'qqqq...q' (the full 129-character id) at 'eventId' failed to satisfy constraint: Member must have length less than or equal to 128"

Cause 6 - opensearchmemory-space-and-record-input-bounds#task#1 (CreateSpace):
  expected: "1 validation error detected: Value '<257 'v' characters, in full>' at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256"
  actual:   "1 validation error detected: Value 'vvvv...v... [257 bytes]' at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256"  <- the value is clipped and annotated with "... [257 bytes]"

Cause 7 - opensearchmemory-list-spaces-next-token-length-bounds#task#2 (ListSpaces):
  expected: "1 validation error detected: Value 'AAAA...<the complete over-long token>' at 'nextToken' failed to satisfy constraint: Member must have length less than or equal to 4096"
  actual:   divergent (the replay report's diff line was truncated at the expected value, so the emulator's exact rendering is not quoted here; the cluster is reported as a $.message value_mismatch)

Cause 8 - opensearchmemory-list-tags-resource-arn-length-bounds#task#6 (ListTagsForResource), affected_count=2:
  expected: "1 validation error detected: Value 'arn:aws:osm:rrrr...<the complete over-long arn>' at 'resourceArn' failed to satisfy constraint: Member must have length less than or equal to 2048"
  actual:   divergent ($.message value_mismatch; diff truncated at the expected value)

Cause 9 - opensearchmemory-untag-resource-tag-key-count-limit#task#3 (UntagResource), affected_count=3:
  expected: "1 validation error detected: Value '[team, unset-key-001, unset-key-002, ..., unset-key-128]' at '<member path>' failed to satisfy constraint: Member must have length less than or equal to <max>"
  actual:   divergent ($.message value_mismatch; diff truncated at the expected value)

The concrete 'q'/'v'/'A'/'r' filler strings and the unset-key-NNN names are the fixtures' probe inputs filling the templates; the templates' fixed text and the presence/absence of the value clause are the requirement.

## Steps to Reproduce
Cause 1: CreateEvent with payload.conversational.unified.source.object.messages holding 101 messages. The refusal is 400 ValidationException but the message injects "Value '101 items' at" where AWS emits "Value at".
Cause 2: ListMemories(spaceId=<an ACTIVE space>, actorIds=[11 ids]). Same injected "'11 items'" clause.
Cause 3: UpdateMemory(..., metadataMode="APPEND"). The message echoes 'APPEND' where AWS emits no value clause.
Cause 4: DeleteMemory(spaceId=<ACTIVE space>, memoryId=<129 characters>). The message echoes the whole id.
Cause 5: DeleteEvent(spaceId=<ACTIVE space>, eventId=<129 characters>). The message echoes the whole id.
Cause 6: CreateSpace(name=<valid>, tags=[{key:<valid>, value:<257 characters>}, ...]) so that tags.1.member.value is over-long. The message clips the value and appends "... [257 bytes]" instead of reproducing the 257 characters.
Cause 7: ListSpaces(nextToken=<a token longer than 4096 characters>). The message does not reproduce the full token in a "Value '<token>' at 'nextToken'" clause.
Cause 8: ListTagsForResource(resourceArn=<an arn longer than 2048 characters>). The message does not reproduce the full arn in the value clause.
Cause 9: UntagResource(resourceArn=<a valid space arn>, tagKeys=[129 keys]). The message does not reproduce the full bracketed key list in the value clause.
