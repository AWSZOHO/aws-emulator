Issue-Source: trace-sweep-divergence
Issue-Trace: batch-create-attendee-refused-entry-refuses-whole-batch
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: batch-create-attendee-refused-entry-refuses-whole-batch batch-create-attendee-repeated-entry-refused-present-user-kept chime-sdk-meetings-batch-create-attendee-invalid-item-refuses-whole-batch chime-sdk-meetings-batch-update-capabilities-except-content-without-video-rejected chime-sdk-meetings-get-meeting-reflects-media-region-and-features chime-sdk-meetings-list-attendees-invalid-paging-input-rejected chime-sdk-meetings-stop-meeting-transcription-malformed-meeting-id-rejected chime-sdk-meetings-get-meeting-non-guid-id-validation-error
Issue-Shape-Id: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Key: chime-sdk-meetings|CreateMeeting|2xx->2xx|$.Meeting.TenantIds
Issue-Key: chime-sdk-meetings|GetMeeting|2xx->2xx|$.Meeting.TenantIds
Issue-Finder-Service: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Trace-Services: com.amazonaws.chimesdkmeetings#ChimeMeetingsSDKService
Issue-Commit: fb98ee877f3c4f900f467255e441a667e5f0a6cc

# Meeting.TenantIds omitted instead of serialized as an empty list

> _Note: this issue was identified against the code base at commit `fb98ee877f3c4f900f467255e441a667e5f0a6cc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateMeeting

## Description
Every route that projects the chime-sdk-meetings `Meeting` structure onto the wire drops the `TenantIds` member when the meeting carries no tenant ids, where AWS emits it as a present, empty JSON array. The same projection is shared by the create route and the read route, so the defect shows up identically on both; it is ONE fault with 2 causes, both of which must be closed.

Cause 1 of 2 — CreateMeeting (fixture batch-create-attendee-refused-entry-refuses-whole-batch, step setup#1):
  AWS: Smithy: operation CreateMeeting returns CreateMeetingResponse.Meeting -> com.amazonaws.chimesdkmeetings#Meeting, whose member `TenantIds` targets TenantIdList (type list, @length min 1 max 5, member TenantId @length 2..256, @pattern ^(?!.*?(.)\1{3})[-_!@#$a-zA-Z0-9]*$). The member is not required, but the recorded AWS response for a CreateMeeting call that supplied no TenantIds serializes it as `"TenantIds": []` — the key is present with an empty array, HTTP 200. Recorded behavior shows the member is always materialized on the Meeting projection regardless of whether tenants were requested.
  Emulator: HTTP 200 with the correct status, but `$.Meeting.TenantIds` is absent from the JSON body entirely (replay detail: "$.Meeting.TenantIds: missing (expected [], got None)"). No other member of the cluster diverges — status and all sibling members match.
  Why: a client that reads the field without a null guard (or that compares the deserialized Meeting against an expected value) sees `None`/`undefined` rather than an empty collection. Code that iterates `meeting.tenantIds` directly, or that round-trips a created Meeting back into a request or a stored record, breaks or silently loses the distinction between "no tenants" and "field not returned". It also makes a create response structurally unequal to the same meeting read back from AWS.
  Fix: the chime-sdk-meetings Meeting-to-wire serializer / response projection shared by the meeting routes — the empty list must be emitted rather than skipped (an empty Vec must not be treated as an omitted optional member when building the `Meeting` JSON object).
  Traces: batch-create-attendee-refused-entry-refuses-whole-batch#setup#1 (representative); also batch-create-attendee-repeated-entry-refused-present-user-kept#setup#1, chime-sdk-meetings-batch-create-attendee-invalid-item-refuses-whole-batch#setup#1, chime-sdk-meetings-batch-update-capabilities-except-content-without-video-rejected#setup#1, chime-sdk-meetings-get-meeting-reflects-media-region-and-features#task#1, chime-sdk-meetings-list-attendees-invalid-paging-input-rejected#setup#1, chime-sdk-meetings-stop-meeting-transcription-malformed-meeting-id-rejected#setup#1 (7 steps in the cluster).

Cause 2 of 2 — GetMeeting (fixture chime-sdk-meetings-get-meeting-non-guid-id-validation-error, step task#2):
  AWS: Smithy: operation GetMeeting returns GetMeetingResponse.Meeting -> the same com.amazonaws.chimesdkmeetings#Meeting shape with member `TenantIds` -> TenantIdList. The recorded AWS GetMeeting response for a meeting created without tenant ids is HTTP 200 carrying `"TenantIds": []`, so the read route reports the same empty array the create route does.
  Emulator: HTTP 200, body omits `$.Meeting.TenantIds` (replay detail: "$.Meeting.TenantIds: missing (expected [], got None)").
  Why: a read-back of a meeting is not shape-equal to what AWS serves, so a client cannot rely on the member being present after a create/read round-trip; the "no tenants" case is indistinguishable from "server did not report tenants".
  Fix: same component as cause 1 — the shared Meeting response projection used by the GetMeeting handler; fixing it in one place should close both causes, but both must be re-replayed.
  Traces: chime-sdk-meetings-get-meeting-non-guid-id-validation-error#task#2 (representative); also chime-sdk-meetings-get-meeting-reflects-media-region-and-features#task#2, chime-sdk-meetings-stop-meeting-transcription-malformed-meeting-id-rejected#task#5 (3 steps in the cluster).

No open issue covers this. The closest filed items are chime-sdk-identity "ListTagsForResource omits the Tags member for a resource with no tags instead of returning an empty list" (same class of empty-collection omission, but a different service and operation) and the chime-sdk-meetings issues on UpdateAttendeeCapabilities error ordering and CreateMeeting MeetingFeatures validation, neither of which touches Meeting.TenantIds serialization. The replay reported no owning issue and no blocking stub for either cluster.

## Evidence
Replay of simparity-wire-aws-v1 (93 steps, 83 passed, 10 mismatched, score 89.2%). Both divergence clusters report verdict=mismatch with expected_status 200 and actual_status 200 — only the body differs.

Cause 1 — divergence_key service=chime-sdk-meetings|CreateMeeting|status=200->200|keys=$.Meeting.TenantIds
  Expected (AWS, recorded): 200, response body $.Meeting.TenantIds == [] (member present, empty array)
  Actual (emulator):        200, $.Meeting.TenantIds missing (None)
  detail: "$.Meeting.TenantIds: missing (expected [], got None)"
  affected_count: 7

Cause 2 — divergence_key service=chime-sdk-meetings|GetMeeting|status=200->200|keys=$.Meeting.TenantIds
  Expected (AWS, recorded): 200, response body $.Meeting.TenantIds == [] (member present, empty array)
  Actual (emulator):        200, $.Meeting.TenantIds missing (None)
  detail: "$.Meeting.TenantIds: missing (expected [], got None)"
  affected_count: 3

Model evidence (smithy_query, services/service-com-amazonaws-chimesdkmeetings-chimemeetingssdkservice/smithy-model/com-amazonaws-chimesdkmeetings-chimemeetingssdkservice.json): com.amazonaws.chimesdkmeetings#Meeting member TenantIds -> TenantIdList (list, @length 1..5; member TenantId @length 2..256, pattern ^(?!.*?(.)\1{3})[-_!@#$a-zA-Z0-9]*$). No status or error code diverges here — the requirement at issue is the presence of the member, not any message text.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay fixture `batch-create-attendee-refused-entry-refuses-whole-batch`, step `setup#1` — a CreateMeeting with no TenantIds in the request. Inspect the 200 response body: `$.Meeting.TenantIds` is absent; AWS returns it as `[]`.
3. Cause 2: replay fixture `chime-sdk-meetings-get-meeting-non-guid-id-validation-error`, step `task#2` — a GetMeeting for a meeting created without tenant ids. Inspect the 200 response body: `$.Meeting.TenantIds` is absent; AWS returns it as `[]`.
4. Both causes must be re-replayed after the fix (10 steps total across the two clusters), since one shared projection feeds both routes but each route is exercised separately.
