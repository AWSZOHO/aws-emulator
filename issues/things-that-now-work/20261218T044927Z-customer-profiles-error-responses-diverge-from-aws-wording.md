Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-batch-get-intent-for-profile-partial-success
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-batch-get-intent-for-profile-partial-success customer-profiles-intent-definition-lifecycle customer-profiles-intent-types-listed-enable-in-an-intent-definition customer-profiles-segment-definition-delete-and-not-found customer-profiles-segment-definition-delete-lifecycle customer-profiles-update-event-trigger-replaces-conditions-and-limits customer-profiles-create-event-trigger-roundtrip
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|GetIntentDefinition|4xx->4xx|$.Message
Issue-Key: customer-profiles|DeleteIntentDefinition|4xx->4xx|$.Message
Issue-Key: customer-profiles|PutIntentDefinition|4xx->4xx|$.Message
Issue-Key: customer-profiles|ListIntentTypes|4xx->4xx|$.message
Issue-Key: customer-profiles|DeleteSegmentDefinition|4xx->4xx|$.Message
Issue-Key: customer-profiles|UpdateEventTrigger|4xx->4xx|$.Message
Issue-Key: customer-profiles|CreateEventTrigger|4xx->4xx|$.Message
Issue-Key: customer-profiles|CreateEventTrigger|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: customer-profiles|CreateEventTrigger|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 3a0e71c2c5937ff3987ce6f4c549e90663f1e306

# customer-profiles error responses diverge from AWS wording and status

> _Note: this issue was identified against the code base at commit `3a0e71c2c5937ff3987ce6f4c549e90663f1e306`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIntentDefinition

## Description
Seven net-new causes, all in the same component family: the customer-profiles error path builds its own generic message templates (and in one case the wrong error class entirely) instead of the status/code/message AWS returns. This issue bundles 7 causes; all seven must be closed before submitting.

Cause 1 of 7 — GetIntentDefinition, missing intent definition (fixture customer-profiles-batch-get-intent-for-profile-partial-success, step task#9).
AWS: HTTP 404, x-amzn-errortype ResourceNotFoundException, body member `Message` = "IntentDefinition not found for domain '<DomainName>' and intentDomain '<IntentDomain>'." Fixed text: `IntentDefinition not found for domain '`, `' and intentDomain '`, `'.` (the trailing period is fixed text). Variable parts: <DomainName> and <IntentDomain>, both taken from the request's URI labels. Smithy: GetIntentDefinition http GET /domains/{DomainName}/intents/{IntentDomain}; errors include ResourceNotFoundException (errorKind client, httpError 404) whose only member is Message; the wording itself is recorded behavior only.
Emulator: 404 with Message 'IntentDefinition DEFAULT is not found' — it drops the domain name entirely, drops the quoting and trailing period, and substitutes a generic "<resource> <id> is not found" template.
Why: a client or operator cannot tell which domain lacked the definition, and any client that matches on AWS's documented message text does not match.
Fix: the not-found error construction in the GetIntentDefinition handler (shared intent-definition lookup error builder) of the customer-profiles service.
Traces: customer-profiles-batch-get-intent-for-profile-partial-success#task#9, customer-profiles-intent-definition-lifecycle#task#2, customer-profiles-intent-definition-lifecycle#task#11, customer-profiles-intent-types-listed-enable-in-an-intent-definition#task#4, customer-profiles-intent-types-listed-enable-in-an-intent-definition#task#8.

Cause 2 of 7 — DeleteIntentDefinition, missing intent definition (fixture customer-profiles-intent-definition-lifecycle, step task#12).
AWS: HTTP 404 ResourceNotFoundException with the SAME message template as cause 1: "IntentDefinition not found for domain '<DomainName>' and intentDomain '<IntentDomain>'." Smithy: DeleteIntentDefinition http DELETE /domains/{DomainName}/intents/{IntentDomain}, errors include ResourceNotFoundException (404); wording recorded behavior only.
Emulator: 404 with Message 'IntentDefinition DEFAULT is not found'.
Why: same as cause 1 — the domain is missing from the message, so a delete of a non-existent definition cannot be attributed to a domain.
Fix: the not-found error construction in the DeleteIntentDefinition handler; it should share one builder with GetIntentDefinition.
Traces: customer-profiles-intent-definition-lifecycle#task#12.

Cause 3 of 7 — PutIntentDefinition, duplicate intent type in the request (fixture customer-profiles-intent-definition-lifecycle, step task#8).
AWS: HTTP 400, BadRequestException, Message = "Intent type '<IntentType>' appears more than once in the request." Fixed text: `Intent type '`, `' appears more than once in the request.` Variable part: the duplicated intent type value, taken from the request's Intents list. Smithy: PutIntentDefinition.Intents targets IntentConfigList (@length min 1 max 20, required); errors include BadRequestException (errorKind client, httpError 400) with a single Message member; the wording is recorded behavior only.
Emulator: 400 with Message 'Each intent type can appear at most once. Intent type PRICE_SENSITIVITY appears more than once' — two sentences, the rule stated first, and no trailing period.
Why: clients that assert on AWS's validation text (and support tooling that parses it) see a message AWS never emits for this error class.
Fix: the duplicate-intent-type validation in the PutIntentDefinition handler's request validation.
Traces: customer-profiles-intent-definition-lifecycle#task#8.

Cause 4 of 7 — ListIntentTypes, maxResults below the modeled minimum (fixture customer-profiles-intent-types-listed-enable-in-an-intent-definition, step task#3).
AWS: HTTP 400 with the lowercase member `message` = "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 10". Fixed text: `1 validation error detected: Value at '`, `' failed to satisfy constraint: Member must have value greater than or equal to `. Variable parts: the member name (`maxResults`, the httpQuery name) and the bound (`10`, the modeled minimum). Note the offending value is NOT interpolated for this member. Smithy: ListIntentTypes.MaxResults targets ListIntentTypesRequestMaxResultsInteger with @range min 10 max 100, default 10, httpQuery 'max-results'.
Emulator: 400 with message "1 validation error detected: Value '9' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 10" — it inserts a `Value '<n>' at` clause that AWS does not emit for this member.
Why: the generic validation formatter is applied uniformly, so the emulator's text diverges from AWS for every such member; clients matching the constraint message fail.
Fix: the range-validation message formatter used by the ListIntentTypes handler's input validation.
Traces: customer-profiles-intent-types-listed-enable-in-an-intent-definition#task#3.

Cause 5 of 7 — DeleteSegmentDefinition, missing segment definition (fixture customer-profiles-segment-definition-delete-and-not-found, step task#6).
AWS: HTTP 404 ResourceNotFoundException, Message = "Segment definition with name <SegmentDefinitionName> could not be found". Fixed text: `Segment definition with name `, ` could not be found` (no trailing period). Variable part: the SegmentDefinitionName URI label from the request. Smithy: DeleteSegmentDefinition http DELETE /domains/{DomainName}/segment-definitions/{SegmentDefinitionName}, errors include ResourceNotFoundException (404); wording recorded behavior only.
Emulator: 404 with Message 'Segment definition sim2real-probe-sd-92b3d9bc is not found' — generic "<resource> <name> is not found" template, dropping the "with name" / "could not be found" wording.
Why: clients matching the AWS message to distinguish a deleted-already segment from other 404s do not match.
Fix: the not-found error construction in the DeleteSegmentDefinition handler.
Traces: customer-profiles-segment-definition-delete-and-not-found#task#6, customer-profiles-segment-definition-delete-lifecycle#task#7.

Cause 6 of 7 — UpdateEventTrigger, missing event trigger (fixture customer-profiles-update-event-trigger-replaces-conditions-and-limits, step task#6).
AWS: HTTP 404 ResourceNotFoundException, Message = "Event Trigger with name <EventTriggerName> not found" — fixed text `Event Trigger with name ` (capital T in "Trigger") and ` not found`; variable part is the EventTriggerName URI label. Smithy: UpdateEventTrigger http PUT /domains/{DomainName}/event-triggers/{EventTriggerName}, errors include ResourceNotFoundException (404); wording recorded behavior only.
Emulator: 404 with Message 'Event trigger with name sim2real-probe-notrig-ecc69bca not found' — lowercase 't' in "trigger".
Why: byte-exact message assertions fail; the only difference is fixed text, not a per-run value.
Fix: the not-found error construction in the UpdateEventTrigger handler.
Traces: customer-profiles-update-event-trigger-replaces-conditions-and-limits#task#6.

Cause 7 of 7 — CreateEventTrigger with a reserved/unsupported ObjectTypeName (fixture customer-profiles-create-event-trigger-roundtrip, step task#5).
AWS: HTTP 400, BadRequestException, Message = "Unsupported object type: <ObjectTypeName>" — fixed text `Unsupported object type: `, variable part the ObjectTypeName from the request body. AWS classifies a reserved object type name (such as the standard `_profile` type) as a request-validation failure, not a missing resource. Smithy: CreateEventTrigger.ObjectTypeName is required (typeName, @length 1..255, pattern ^[a-zA-Z_][a-zA-Z_0-9-]*$); the operation models BadRequestException (400) and ResourceNotFoundException (404) as distinct errors.
Emulator: HTTP 404 with x-amzn-errortype ResourceNotFoundException and Message 'Object type with name _profile not found' — wrong status, wrong error class, wrong message.
Why: a client retries or branches on 404-vs-400 semantics (a 404 reads as "create the object type first", which is impossible for a reserved name), and SDK error-type dispatch routes the exception to the wrong catch block.
Fix: the ObjectTypeName validation in the CreateEventTrigger handler — reserved/unsupported type names must raise BadRequestException before the object-type lookup runs.
Traces: customer-profiles-create-event-trigger-roundtrip#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator, 15 net-new divergence clusters of which these 7 are the error-path family:

1) GetIntentDefinition, 404 vs 404: $.Message expected "IntentDefinition not found for domain 'sim2real-probe-cpbgi-9763bb9f' and intentDomain 'DEFAULT'.", got 'IntentDefinition DEFAULT is not found' (5 affected steps).
2) DeleteIntentDefinition, 404 vs 404: $.Message expected "IntentDefinition not found for domain 'sim2real-probe-cpint-b19f4e25' and intentDomain 'DEFAULT'.", got 'IntentDefinition DEFAULT is not found'.
3) PutIntentDefinition, 400 vs 400: $.Message expected "Intent type 'PRICE_SENSITIVITY' appears more than once in the request.", got 'Each intent type can appear at most once. Intent type PRICE_SENSITIVITY appears more than once'.
4) ListIntentTypes, 400 vs 400: $.message expected "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 10", got "1 validation error detected: Value '9' at 'maxResults' failed to satisfy constraint: Member must have value greater than or equal to 10".
5) DeleteSegmentDefinition, 404 vs 404: $.Message expected 'Segment definition with name <name> could not be found', got 'Segment definition <name> is not found' (2 affected steps).
6) UpdateEventTrigger, 404 vs 404: $.Message expected 'Event Trigger with name <name> not found', got 'Event trigger with name <name> not found'.
7) CreateEventTrigger: status expected 400, got 404; $.Message expected 'Unsupported object type: _profile', got 'Object type with name _profile not found'; $headers.x-amzn-errortype got 'ResourceNotFoundException'.

(The domain/segment/trigger names quoted above are per-run fixture values filling the template's variable slots; the requirement is the fixed text plus substitution from the request, not these literals.)

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: customer-profiles-batch-get-intent-for-profile-partial-success step task#9 — GET /domains/{DomainName}/intents/DEFAULT on a domain with no intent definition; compare $.Message.
4. Cause 2: customer-profiles-intent-definition-lifecycle step task#12 — DELETE the same path after the definition is deleted.
5. Cause 3: customer-profiles-intent-definition-lifecycle step task#8 — PUT an intent definition whose Intents list repeats PRICE_SENSITIVITY.
6. Cause 4: customer-profiles-intent-types-listed-enable-in-an-intent-definition step task#3 — GET /intent-types?max-results=9.
7. Cause 5: customer-profiles-segment-definition-delete-and-not-found step task#6 — DELETE an already-deleted segment definition.
8. Cause 6: customer-profiles-update-event-trigger-replaces-conditions-and-limits step task#6 — PUT /domains/{d}/event-triggers/{name} for a trigger that was never created.
9. Cause 7: customer-profiles-create-event-trigger-roundtrip step task#5 — POST /domains/{d}/event-triggers/{name} with ObjectTypeName "_profile"; observe 404 ResourceNotFoundException instead of 400 BadRequestException.
