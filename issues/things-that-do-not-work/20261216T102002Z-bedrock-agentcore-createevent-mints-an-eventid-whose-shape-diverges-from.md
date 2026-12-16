Issue-Source: trace-sweep-divergence
Issue-Trace: memory-sessions-listed-and-records-retrieved
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: memory-sessions-listed-and-records-retrieved
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|CreateEvent|2xx->2xx|$.event.eventId
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 07251ee45a2b2e9471cdaf356dc85fdc1cfac886

# CreateEvent mints an eventId whose shape diverges from AWS's AgentCore event id

> _Note: this issue was identified against the code base at commit `07251ee45a2b2e9471cdaf356dc85fdc1cfac886`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEvent

## Description
1 cause.

Cause 1 of 1: the `eventId` minted for a short-term AgentCore Memory event does not have the shape AWS's event ids have, so the recorded 201 body's shape assertion on `$.event.eventId` fails.

AWS: Smithy: `CreateEvent` -> 201, output member `event` (shape `Event`, required); `Event.eventId` is REQUIRED and targets `com.amazonaws.bedrockagentcore#EventId`, a string with @pattern `^[0-9]+#[a-fA-F0-9]+$` ("The unique identifier of the event"). The pattern alone fixes only the two components and the `#` separator; the WIDTH and padding of each component are not in the model, so for those this is recorded behavior only: the recorded CreateEvent 201 carries an eventId whose value is per-run and is therefore asserted by SHAPE, and the emulator's value fails that shape assertion. AWS's published AgentCore event ids render the decimal component as a FIXED-WIDTH, ZERO-PADDED epoch-millisecond value followed by a short lowercase hexadecimal discriminator (documented examples read like `0000001747859275000#9f3a5b2c`), which is what makes an eventId sort chronologically as a plain string. Hypothesis: the shape assertion is failing on exactly that — the decimal component's zero-padded fixed width and the hex component's width — because that is the only respect in which the emulator's value differs from the pattern-conformant recorded form.

Emulator: `CreateEvent` answers 201 with `$.event.eventId` of the form `<unpadded epoch millis>#<16 lowercase hex digits>`, e.g. a value shaped like `1797416113781#ddca6e9eeae2f45d`: the decimal component is the raw, unpadded millisecond count (13 digits at present) and the discriminator is a 16-hex-digit digest. (The literal millisecond value and digest of any one run are per-run values and are not the requirement; the widths and the absence of zero padding are.) The same id form is reused for `IngestData` content ids, so both planes publish it.

Why: the eventId is the only identity an event carries — it is what `GetEvent`, `DeleteEvent`, `ListEvents` pagination and `MessageMetadata` address an event by. A client that validates the id's shape, stores it in a fixed-width column, or relies on AWS's zero-padded decimal component to order events lexicographically by id gets a different ordering and different parse results against the emulator than against AWS: with an unpadded decimal, any future widening of the millisecond count re-orders ids, and ids of differing decimal width compare in the wrong order.

Fix: the event-id mint in the bedrock-agentcore memory state (the helper `CreateEvent`'s handler calls to mint `StoredEvent.event_id`), plus the discriminator width constant it cuts the digest to — not the handler's control flow, which is otherwise correct.

Traces: memory-sessions-listed-and-records-retrieved#task#4 (and the same cluster's task#5).

No open issue covers this: the bedrock-agentcore-control issue 20261209T100707Z-bedrock-agentcore-control-response-bodies-omit-modeled-members-and-mis-shape.md reports mis-shaped values on the CONTROL plane (the API-key secret ARN) and does not name `CreateEvent` or `eventId`, and this replay step reports no owning issue.

## Evidence
Replay of simparity-wire-aws-v1, fixture `memory-sessions-listed-and-records-retrieved`, step `task#4` (CreateEvent), expected status 201, actual status 201:

  $.event.eventId: value_mismatch (expected '<shaped-not-asserted>', got '1797416113781#ddca6e9eeae2f45d')

The same cluster also covers step `task#5` (affected_count 2). Expected: an eventId of the shape AWS records — a zero-padded fixed-width decimal epoch-millisecond component, `#`, then a short lowercase hex discriminator, matching EventId's @pattern `^[0-9]+#[a-fA-F0-9]+$`. Actual: `<13-digit unpadded epoch millis>#<16 hex digits>`, which satisfies the pattern but not the recorded shape. The digits of any single run (`1797416113781`, `ddca6e9eeae2f45d`) are per-run values; the component widths and the missing zero padding are the divergence.

Source of the emulator behavior: the memory state's event-id mint formats `{millis}#{discriminator}` from the raw `SystemTime::now()` millisecond count and truncates the derived-id digest to a 16-hex-digit discriminator width.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture `memory-sessions-listed-and-records-retrieved`, step `task#4` (CreateEvent on an existing AgentCore Memory container, POST /memories/{memoryId}/events).
3. Read `$.event.eventId` in the 201 body: it is `<unpadded epoch millis>#<16 hex digits>` rather than AWS's zero-padded fixed-width decimal plus short hex discriminator, so the step's shape assertion on that member fails.
4. Step `task#5` of the same fixture (a second CreateEvent) diverges identically.
