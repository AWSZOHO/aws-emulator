Issue-Source: trace-sweep-divergence
Issue-Trace: rolesanywhere-profile-created-updated-utc-date-time
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rolesanywhere-profile-created-updated-utc-date-time
Issue-Shape-Id: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Key: rolesanywhere|ListProfiles|2xx->2xx|$.profiles[name="sim2real-probe-rolesanywhere-ts-c55402ed"].tipConfiguration
Issue-Finder-Service: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Trace-Services: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Commit: fcf73b9ecb6d26be4cf855a2b3f128737afbb1ba

# rolesanywhere ListProfiles element omits tipConfiguration in profiles list

> _Note: this issue was identified against the code base at commit `fcf73b9ecb6d26be4cf855a2b3f128737afbb1ba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProfiles

## Description
The emulator's ListProfiles response projects each profile without the `tipConfiguration` member, so the enumeration view of a profile is missing its trusted-identity-propagation (TIP) block. The HTTP status and every other member of the listed profile match the recording; only this one structure is absent. There is ONE cause in this issue.

Cause 1 of 1: ListProfiles (fixture rolesanywhere-profile-created-updated-utc-date-time, step task#5).

AWS: Smithy — ListProfiles GET /profiles, success code 200 (codeDefaulted), readonly, paginated with items=profiles; output shape ListProfilesResponse with member `profiles` targeting the list ProfileDetails, whose element is ProfileDetail ("The state of the profile after a read or write operation."). ProfileDetail declares member `tipConfiguration` targeting TipConfiguration, documented as "The trusted identity propagation (TIP) settings of the profile." TipConfiguration has an @required member `status` (TipStatus: ENABLED | DISABLED — "ENABLED – Sessions from the profile include the aws:OriginIdentity condition keys. DISABLED – Sessions from the profile don't include these keys."), plus optional `subjectType` (TipSubjectType) and `subjectSource` (TipSubjectSource, whose docs mark `x509Subject/CN` as "(default)"). Because the listed element is the full ProfileDetail shape — not a reduced summary — every element AWS returns carries the block. Recorded behavior: for a profile created WITHOUT any tipConfiguration in the request, the listed element still carries {"status": "DISABLED", "subjectSource": "x509Subject/CN"} with `subjectType` unset, i.e. the structure is materialized with TIP off and the documented default subject source rather than omitted. The enum tokens DISABLED and x509Subject/CN are fixed model values; the profile name, profileId, ARNs and timestamps in the recording are per-run values and are not requirements.

Emulator: returns 200 and the profile IS present in `$.profiles`, but that element has no `tipConfiguration` key at all. Replay detail: `$.profiles[name="<generated probe name>"].tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)`. No status divergence (expected 200 / actual 200) and no error code involved.

Why: a client that enumerates profiles to find which ones have TIP enabled — e.g. to audit which profiles vend sessions carrying `aws:OriginIdentity` condition keys — gets no TIP data for any profile and cannot distinguish "TIP disabled" from "field not returned". SDKs that model `status` as required inside a present structure break on dereference, and the natural fallback (GetProfile per listed profile) is broken the same way. Infrastructure tools that list profiles and feed them back into an update silently drop the TIP settings.

Fix: the ListProfiles handler's element projection — it must serialize each profile through the same complete ProfileDetail serializer the scalar profile paths use instead of a reduced summary form, and the stored profile state must carry a TipConfiguration (from the request when supplied, otherwise defaulted to status=DISABLED, subjectSource=x509Subject/CN, subjectType unset) for that serializer to emit.

Related open issue, which does NOT cover this: `20261209T112514Z-rolesanywhere-profiledetail-omits-tipconfiguration-on-every-profile-response.md` describes the same family of omission and names ListProfiles among its causes, but its recorded replay key for the list path is pinned to a per-run generated probe name (`$.profiles[name="sim2real-probe-rolesanywhere-ts-e3897b82"].tipConfiguration`) that does not match this replay's generated name (`...-c55402ed`), so the list-path divergence is reported as unowned by the replay and carries no live replay key. This issue supplies that key so the ListProfiles element projection is actually re-replayed and verified; its CreateProfile, GetProfile and DeleteProfile causes remain owned by that issue and are not duplicated here.

## Evidence
Replay of fixture `rolesanywhere-profile-created-updated-utc-date-time` (trace set simparity-wire-aws-v1), step task#5, operation ListProfiles, verdict=mismatch, divergence_key `service=rolesanywhere|ListProfiles|status=200->200|keys=$.profiles[name="..."].tipConfiguration`, owned_by: [] (no open issue carries this replay key).

Expected status 200 / actual status 200 — the divergence is purely in the response body.

Detail as reported by the replay:
  $.profiles[name="<generated probe name>"].tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)

Expected (AWS): each element of `profiles` contains a `tipConfiguration` object; for a profile created with no TIP settings in the request it is {"status": "DISABLED", "subjectSource": "x509Subject/CN"} with `subjectType` absent. `status` is @required inside that structure.

Actual (emulator): the `tipConfiguration` key is absent from the listed profile element; all other members of the element matched.

Model citations (services/service-com-amazonaws-rolesanywhere-rolesanywhere/smithy-model/com-amazonaws-rolesanywhere-rolesanywhere.json): ListProfiles http GET /profiles code 200 codeDefaulted, output_shape ListProfilesResponse, paginated items=profiles; ListProfilesResponse.profiles -> ProfileDetails (list of ProfileDetail); ProfileDetail.tipConfiguration -> TipConfiguration, doc "The trusted identity propagation (TIP) settings of the profile."; TipConfiguration.status @required -> TipStatus {ENABLED, DISABLED}; TipConfiguration.subjectSource -> TipSubjectSource, doc "x509Subject/CN (default)"; TipConfiguration.subjectType -> TipSubjectType.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout.
2. Replay wire fixture `rolesanywhere-profile-created-updated-utc-date-time` from trace set simparity-wire-aws-v1 and watch step task#5 (ListProfiles).
3. Equivalently, by hand against the emulator's rolesanywhere endpoint:
   a. POST /profiles with a body carrying `name` (1-255 chars, ^[ a-zA-Z0-9-_]*$) and a non-empty `roleArns` list, and NO `tipConfiguration`. Note the returned profileId.
   b. GET /profiles. Observe 200 and locate the element whose `name` matches (a): its `tipConfiguration` key is absent. AWS returns that element with {"status":"DISABLED","subjectSource":"x509Subject/CN"}.
4. Repeat (a) passing an explicit `tipConfiguration` of {"status":"ENABLED","subjectSource":"x509SAN/URI"} and confirm GET /profiles still omits the member for that profile, i.e. the list projection has no `tipConfiguration` field at all rather than defaulting it away.
