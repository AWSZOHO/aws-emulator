Issue-Source: trace-sweep-divergence
Issue-Trace: resource-groups-tagging-api-get-resources-tag-filter-value-length-boundary
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resource-groups-tagging-api-get-resources-tag-filter-value-length-boundary resource-groups-tagging-api-list-required-tags-next-token-length-boundary resource-groups-tagging-api-tag-resources-tag-key-length-boundary resource-groups-tagging-api-untag-resources-tag-key-length-boundary
Issue-Shape-Id: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Key: resourcegroupstaggingapi|GetResources|4xx->4xx|$.message
Issue-Key: resourcegroupstaggingapi|ListRequiredTags|4xx->4xx|$.message
Issue-Key: resourcegroupstaggingapi|TagResources|4xx->2xx|$.__type
Issue-Key: resourcegroupstaggingapi|TagResources|4xx->2xx|$.message
Issue-Key: resourcegroupstaggingapi|TagResources|4xx->2xx|status
Issue-Key: resourcegroupstaggingapi|GetResources|2xx->2xx|$.ResourceTagMappingList[*].Tags
Issue-Key: resourcegroupstaggingapi|GetResources|2xx->2xx|$.ResourceTagMappingList[*].Tags[*]
Issue-Key: resourcegroupstaggingapi|UntagResources|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Trace-Services: com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Commit: bf855c0d8f3095ae522bc84f4adcaa57b942d9a2

# resourcegroupstaggingapi: constraint-violation ValidationException messages name the collection member instead of the collection, and TagResources does not enforce tag-key length at all

> _Note: this issue was identified against the code base at commit `bf855c0d8f3095ae522bc84f4adcaa57b942d9a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResources

## Description
Five net-new causes in the Resource Groups Tagging API, all in how modeled length constraints on tag keys/values are enforced and reported. Four are message-shape defects in the framework validation renderer; one is a missing check that lets illegal tags into state.

Cause 1 of 5: GetResources — a too-long tag-filter value is refused, but the ValidationException message points at the individual list member and names only one constraint.
AWS: Smithy: GetResources.TagFilters -> TagFilterList (@length 0..50) of TagFilter; TagFilter.Values -> TagValueList (@length 0..20) of TagValue (@length min 0 max 256, @pattern ^[\s\S]*$). A value longer than 256 characters is refused by framework validation with HTTP 400 and __type ValidationException (recorded response; ValidationException is the protocol-level validation error, not the modeled InvalidParameterException). The message is AWS's single aggregate sentence reported AGAINST THE COLLECTION member: fixed text "1 validation error detected: Value '" + the offending value rendered as a bracketed list "[...]" + "' at '" + the member path + "' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [\\s\\S]*]". Variable parts, taken from the request: the echoed value (echoed IN FULL, never abbreviated) and the member path, which is the collection itself — 'tagFilters.<n>.member.values' with the 1-based index of the offending filter — not the offending element inside it.
Emulator: answers 400 but with the message "1 validation error detected: Value '<value truncated>... [257 bytes]' at 'tagFilters.1.member.values.1.member' failed to satisfy constraint: Member must have length less than or equal to 256". Three deviations: the path descends one level too far ('....values.1.member' instead of '....values'), the constraint clause names only the single max-length rule instead of AWS's bracketed aggregate "Member must satisfy constraint: [max, min, pattern]" list, and the echoed value is abbreviated with a '... [N bytes]' suffix instead of being echoed verbatim inside brackets.
Why: a client that asserts on, logs or parses AWS's validation sentence (SDK retry/classification helpers, test suites, log alarms, operator runbooks) never matches, and the '[257 bytes]' abbreviation hides which value was rejected.
Fix: the shared Smithy constraint-validation / ValidationException message renderer used by the resourcegroupstaggingapi input validation — report a failing element constraint against its enclosing collection member with the aggregate constraint list, and echo the value in full.
Traces: resource-groups-tagging-api-get-resources-tag-filter-value-length-boundary#task#4

Cause 2 of 5: ListRequiredTags — the over-length NextToken refusal carries a different message than AWS's.
AWS: Smithy: ListRequiredTags.NextToken -> PaginationToken (@length min 0 max 2048, @pattern ^[\s\S]*$); errors include InvalidParameterException and PaginationTokenExpiredException, but an over-length token is refused by framework validation with 400 / __type ValidationException (recorded response). The message is the same aggregate form: fixed text "1 validation error detected: Value '" + the token echoed in full + "' at '<member path>' failed to satisfy constraint: ..." with the length rule(s) stated as AWS states them; the only variable parts are the echoed token value and the member path.
Emulator: answers 400 but with a message that differs from the recorded one character-for-character ($.message value_mismatch; the replay detail truncates past the echoed token, so only the divergence of the whole message is established, not a per-clause breakdown — the recorded expectation is the authority).
Why: same as Cause 1 — the status and error class are right, so only the text clients match on is wrong, and any client asserting AWS's wording fails.
Fix: the same ValidationException message renderer, for the scalar string member case on ListRequiredTags' pagination token.
Traces: resource-groups-tagging-api-list-required-tags-next-token-length-boundary#task#3

Cause 3 of 5: TagResources accepts tag keys that violate the modeled key length, returning 200 instead of a ValidationException.
AWS: Smithy: TagResources.Tags is required, target TagMap (@length 1..50) whose KEY targets TagKey (@length min 1 max 128, @pattern ^[\s\S]*$). A key longer than 128 characters — and likewise an empty key, which violates min 1 — is refused by framework validation with HTTP 400 and __type ValidationException, message (recorded): "1 validation error detected: Value '{<key>=<value>}' at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\s\\S]*]". Fixed text is everything but the echoed map rendering; the variable part is the offending key/value pair from the request, and the member path is the map member 'tags'.
Emulator: returns HTTP 200 with no __type and no message at all, and applies the tag. Replay: "status: expected 400, got 200; $.__type: missing (expected 'ValidationException', got None); $.message: missing".
Why: the emulator accepts tags AWS rejects, so code paths that depend on the refusal (input validation tests, tag-policy tooling, anything bounded by the 128-character key limit) silently succeed against the emulator and fail against AWS, and downstream reads see tags that cannot exist.
Fix: TagResources input validation in the resourcegroupstaggingapi handler — enforce TagMap key @length 1..128 (and the value @length 0..256) before any state write, raising the framework ValidationException.
Traces: resource-groups-tagging-api-tag-resources-tag-key-length-boundary#task#3

Cause 4 of 5: the illegal keys Cause 3 lets through persist, so GetResources then lists tags that AWS would never hold.
AWS: after the boundary sequence, only the request whose key is AT the 128-character limit is applied, so GetResources returns the resource with exactly that one tag in ResourceTagMappingList[*].Tags; the over-limit key and the empty key were refused and left no state.
Emulator: GetResources returns three tags for the resource — the at-limit one plus an entry with Key '' and the over-limit 129-character key — and keeps returning them for the whole poll budget (replay: "$.ResourceTagMappingList[0].Tags: poll: 3 item(s), not 1 after 40 attempt(s)", with the empty-key tag reported first).
Why: the tag inventory a client audits is wrong: it contains keys outside the service's own documented key space, including a zero-length key that breaks consumers which treat the key as a non-empty identifier, and it never converges.
Fix: the same TagResources validation gate plus the resourcegroupstaggingapi tag state — a rejected tag write must not reach state; verify by re-reading through GetResources, since this cause is observed on the read path and must be re-replayed separately from Cause 3.
Traces: resource-groups-tagging-api-tag-resources-tag-key-length-boundary#task#5

Cause 5 of 5: UntagResources — the over-length tag-key refusal has the same per-member message defect as Cause 1.
AWS: Smithy: UntagResources.TagKeys is required, target TagKeyListForUntag (@length 1..50) of TagKey (@length min 1 max 128, @pattern ^[\s\S]*$). A key longer than 128 characters is refused with 400 / __type ValidationException and the message "1 validation error detected: Value '[<the offending keys, bracketed>]' at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\s\\S]*]" — path is the LIST member 'tagKeys', constraint clause is the bracketed aggregate, echoed value is the bracketed list from the request.
Emulator: answers 400 but with "1 validation error detected: Value '<the bare key>' at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128" — element path instead of list path, single constraint instead of the aggregate list, bare value instead of the bracketed list.
Why: as Cause 1; clients matching AWS's validation text do not match, and the message names a member path AWS never emits.
Fix: the same ValidationException message renderer, exercised through UntagResources' TagKeys validation.
Traces: resource-groups-tagging-api-untag-resources-tag-key-length-boundary#task#3

Related open issues (none of which covers these causes): '20261216T213337Z-resourcegroupstaggingapi-a-de-tagged-resource-is-dropped-from.md' covers de-tagging/native-tag propagation and the ResourceARNList+ResourcesPerPage message, and the ec2/cloudwatch/mq/sns Tagging-API issues cover FailedResourcesMap and tag-filter matching — all per-resource or propagation behavior, not framework constraint validation.

## Evidence
Cause 1 — resource-groups-tagging-api-get-resources-tag-filter-value-length-boundary#task#4, GetResources, expected 400 / got 400, $.message value_mismatch:
  expected: "1 validation error detected: Value '[qqqq…(257 q's, echoed in full, bracketed)]' at 'tagFilters.1.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [\\s\\S]*]"
  actual:   "1 validation error detected: Value 'qqqq…... [257 bytes]' at 'tagFilters.1.member.values.1.member' failed to satisfy constraint: Member must have length less than or equal to 256"
(the 257-q string is this recording's filler, not part of the requirement; the requirement is the path, the aggregate constraint list and the full echo.)

Cause 2 — resource-groups-tagging-api-list-required-tags-next-token-length-boundary#task#3, ListRequiredTags, expected 400 / got 400, $.message value_mismatch: the expected message is the recorded "1 validation error detected: Value 'AAAA…' at '<token member>' failed to satisfy constraint: …" sentence; the emulator's message differs from it (replay detail truncated past the echoed token).

Cause 3 — resource-groups-tagging-api-tag-resources-tag-key-length-boundary#task#3 (and #task#4), TagResources:
  expected: 400, $.__type == 'ValidationException', $.message == "1 validation error detected: Value '{<129-char key>=<value>}' at 'tags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\s\\S]*]"
  actual:   200, no __type, no message — the tag is accepted.

Cause 4 — resource-groups-tagging-api-tag-resources-tag-key-length-boundary#task#5, GetResources, 200 vs 200:
  expected ResourceTagMappingList[0].Tags == exactly the one at-limit (128-character) key
  actual   3 entries after 40 poll attempts: {'Key': '', …} (empty key), the 129-character key, and the at-limit key.

Cause 5 — resource-groups-tagging-api-untag-resources-tag-key-length-boundary#task#3 (and #task#4), UntagResources, expected 400 / got 400, $.message value_mismatch:
  expected: "1 validation error detected: Value '[<129-char key>]' at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\\s\\S]*]"
  actual:   "1 validation error detected: Value '<129-char key>' at 'tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128"

## Steps to Reproduce
Cause 1:
1. POST ResourceGroupsTaggingAPI_20170126.GetResources with TagFilters=[{Key:<k>}, {Key:<k2>, Values:[<a 257-character value>]}].
2. Read the 400 body's $.message: AWS names 'tagFilters.2.member.values' (the collection, 1-based index of the offending filter), lists the three TagValue constraints in brackets and echoes the bracketed value list in full; the emulator names '…values.1.member', one constraint, and an abbreviated value.
Replay: resource-groups-tagging-api-get-resources-tag-filter-value-length-boundary#task#4

Cause 2:
1. POST ResourceGroupsTaggingAPI_20170126.ListRequiredTags with NextToken longer than 2048 characters.
2. Compare $.message with the recorded refusal.
Replay: resource-groups-tagging-api-list-required-tags-next-token-length-boundary#task#3

Cause 3:
1. Create any taggable resource and note its ARN.
2. POST TagResources with ResourceARNList=[arn] and Tags={<a 129-character key>: <value>} -> AWS: 400 ValidationException with the 'tags' Map-keys message; emulator: 200.
3. Repeat with Tags={"": <value>} (key shorter than the min of 1) -> same expectation.
Replay: resource-groups-tagging-api-tag-resources-tag-key-length-boundary#task#3

Cause 4:
1. After step 3 above, also TagResources with a key of exactly 128 characters (legal).
2. Poll GetResources(ResourceARNList=[arn]) and read ResourceTagMappingList[0].Tags: AWS holds only the 128-character key; the emulator holds the empty key and the 129-character key as well.
Replay: resource-groups-tagging-api-tag-resources-tag-key-length-boundary#task#5

Cause 5:
1. POST UntagResources with ResourceARNList=[arn] and TagKeys=[<a 129-character key>].
2. Read the 400 body's $.message and compare the member path ('tagKeys' vs 'tagKeys.1.member'), the constraint clause (bracketed aggregate vs single rule) and the echoed value (bracketed list vs bare string).
Replay: resource-groups-tagging-api-untag-resources-tag-key-length-boundary#task#3
