Issue-Source: trace-sweep-divergence
Issue-Trace: connect-prompt-lifecycle
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: connect-prompt-lifecycle connect-quick-connect-phone-destination-lifecycle
Issue-Shape-Id: com.amazonaws.connect#AmazonConnectService
Issue-Key: connect|DescribePrompt|4xx->2xx|$.Message
Issue-Key: connect|DescribePrompt|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connect|DescribePrompt|4xx->2xx|status
Issue-Key: connect|ListPrompts|2xx->2xx|$.PromptSummaryList[*]
Issue-Key: connect|DescribeQuickConnect|4xx->2xx|$.Message
Issue-Key: connect|DescribeQuickConnect|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: connect|DescribeQuickConnect|4xx->2xx|status
Issue-Key: connect|CreatePrompt|4xx->4xx|$.Message
Issue-Key: connect|DescribePrompt|2xx->2xx|$.Prompt.LastModifiedTime
Issue-Key: connect|ListPrompts|2xx->2xx|$.PromptSummaryList[Arn="arn:aws:connect:us-west-2:000000000000:instance/4cd1aa0d-5ae8-497f-901e-e5a6892bcee8/prompt/d2946025-a759-444d-983b-5364e178c6e7"].LastModifiedTime
Issue-Key: connect|DescribeQuickConnect|2xx->2xx|$.QuickConnect.LastModifiedTime
Issue-Finder-Service: com.amazonaws.connect#AmazonConnectService
Issue-Trace-Services: com.amazonaws.connect#AmazonConnectService
Issue-Commit: 8311fed335d0f018aff7905480e6cd65fdf9163f

# connect: prompt and quick-connect lifecycle reads survive delete, and conflict/timestamp fidelity diverges

> _Note: this issue was identified against the code base at commit `8311fed335d0f018aff7905480e6cd65fdf9163f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribePrompt

## Description
This issue bundles 5 net-new causes, all in the connect crate, that share one fault family: the prompt and quick-connect resource lifecycles are not faithfully represented after a write — a delete is accepted but never removes the resource from the store that the read and list paths consult, and the surrounding refusal/serialization fidelity of the same two resources diverges (duplicate-name message wording and the LastModifiedTime timestamp rendering).

Note on existing issues: the open issue "connect: contact-flow and queue mutations are never persisted ..." (20261210T023047Z-connect-contact-flow-and-queue-mutations-are-never.md) covers the SAME delete-is-not-observable shape for CONTACT FLOWS and QUEUES only, and the open issue "connect: input-constraint and not-found refusals carry generic emulator text ..." (20261210T023047Z-connect-input-constraint-and-not-found-refusals-carry.md) covers queue/search refusal text only. Neither covers the prompt or quick-connect resources below; the replay reports these clusters as unowned.

Cause 1 of 5 — DeletePrompt leaves the prompt readable: DescribePrompt answers 200 instead of 404 ResourceNotFoundException.
AWS: Smithy: DeletePrompt -> DELETE /prompts/{InstanceId}/{PromptId}, empty output; DescribePrompt -> GET /prompts/{InstanceId}/{PromptId} returning {Prompt: Prompt}, errors include ResourceNotFoundException (structure with member Message, errorKind client, @httpError 404). Once the prompt is deleted, DescribePrompt on that id answers HTTP 404 ResourceNotFoundException, with the restJson1 error code in the x-amzn-errortype response header and a body carrying Message. The recorded message is "Prompt not found: <PromptId>": the fixed text is "Prompt not found: " and the only variable part is the PromptId taken verbatim from the request URI (the recording's d2946025-a759-444d-983b-5364e178c6e7 is that run's id, not part of the template).
Emulator: DescribePrompt on the deleted prompt answers HTTP 200 with a full Prompt body; the response carries no Message and no x-amzn-errortype header at all.
Why: deletion is unobservable. A client cannot distinguish a live prompt from a deleted one, teardown/idempotency loops that poll for the 404 never terminate, and recreate-after-delete flows see a phantom resource while the 200 on the delete claims success.
Fix: the connect crate's DeletePrompt handler / the prompt state store it must remove or tombstone the record in, plus DescribePrompt's not-found path, which must raise ResourceNotFoundException with the message above.
Traces: connect-prompt-lifecycle#task#12.

Cause 2 of 5 — ListPrompts keeps listing the deleted prompt.
AWS: Smithy: ListPrompts -> GET /prompts-summary/{InstanceId} returning PromptSummaryList (list of PromptSummary: Id, Arn, Name, LastModifiedTime, LastModifiedRegion), paginated. After the instance's only prompt is deleted, AWS returns an empty summary list (no PromptSummaryList entries) for that instance.
Emulator: ListPrompts still returns the deleted prompt as PromptSummaryList[0], fully populated (Id, Arn, Name, LastModifiedTime, LastModifiedRegion) — i.e. the list path reads the same unmutated store as the describe path in cause 1.
Why: an inventory/reconciliation client that enumerates prompts to decide what exists is told a deleted prompt is still present, so cleanup verification and "name is free again" checks both give the wrong answer.
Fix: the connect crate's prompt state store (the delete must be committed) and the ListPrompts handler, which must project only live prompts.
Traces: connect-prompt-lifecycle#task#14.

Cause 3 of 5 — DeleteQuickConnect leaves the quick connect readable: DescribeQuickConnect answers 200 instead of 404 ResourceNotFoundException.
AWS: Smithy: DeleteQuickConnect -> DELETE /quick-connects/{InstanceId}/{QuickConnectId}, empty output; DescribeQuickConnect -> GET /quick-connects/{InstanceId}/{QuickConnectId} returning {QuickConnect: QuickConnect}, errors include ResourceNotFoundException (@httpError 404, member Message). After the delete, DescribeQuickConnect on that id answers HTTP 404 ResourceNotFoundException with the x-amzn-errortype header set and Message "Resource not found" — for this error class the recorded message is entirely fixed text, with no variable part.
Emulator: DescribeQuickConnect on the deleted quick connect answers HTTP 200 with a full QuickConnect body, with no Message and no x-amzn-errortype header.
Why: same client damage as cause 1, on the routing-destination resource: agents' quick-connect lists cannot be reconciled, and a delete that a client confirms by reading back is reported as having not happened.
Fix: the connect crate's DeleteQuickConnect handler / the quick-connect state store, plus DescribeQuickConnect's not-found path (404 ResourceNotFoundException, Message "Resource not found").
Traces: connect-quick-connect-phone-destination-lifecycle#task#9.

Cause 4 of 5 — CreatePrompt's duplicate-name conflict is worded by the emulator, not as AWS words it.
AWS: Smithy: CreatePrompt -> PUT /prompts/{InstanceId} with required Name (CommonNameLength127, @length 1..127) and S3Uri, errors include DuplicateResourceException ("A resource with the specified name already exists.", errorKind client, @httpError 409). Creating a second prompt with a name already in use in the instance is refused HTTP 409 DuplicateResourceException with Message "A prompt with name: <Name> already exists in Amazon Connect": the fixed text is "A prompt with name: " and " already exists in Amazon Connect", and the single variable part is the Name taken verbatim from the request body (the recording's sim2real-probe-prompt-ec4b9c41 is that run's generated name, not part of the template).
Emulator: the status (409) and error class are right, but the Message is emulator-authored: "A prompt with the name <Name> already exists" — "with the name" instead of "with name:", and the " in Amazon Connect" suffix dropped.
Why: clients and test suites that match on the refusal text (the only place the conflicting name is reported) do not recognise the conflict, so duplicate-name handling branches differently against the emulator than against AWS.
Fix: the connect crate's CreatePrompt handler / its duplicate-name validation, where the DuplicateResourceException message is constructed.
Traces: connect-prompt-lifecycle#task#9.

Cause 5 of 5 — Prompt/PromptSummary/QuickConnect LastModifiedTime is serialized in a form AWS does not emit.
AWS: Smithy: Prompt.LastModifiedTime, PromptSummary.LastModifiedTime and QuickConnect.LastModifiedTime all target Timestamp ("The timestamp when this resource was last modified"); connect is restJson1, so the member is serialized as epoch seconds. Recorded behavior only for the precision: the corpus asserts the SHAPE of this member rather than a literal value, and the emulator's value fails that shape assertion, so AWS's rendering of an epoch-seconds timestamp differs in form from the emulator's, not merely in the instant it names. Hypothesis: AWS renders epoch-seconds timestamps at whole-second/millisecond precision (its timestamps come from a millisecond-resolution clock), whereas the emulator emits a float carrying sub-millisecond digits.
Emulator: these members are serialized as a float with microsecond-level fractional digits, e.g. 1797137011.8150098 (DescribePrompt and ListPrompts) and 1797137084.9337144 (DescribeQuickConnect) — a numeric form the shape assertion for an AWS epoch-seconds timestamp rejects.
Why: a client that round-trips or compares this field (checking a resource changed, feeding the value back as a timestamp, or asserting the response matches the AWS timestamp form) sees a value shaped unlike anything AWS returns; strict deserializers and digest/fingerprint comparisons over the response body diverge.
Fix: the timestamp rendering used by the Prompt, PromptSummary and QuickConnect output serializers in the connect crate (emit the epoch-seconds timestamp at the precision AWS uses rather than the raw clock float). The per-run instant itself is NOT the finding — only the serialized form.
Traces: connect-prompt-lifecycle#task#7 (DescribePrompt), connect-prompt-lifecycle#task#8 (ListPrompts), connect-quick-connect-phone-destination-lifecycle#task#4 (DescribeQuickConnect).

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up; 7 unowned divergence clusters, all service=connect):

1) connect-prompt-lifecycle#task#12 DescribePrompt (after DeletePrompt) — expected 404, got 200:
   status: expected 404, got 200
   $.Message: missing (expected 'Prompt not found: <PromptId>', got None)
   $headers.x-amzn-errortype: missing (expected an error type, got None)

2) connect-prompt-lifecycle#task#14 ListPrompts (after DeletePrompt) — expected 200, got 200:
   $.PromptSummaryList[0]: unexpected_present (expected None, got {'Id': '<PromptId>', 'Arn': 'arn:aws:connect:<region>:<account>:instance/<InstanceId>/prompt/<PromptId>', 'Name': '<prompt name>', 'LastModifiedTime': <float>, 'LastModifiedRegion': '<region>'})

3) connect-quick-connect-phone-destination-lifecycle#task#9 DescribeQuickConnect (after DeleteQuickConnect) — expected 404, got 200:
   status: expected 404, got 200
   $.Message: missing (expected 'Resource not found', got None)
   $headers.x-amzn-errortype: missing (expected an error type, got None)

4) connect-prompt-lifecycle#task#9 CreatePrompt (duplicate name) — expected 409, got 409:
   $.Message: expected 'A prompt with name: <Name> already exists in Amazon Connect', got 'A prompt with the name <Name> already exists'

5) connect-prompt-lifecycle#task#7 DescribePrompt — expected 200, got 200:
   $.Prompt.LastModifiedTime: value_mismatch (expected '<shaped-not-asserted>', got 1797137011.8150098)

6) connect-prompt-lifecycle#task#8 ListPrompts — expected 200, got 200:
   $.PromptSummaryList[Arn="...:instance/<InstanceId>/prompt/<PromptId>"].LastModifiedTime: value_mismatch (expected '<shaped-not-asserted>', got 1797137011.8150098)

7) connect-quick-connect-phone-destination-lifecycle#task#4 DescribeQuickConnect — expected 200, got 200:
   $.QuickConnect.LastModifiedTime: value_mismatch (expected '<shaped-not-asserted>', got 1797137084.9337144)

Model basis (services/service-com-amazonaws-connect-amazonconnectservice/smithy-model/com-amazonaws-connect-amazonconnectservice.json): DeletePrompt/DescribePrompt/ListPrompts/CreatePrompt and DeleteQuickConnect/DescribeQuickConnect bindings and error lists as cited per cause; ResourceNotFoundException @httpError 404 (member Message); DuplicateResourceException @httpError 409 (member Message); Prompt/PromptSummary/QuickConnect LastModifiedTime -> Timestamp.

## Steps to Reproduce
1. CreatePrompt(InstanceId=<id>, Name=<n>, S3Uri=s3://<bucket>/<key>) -> 200 {PromptId, PromptARN}.
2. DescribePrompt(InstanceId, PromptId) -> 200: observe $.Prompt.LastModifiedTime rendered as a microsecond-precision float (cause 5).
3. ListPrompts(InstanceId) -> 200: the summary's LastModifiedTime has the same form (cause 5).
4. CreatePrompt(InstanceId, Name=<n> again, S3Uri=...): expect 409 DuplicateResourceException with Message 'A prompt with name: <n> already exists in Amazon Connect'; observe 409 with 'A prompt with the name <n> already exists' (cause 4).
5. DeletePrompt(InstanceId, PromptId) -> 200.
6. DescribePrompt(InstanceId, PromptId): expect 404 ResourceNotFoundException, x-amzn-errortype set, Message 'Prompt not found: <PromptId>'; observe 200 with a full Prompt body (cause 1).
7. ListPrompts(InstanceId): expect an empty PromptSummaryList; observe the deleted prompt still listed as PromptSummaryList[0] (cause 2).
8. CreateQuickConnect(InstanceId, Name=<q>, QuickConnectConfig=<PHONE_NUMBER destination>) -> 200, then DescribeQuickConnect(InstanceId, QuickConnectId) -> 200 (LastModifiedTime form as in cause 5).
9. DeleteQuickConnect(InstanceId, QuickConnectId) -> 200, then DescribeQuickConnect(InstanceId, QuickConnectId): expect 404 ResourceNotFoundException with Message 'Resource not found'; observe 200 with a full QuickConnect body (cause 3).
