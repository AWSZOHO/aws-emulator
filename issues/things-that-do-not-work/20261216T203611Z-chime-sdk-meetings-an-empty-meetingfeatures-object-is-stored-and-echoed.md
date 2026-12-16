Issue-Source: trace-sweep-divergence
Issue-Trace: chime-sdk-meetings-create-meeting-empty-features-object-omits-features
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: chime-sdk-meetings-create-meeting-empty-features-object-omits-features
Issue-Shape-Id: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.MeetingFeatures
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.MeetingFeatures
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Trace-Services: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: f48b7e73ca83953660ff517423ed4292503cc093

# An empty MeetingFeatures object is stored and echoed as MeetingFeatures:{} instead of being omitted from the Meeting

> _Note: this issue was identified against the code base at commit `f48b7e73ca83953660ff517423ed4292503cc093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMeeting

## Description
A CreateMeeting request that carries `MeetingFeatures` as an EMPTY JSON object (`"MeetingFeatures": {}`, i.e. none of Audio/Video/Content/Attendee present) configures no meeting feature at all. AWS treats such a request as naming no feature configuration: the minted meeting carries no `MeetingFeatures`, so neither the create response nor any later read of that meeting serializes the member. The emulator instead keeps the empty structure as a present member and serializes `"MeetingFeatures": {}` into every projection of that meeting. There are 2 causes in this bundle — the create response and the read-back — and both must be closed before submitting. Neither of the two open chime-sdk-meetings issues covers this (20261214T133917Z-chime-sdk-meetings-createmeeting-maintainability--r2 is about the UUID bit-masks in state::guid_from; 20261214T181402Z-chime-sdk-meetings-createmeeting-wrong-behavior--r3 is about the meeting ARN not being published to the shared tag directory).

Cause 1 of 2: CreateMeeting echoes MeetingFeatures:{} for a request whose MeetingFeatures object is empty.
AWS: CreateMeeting returns HTTP 200 with a `Meeting` whose `MeetingFeatures` member is ABSENT when the request's `MeetingFeatures` object configures nothing. Smithy: `CreateMeetingRequest$MeetingFeatures` targets `MeetingFeaturesConfiguration`, an optional structure whose four members (`Audio`, `Video`, `Content`, `Attendee`) are all optional and none of which is `@required` or carries a `@default`; `Meeting$MeetingFeatures` is likewise an optional member documented as "The features available to a meeting, such as echo reduction." The model therefore states no value for a configuration that names nothing, and the wire shape of the success response for that case is recorded behavior only: the recording shows the `Meeting` object with no `MeetingFeatures` key, status 200.
Emulator: status 200 (matching), but the response body carries `$.Meeting.MeetingFeatures` as `{}` where AWS has no such key — replay reports `$.Meeting.MeetingFeatures: type_mismatch (expected None, got {})`.
Why: a client that branches on the PRESENCE of `MeetingFeatures` (the SDKs model it as an optional/nullable structure) sees a feature configuration where AWS reports none. Code that writes `if meeting.meeting_features is not None: ...` and then reads `meeting_features.audio`/`.video`/`.content`/`.attendee` takes a branch it never takes against AWS, and a client that round-trips the returned `Meeting` into a later request now sends an empty features object where it previously sent nothing. Response-equality checks and recorded-shape assertions against the create response also fail.
Fix: the create path's meeting-record construction and the member's projection — `create_meeting` in services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state/meeting_creation.rs stores `meeting_features: request.meeting_features` verbatim, so a `MeetingFeaturesConfiguration` with all four members `None` is stored as `Some(..)` and projected as a present, empty object. A configuration that names no axis must be stored as no configuration (or dropped at projection time), which also keeps `video_max_resolution`/`content_max_resolution`/`attendee_ceiling` in src/state.rs reading the same documented defaults for it as they do for an absent member. The same construction serves CreateMeetingWithAttendees, so fixing it there fixes both creates.
Traces: chime-sdk-meetings-create-meeting-empty-features-object-omits-features#task#1.

Cause 2 of 2: GetMeeting reads the same meeting back with MeetingFeatures:{}.
AWS: GetMeeting returns HTTP 200 with the `Meeting` as created; for a meeting created with an empty features object the `MeetingFeatures` member is ABSENT from the read-back too. Smithy: `GetMeeting` output is the same `Meeting` shape (`GetMeetingResponse$Meeting`), GET /meetings/{MeetingId}, success 200. Recorded behavior only for the absent member, as above.
Emulator: status 200, body carries `$.Meeting.MeetingFeatures` as `{}` — replay reports `$.Meeting.MeetingFeatures: type_mismatch (expected None, got {})`.
Why: the divergence is persistent, not just an artifact of the create response: every later reader of that meeting sees a features configuration AWS never reports, so a client that re-reads a meeting to decide whether features were configured gets the wrong answer for the whole life of the meeting.
Fix: the stored record, not the GetMeeting handler — GetMeeting projects the stored `Meeting` through `StoredMeeting::announced_meeting`, so it reports whatever the create persisted. Correcting the create-time normalization (Cause 1) removes it here; if normalization is instead done at projection time it must be applied in the shared projection so every reader of a meeting agrees.
Traces: chime-sdk-meetings-create-meeting-empty-features-object-omits-features#task#2.

## Evidence
Replay of fixture `chime-sdk-meetings-create-meeting-empty-features-object-omits-features` (trace set simparity-wire-aws-v1), 2 mismatched steps out of 98 replayed:

- step task#1, CreateMeeting: expected status 200, actual status 200; body detail `$.Meeting.MeetingFeatures: type_mismatch (expected None, got {})`. divergence_key `service=chime-sdk-meetings|CreateMeeting|status=200->200|keys=$.Meeting.MeetingFeatures`.
- step task#2, GetMeeting: expected status 200, actual status 200; body detail `$.Meeting.MeetingFeatures: type_mismatch (expected None, got {})`. divergence_key `service=chime-sdk-meetings|GetMeeting|status=200->200|keys=$.Meeting.MeetingFeatures`.

Expected (AWS, recorded): the `Meeting` object has NO `MeetingFeatures` key.
Actual (emulator): the `Meeting` object has `"MeetingFeatures": {}`.

Status and error code are not in dispute for either step (both 200, no error); the divergence is the presence of an empty `MeetingFeatures` object in the success body. Neither step carries a `stub_path` or an `owned_by` owner.

Model evidence: smithy_query(query="operation", operation="CreateMeeting,GetMeeting") — CreateMeeting POST /meetings -> 200, output `Meeting`; GetMeeting GET /meetings/{MeetingId} -> 200, output `Meeting`. smithy_query(query="shape", shape="Meeting,MeetingFeaturesConfiguration") — `Meeting$MeetingFeatures` optional, targets `MeetingFeaturesConfiguration`, whose members `Audio`/`Video`/`Content`/`Attendee` are all optional with no defaults.

Code evidence: services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/src/state/meeting_creation.rs:114 stores `meeting_features: request.meeting_features` as supplied (the doc comment at lines 57-61 states the member is deliberately not filled in with the documented resolution defaults, but says nothing about a configuration that names nothing); src/ops/create_meeting.rs:302 projects the response from that stored record via `created.announced_meeting(ctx)`, and GetMeeting reads the same record back.

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay fixture `chime-sdk-meetings-create-meeting-empty-features-object-omits-features` from trace set simparity-wire-aws-v1 (replay_wire_corpus()).
3. Step task#1 sends CreateMeeting (POST /meetings) with the required `ClientRequestToken`, `ExternalMeetingId` and `MediaRegion` plus `"MeetingFeatures": {}` — an object naming none of Audio/Video/Content/Attendee. Observe the 200 body: AWS's recorded `Meeting` has no `MeetingFeatures` key, the emulator's carries `"MeetingFeatures": {}`.
4. Step task#2 sends GetMeeting (GET /meetings/{MeetingId}) for the meeting just created. Observe the same extra `"MeetingFeatures": {}` in the 200 body, confirming the empty structure was persisted rather than only echoed.
5. Both steps are reported as `mismatch` with detail `$.Meeting.MeetingFeatures: type_mismatch (expected None, got {})`.
