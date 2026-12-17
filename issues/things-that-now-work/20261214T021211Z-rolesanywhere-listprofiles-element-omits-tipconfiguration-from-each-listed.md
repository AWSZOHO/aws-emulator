Issue-Source: trace-sweep-divergence
Issue-Trace: rolesanywhere-profile-created-updated-utc-date-time
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rolesanywhere-profile-created-updated-utc-date-time
Issue-Shape-Id: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Key: rolesanywhere|ListProfiles|2xx->2xx|$.profiles[name="sim2real-probe-rolesanywhere-ts-cebfb84b"].tipConfiguration
Issue-Finder-Service: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Trace-Services: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Commit: d39d81357afc60851d4cedfe4d337432f83bde8a

# rolesanywhere ListProfiles element omits tipConfiguration from each listed profile

> _Note: this issue was identified against the code base at commit `d39d81357afc60851d4cedfe4d337432f83bde8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProfiles

## Description
The emulator's ListProfiles response serializes each profile without the `tipConfiguration` member, so the enumeration path returns a reduced ProfileDetail that is missing the trusted-identity-propagation (TIP) block AWS always populates. The HTTP status (200) and every other member of the listed profile match; only this one structure is absent. There is ONE cause in this issue.

Cause 1 of 1: ListProfiles (fixture rolesanywhere-profile-created-updated-utc-date-time, step task#5).
AWS: Smithy — ListProfiles GET /profiles, success code 200 (codeDefaulted), readonly, paginated with items=profiles; output shape ListProfilesResponse has member `profiles` targeting the list ProfileDetails, whose element is the SAME ProfileDetail structure the scalar profile operations return. ProfileDetail declares member `tipConfiguration` targeting TipConfiguration, documented as "The trusted identity propagation (TIP) settings of the profile." TipConfiguration has a @required member `status` (enum TipStatus: ENABLED | DISABLED — "ENABLED – Sessions from the profile include the aws:OriginIdentity condition keys. DISABLED – Sessions from the profile don't include these keys."), plus optional `subjectType` (TipSubjectType) and `subjectSource` (TipSubjectSource, whose documentation marks `x509Subject/CN` as "(default)"). The member is not conditional on the create request having supplied TIP settings: recorded behavior for a profile created with no `tipConfiguration` shows each listed element carrying {"status": "DISABLED", "subjectSource": "x509Subject/CN"} with `subjectType` unset. The enum tokens DISABLED and x509Subject/CN are fixed model values; the profile's name, profileId, ARNs and timestamps in the recording are per-run values and are not requirements.
Emulator: returns 200, the created profile IS present in `$.profiles`, but that element has no `tipConfiguration` key. Replay detail: "$.profiles[name=\"<generated probe name>\"].tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)". No status or error-code divergence — expected 200, actual 200.
Why: a client that enumerates profiles to find which ones have TIP enabled (for example to audit which profiles vend sessions carrying aws:OriginIdentity condition keys) gets no TIP data at all from the list call. SDKs that model `status` as required inside a present structure cannot distinguish "TIP disabled" from "field not returned", so the client must fall back to a GetProfile per profile, and infrastructure tools that enumerate-then-update will drop the TIP settings they never read.
Fix: the ListProfiles handler's per-element projection — it must build each element with the same complete ProfileDetail serializer used by the scalar profile paths (and the stored profile state must carry a TipConfiguration, defaulted to status=DISABLED / subjectSource=x509Subject/CN / subjectType unset when the create request omitted one) rather than a reduced summary form.
Traces: rolesanywhere-profile-created-updated-utc-date-time#task#5.

Relationship to existing issues: the open issue `20261209T112514Z-rolesanywhere-profiledetail-omits-tipconfiguration-on-every-profile-response.md` describes the same underlying ProfileDetail gap and names CreateProfile/GetProfile/DeleteProfile — this replay confirms it still owns those three steps (task#3, task#4, task#6). It does NOT own this ListProfiles step: its replay key for the list path embeds a per-run generated profile name (`$.profiles[name="sim2real-probe-rolesanywhere-ts-e3897b82"].tipConfiguration`) from a different run, so it does not match this run's key (`...ts-cebfb84b...`) and this divergence replays as unowned. It is filed here so the list path is gated by a key that resolves, and so a fixer re-replays the element projection explicitly; closing it requires the list element to carry tipConfiguration regardless of the generated profile name.

## Evidence
Replay of fixture `rolesanywhere-profile-created-updated-utc-date-time` (trace set simparity-wire-aws-v1), step task#5, operation ListProfiles, verdict=mismatch, expected status 200 / actual status 200.

detail: $.profiles[name="<generated probe name>"].tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)
divergence_key: service=rolesanywhere|ListProfiles|status=200->200|keys=$.profiles[...].tipConfiguration
owned_by: (none)

Expected (AWS): each element of `$.profiles` contains a `tipConfiguration` object; its @required `status` is `DISABLED` for a profile created without TIP, `subjectSource` is the documented default `x509Subject/CN`, and `subjectType` is unset/absent.
Actual (emulator): the matching element of `$.profiles` has no `tipConfiguration` key at all. All other members of the element matched and the status matched.

Model citations: ListProfiles http GET /profiles code 200 (defaulted), paginated items=profiles, output ListProfilesResponse.profiles -> ProfileDetails (list of ProfileDetail); ProfileDetail.tipConfiguration -> TipConfiguration; TipConfiguration.status @required -> TipStatus {ENABLED, DISABLED}; TipConfiguration.subjectSource -> TipSubjectSource, docs: "x509Subject/CN (default)"; TipConfiguration.subjectType -> TipSubjectType.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay wire fixture `rolesanywhere-profile-created-updated-utc-date-time` from trace set simparity-wire-aws-v1 and watch step task#5 (ListProfiles).
3. Equivalently, by hand against the emulator's rolesanywhere endpoint:
   a. POST /profiles with a body carrying `name` (1-255 chars, ^[ a-zA-Z0-9-_]*$) and a non-empty `roleArns` list, and NO `tipConfiguration`. Note the returned profileId.
   b. GET /profiles. Observe 200 and locate the element whose `name` matches (a): it has no `tipConfiguration` key. AWS returns that element with {"status":"DISABLED","subjectSource":"x509Subject/CN"}.
4. Repeat (a) passing an explicit `tipConfiguration` of {"status":"ENABLED","subjectSource":"x509SAN/URI"} and confirm GET /profiles still omits the block for that element, i.e. the list projection drops it whether or not the profile has TIP settings.
