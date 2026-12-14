Issue-Source: trace-sweep-divergence
Issue-Trace: rolesanywhere-profile-created-updated-utc-date-time
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rolesanywhere-profile-created-updated-utc-date-time
Issue-Shape-Id: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Key: rolesanywhere|ListProfiles|2xx->2xx|$.profiles[name="sim2real-probe-rolesanywhere-ts-64dde5e5"].tipConfiguration
Issue-Finder-Service: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Trace-Services: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Commit: cda4b90777f3f1604b4ab0ecf6de94c63e027242

# rolesanywhere ListProfiles elements omit tipConfiguration in profiles list

> _Note: this issue was identified against the code base at commit `cda4b90777f3f1604b4ab0ecf6de94c63e027242`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProfiles

## Description
The emulator's ListProfiles response projects each profile without its `tipConfiguration` member, so an enumeration of profiles carries no trusted-identity-propagation (TIP) settings at all. The HTTP status and every other member of each listed profile match the recording; only this one structure is absent. There is ONE cause in this issue.

Cause 1 of 1: ListProfiles (fixture rolesanywhere-profile-created-updated-utc-date-time, step task#5).
AWS: Smithy — ListProfiles GET /profiles, success code 200 (codeDefaulted), output shape ListProfilesResponse with member `profiles` targeting ProfileDetails, a list of ProfileDetail; paginated items=profiles. ProfileDetail declares member `tipConfiguration` targeting TipConfiguration, documented "The trusted identity propagation (TIP) settings of the profile." TipConfiguration.status is @required (enum TipStatus: ENABLED | DISABLED); TipConfiguration.subjectSource targets TipSubjectSource (enum values x509SAN/URI, x509Subject/CN) whose docs mark `x509Subject/CN` as "(default)"; TipConfiguration.subjectType is optional. Because ListProfiles returns the same full ProfileDetail shape as the scalar read/write paths, every listed element carries the TIP block — it is not a reduced summary shape. Recorded behavior for a profile created with no `tipConfiguration` in the request: the listed element carries {"status": "DISABLED", "subjectSource": "x509Subject/CN"} with `subjectType` unset, i.e. TIP settings are always materialized, not conditional on the create request supplying them. The enum tokens DISABLED and x509Subject/CN are fixed model values; the profile name, profileId, ARNs and timestamps in the recording are per-run values and are not requirements.
Emulator: returns 200 and the profile IS present in `$.profiles`, but that element has no `tipConfiguration` key. Replay detail: "$.profiles[name=\"<generated probe name>\"].tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)". No status or error-code divergence: expected 200 / actual 200.
Why: a client that enumerates profiles to discover which ones have TIP enabled (so that sessions vended from them carry the `aws:OriginIdentity` condition keys) gets no TIP data for any profile and cannot filter or audit from the list at all. SDKs that model `status` as required inside a present TipConfiguration cannot distinguish "TIP disabled" from "field not returned", and an infrastructure tool that reads the list and writes the profiles back drops the TIP settings. The documented fallback — a GetProfile per listed profile — is broken in the same way, so the whole enumeration-driven workflow fails.
Fix: the ListProfiles handler's per-element profile projection, which must serialize the complete ProfileDetail (the same serializer the scalar CreateProfile/GetProfile/DeleteProfile paths use) rather than a reduced summary form; this depends on the stored profile state modelling a TipConfiguration (from the request when supplied, otherwise defaulted to status=DISABLED with subjectSource=x509Subject/CN and subjectType unset).
Traces: rolesanywhere-profile-created-updated-utc-date-time#task#5.

Related open issue, which does NOT cover this step: `20261209T112514Z-rolesanywhere-profiledetail-omits-tipconfiguration-on-every-profile-response` describes the same ProfileDetail gap and does carry a ListProfiles key, but that key is pinned to a previous run's generated probe name (`sim2real-probe-rolesanywhere-ts-e3897b82`) while this replay's element key is `sim2real-probe-rolesanywhere-ts-64dde5e5`, so the replay step task#5 is not owned by it and would be closed unrun. The CreateProfile (task#3), GetProfile (task#4) and DeleteProfile (task#6) clusters of this same fixture ARE owned by that issue and are not refiled here.

## Evidence
Replay of fixture `rolesanywhere-profile-created-updated-utc-date-time` (trace set simparity-wire-aws-v1), step task#5, verdict=mismatch, expected status 200 / actual status 200, owned_by empty (no open issue carries this replay key).

detail: $.profiles[name="<generated probe name>"].tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)
divergence_key: service=rolesanywhere|ListProfiles|status=200->200|keys=$.profiles[name=...].tipConfiguration

Expected (AWS): GET /profiles returns 200 and each element of `profiles` is a full ProfileDetail containing a `tipConfiguration` object; for a profile created without TIP that object is {"status": "DISABLED", "subjectSource": "x509Subject/CN"} with `subjectType` absent.
Actual (emulator): GET /profiles returns 200 and the matching element of `profiles` has no `tipConfiguration` key.

Model citations (services/service-com-amazonaws-rolesanywhere-rolesanywhere/smithy-model/com-amazonaws-rolesanywhere-rolesanywhere.json): ListProfiles http GET /profiles code 200 (codeDefaulted), output_shape ListProfilesResponse, paginated items=profiles; ListProfilesResponse.profiles -> ProfileDetails (list of ProfileDetail); ProfileDetail.tipConfiguration -> TipConfiguration; TipConfiguration.status @required -> TipStatus {ENABLED, DISABLED}; TipConfiguration.subjectSource -> TipSubjectSource {x509SAN/URI, x509Subject/CN}, docs "x509Subject/CN (default)"; TipConfiguration.subjectType -> TipSubjectType, optional.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay wire fixture `rolesanywhere-profile-created-updated-utc-date-time` from trace set simparity-wire-aws-v1 and watch step task#5 (ListProfiles).
3. Equivalently, by hand against the emulator's rolesanywhere endpoint:
   a. POST /profiles with a body carrying `name` (1-255 chars, ^[ a-zA-Z0-9-_]*$) and a non-empty `roleArns` list, and NO `tipConfiguration`. Note the returned profileId.
   b. GET /profiles and locate the element whose `name` matches (a). Observe HTTP 200 and that the element has no `tipConfiguration` key; AWS returns {"status":"DISABLED","subjectSource":"x509Subject/CN"} there.
4. Repeat (a) passing an explicit `tipConfiguration` of {"status":"ENABLED","subjectSource":"x509SAN/URI"} and confirm GET /profiles still omits the block for that profile.
