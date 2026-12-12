Issue-Source: trace-sweep-divergence
Issue-Trace: gameliftstreams-disassociate-applications-request-validation
Issue-Step: setup#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: gameliftstreams-disassociate-applications-request-validation
Issue-Shape-Id: com.amazonaws.gameliftstreams#GameLiftStreams
Issue-Key: gameliftstreams|CreateStreamGroup|2xx->2xx|$.LocationStates[*].OnDemandCapacity
Issue-Key: gameliftstreams|GetStreamGroup|2xx->2xx|$.LocationStates[*].OnDemandCapacity
Issue-Finder-Service: com.amazonaws.gameliftstreams#GameLiftStreams
Issue-Trace-Services: com.amazonaws.gameliftstreams#GameLiftStreams
Issue-Commit: e5e9447f28e9fd89d7f9b20d1e3826d2cb3a37f3

# gameliftstreams stream-group LocationStates drops the requested OnDemandCapacity (reported as 0)

> _Note: this issue was identified against the code base at commit `e5e9447f28e9fd89d7f9b20d1e3826d2cb3a37f3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStreamGroup

## Description
Two causes, one root fault: the per-location capacity the caller supplies in CreateStreamGroup's LocationConfigurations is not carried into the stream group's LocationStates, so every LocationState reports OnDemandCapacity as 0 both in the create response and in every later read of that group.

Cause 1 of 2 — CreateStreamGroup (fixture gameliftstreams-disassociate-applications-request-validation, step setup#4).
AWS: Smithy (com.amazonaws.gameliftstreams, CreateStreamGroup, HTTP POST /streamgroups -> 201): input member LocationConfigurations targets a list of LocationConfiguration, whose members LocationName (required), AlwaysOnCapacity and OnDemandCapacity (integer, @range min 0) define "a stream group's stream capacity for a location"; the output member LocationStates targets a list of LocationState, which has its own OnDemandCapacity member (integer, @range min 0) documented as "The streaming capacity that Amazon GameLift Streams can allocate in response to stream requests, and then de-allocate when the session has terminated ... Default is 0 when creating a stream group or adding a location". The default of 0 applies only when the caller specifies no OnDemandCapacity; when a location configuration requests a non-zero on-demand capacity, the LocationState echoed back for that location reports that requested value. In the recording the request configures a location with an on-demand capacity and the recorded 201 response carries that same number in $.LocationStates[0].OnDemandCapacity (recorded value 2).
Emulator: the 201 is returned with the right shape, but $.LocationStates[0].OnDemandCapacity is 0 instead of the requested value — the requested capacity is replaced by the zero default.

Cause 2 of 2 — GetStreamGroup (fixture gameliftstreams-disassociate-applications-request-validation, step task#11).
AWS: Smithy GetStreamGroup (HTTP GET /streamgroups/{Identifier} -> 200) returns the same LocationStates list for the stored group, so a read-back of a group created with a non-zero on-demand capacity reports that capacity, unchanged, until it is altered by UpdateStreamGroup/AddStreamGroupLocations. The recorded 200 shows the created location's requested on-demand capacity (recorded value 2).
Emulator: $.LocationStates[0].OnDemandCapacity is 0 on the read-back as well, confirming the value is lost at persist time rather than only in the create serializer.

Why: a client that provisions a stream group and then checks its capacity — to decide whether the group can serve on-demand stream requests, to drive a scale-up decision, or simply to assert that its own create call took effect — reads 0 on-demand capacity for a location it explicitly configured with capacity. It concludes the request was silently ignored and either re-issues an UpdateStreamGroup/AddStreamGroupLocations it does not need or treats the group as unusable. Nothing else in the response signals the discrepancy, so the error surfaces only as a wrong capacity number.

Fix: the CreateStreamGroup handler's state write and the LocationState projection shared by CreateStreamGroup/GetStreamGroup in the gameliftstreams service crate: copy each LocationConfiguration's OnDemandCapacity (and, symmetrically, AlwaysOnCapacity/TargetIdleCapacity/MaximumCapacity when supplied) into the stored location record and render it from there, applying the zero default only when the member was absent from the request.

No existing open gameliftstreams issue covers this: 20261127T120935Z-gameliftstreams-validationexception-bodies-diverge-from-aws-raw-pattern.md owns the ValidationException body divergences, and the TagResource/UntagResource Content-Length and WebRTC stream-session issues are unrelated response-level faults.

## Evidence
Replay of trace set simparity-wire-aws-v1 (score 82.7%):

1) fixture gameliftstreams-disassociate-applications-request-validation step setup#4, CreateStreamGroup, expected status 201 / actual 201:
   $.LocationStates[0].OnDemandCapacity: value_mismatch (expected 2, got 0)

2) fixture gameliftstreams-disassociate-applications-request-validation step task#11, GetStreamGroup, expected status 200 / actual 200:
   $.LocationStates[0].OnDemandCapacity: value_mismatch (expected 2, got 0)

The status, headers and every other member of both bodies match; only the location's on-demand capacity diverges. The literal 2 is the value the recorded request asked for — the requirement is that the response echo whatever capacity the request configured, not that it be 2.

## Steps to Reproduce
1. POST /streamgroups (CreateStreamGroup) with a Description, StreamClass and LocationConfigurations = [{LocationName: <a supported location>, OnDemandCapacity: N}] for any N > 0.
2. Read $.LocationStates[0].OnDemandCapacity in the 201 response — the emulator returns 0, AWS returns N.
3. GET /streamgroups/{Identifier} (GetStreamGroup) for the group just created and read the same field — the emulator still returns 0, AWS returns N.
Equivalently: replay fixture gameliftstreams-disassociate-applications-request-validation and inspect steps setup#4 and task#11.
