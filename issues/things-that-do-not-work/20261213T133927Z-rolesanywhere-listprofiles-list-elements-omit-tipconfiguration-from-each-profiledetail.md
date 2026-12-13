Issue-Source: trace-sweep-divergence
Issue-Trace: rolesanywhere-profile-created-updated-utc-date-time
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rolesanywhere-profile-created-updated-utc-date-time
Issue-Shape-Id: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Key: rolesanywhere|ListProfiles|2xx->2xx|$.profiles[name="sim2real-probe-rolesanywhere-ts-0694b7de"].tipConfiguration
Issue-Finder-Service: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Trace-Services: com.amazonaws.rolesanywhere#RolesAnywhere
Issue-Commit: fef41881221e9e2bfe5df98df77d41aeb9ded033

# ListProfiles list elements omit tipConfiguration from each ProfileDetail

> _Note: this issue was identified against the code base at commit `fef41881221e9e2bfe5df98df77d41aeb9ded033`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProfiles

## Description
The emulator's ListProfiles response serializes each element of `profiles` without the `tipConfiguration` member, so the enumeration view of a profile is missing its trusted-identity-propagation (TIP) block. There is ONE cause in this bundle.

Cause 1 of 1: ListProfiles (fixture rolesanywhere-profile-created-updated-utc-date-time, step task#5).
AWS: Smithy - ListProfiles is bound GET /profiles with success code 200 (defaulted), output shape ListProfilesResponse whose member `profiles` targets ProfileDetails, a list of ProfileDetail; it is paginated with items=profiles. ProfileDetail declares member `tipConfiguration` targeting com.amazonaws.rolesanywhere#TipConfiguration, documented as "The trusted identity propagation (TIP) settings of the profile." TipConfiguration has a @required member `status` (enum TipStatus: ENABLED | DISABLED), plus optional `subjectType` (TipSubjectType) and `subjectSource` (TipSubjectSource: x509SAN/URI | x509Subject/CN, whose documentation marks `x509Subject/CN` as "(default)"). Because the list returns the full ProfileDetail shape, each listed profile carries the same TIP block the scalar read paths return; recorded behavior for a profile created without an explicit tipConfiguration shows the structure materialized as status=DISABLED, subjectSource=x509Subject/CN, subjectType absent. The structure is therefore not conditional on the create request supplying it - a profile always has TIP settings, and the list projection must show them.
Emulator: returns 200 and the profile is present in `$.profiles`, but that element has no `tipConfiguration` key at all. Replay detail: "$.profiles[name=\"<generated probe name>\"].tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)". No status or error-code divergence: expected 200, actual 200, and every other member of the listed profile matches. The selector's profile name in the recording is a per-run generated probe name and is not part of the requirement.
Why: a client that enumerates profiles to discover which ones have TIP enabled - for example to audit which profiles vend sessions carrying `aws:OriginIdentity` condition keys - receives no TIP data for any profile and cannot distinguish "TIP disabled" from "field not returned". SDKs that model `status` as required inside a present structure see an absent structure instead, and tooling that round-trips a listed profile into an update silently drops the TIP settings. The documented fallback, issuing GetProfile per listed profile, is broken in the same way, so the whole enumeration-driven workflow fails.
Fix: the ListProfiles handler's per-element projection, which must build each list element with the same complete ProfileDetail serializer used by the scalar profile paths instead of a reduced summary form, and the profile state must model the TipConfiguration (from the request when supplied, otherwise defaulted to status=DISABLED with subjectSource=x509Subject/CN and subjectType unset) so the serializer has something to emit.
Traces: rolesanywhere-profile-created-updated-utc-date-time#task#5 (ListProfiles, expected 200 / actual 200).

Relation to already-open work: the open issue `20261209T112514Z-rolesanywhere-profiledetail-omits-tipconfiguration-on-every-profile-response.md` describes the same ProfileDetail gap on CreateProfile, GetProfile, ListProfiles and DeleteProfile, and the current replay reports it as owning the CreateProfile (task#3), GetProfile (task#4) and DeleteProfile (task#6) clusters. It does NOT own this ListProfiles cluster: that issue's ListProfiles replay key is pinned to a profile name from an earlier run (`...-e3897b82`), while this run's cluster keys on a different generated name (`...-0694b7de`), so the list-projection cause is not covered by that issue's replay pointer and would be closed unrun. This issue carries the live replay key for it.

## Evidence
Replay of fixture `rolesanywhere-profile-created-updated-utc-date-time` (trace set simparity-wire-aws-v1), step task#5, operation ListProfiles, verdict=mismatch, owned_by empty (not covered by any open issue's replay key), stub_path empty.

  expected status 200 / actual status 200
  detail: $.profiles[name="<generated probe name>"].tipConfiguration: missing (expected {'status': 'DISABLED', 'subjectSource': 'x509Subject/CN', 'subjectType': None}, got None)
  divergence_key: service=rolesanywhere|ListProfiles|status=200->200|keys=$.profiles[...].tipConfiguration

Expected (AWS): GET /profiles returns 200 with `profiles` as a list of full ProfileDetail objects; each element contains a `tipConfiguration` object whose required `status` is `DISABLED` for a profile created without TIP, whose `subjectSource` is the documented default `x509Subject/CN`, and whose `subjectType` is unset. `DISABLED` and `x509Subject/CN` are fixed model enum tokens and are requirements; the profile name, profileId, ARNs and timestamps in the recording are per-run values and are not.

Actual (emulator): 200, the profile appears in `$.profiles`, and the element has no `tipConfiguration` key.

Model citations: ListProfiles http GET /profiles code 200 (defaulted), output ListProfilesResponse.profiles -> ProfileDetails (list of ProfileDetail), paginated items=profiles; ProfileDetail.tipConfiguration -> TipConfiguration, doc "The trusted identity propagation (TIP) settings of the profile."; TipConfiguration.status @required -> TipStatus {ENABLED, DISABLED}; TipConfiguration.subjectSource -> TipSubjectSource {x509SAN/URI, x509Subject/CN}, doc "x509Subject/CN (default)"; TipConfiguration.subjectType -> TipSubjectType.

## Steps to Reproduce
1. git clone the repository and boot the emulator built from that checkout.
2. Replay wire fixture `rolesanywhere-profile-created-updated-utc-date-time` from trace set simparity-wire-aws-v1 and watch step task#5 (ListProfiles).
3. Equivalently by hand against the emulator's rolesanywhere endpoint:
   a. POST /profiles with a body carrying `name` (1-255 chars, ^[ a-zA-Z0-9-_]*$) and a non-empty `roleArns` list, and NO `tipConfiguration`. Note the returned profileId.
   b. GET /profiles. Observe 200, locate the element whose `name` matches the one created in (a), and observe that the element has no `tipConfiguration` key. AWS returns that element with "tipConfiguration": {"status":"DISABLED","subjectSource":"x509Subject/CN"}.
4. Repeat (a) with an explicit `tipConfiguration` of {"status":"ENABLED","subjectSource":"x509SAN/URI"} and confirm GET /profiles still omits the block for that element, i.e. the omission is in the list projection and not merely a default-value gap.
