Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-asset-attribute-metadata-put-then-batch-get
Issue-Step: setup#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-asset-attribute-metadata-put-then-batch-get datazone-asset-governed-terms-associate-disassociate datazone-project-profile-read-back-and-delete datazone-project-profile-lifecycle
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateProjectProfile|2xx->2xx|$.allowCustomProjectResourceTags
Issue-Key: datazone|CreateProjectProfile|2xx->2xx|$.createdAt
Issue-Key: datazone|CreateProjectProfile|2xx->2xx|$.lastUpdatedAt
Issue-Key: datazone|GetProjectProfile|2xx->2xx|$.createdAt
Issue-Key: datazone|GetProjectProfile|2xx->2xx|$.createdBy
Issue-Key: datazone|GetProjectProfile|2xx->2xx|$.lastUpdatedAt
Issue-Key: datazone|GetProjectProfile|2xx->2xx|$.description
Issue-Key: datazone|GetProjectProfile|2xx->2xx|$.status
Issue-Key: datazone|CreateProjectProfile|4xx->2xx|$.message
Issue-Key: datazone|CreateProjectProfile|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|CreateProjectProfile|4xx->2xx|status
Issue-Key: datazone|GetProjectProfile|4xx->2xx|$.message
Issue-Key: datazone|GetProjectProfile|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: datazone|GetProjectProfile|4xx->2xx|status
Issue-Key: datazone|GetProjectProfile|2xx->2xx|$.allowCustomProjectResourceTags
Issue-Key: datazone|GetProjectProfile|4xx->2xx|$
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: b68b44f8776c6c980f73bdfded705ce8f60fdeca

# datazone project-profile create, read, update and delete diverge on response members and lifecycle guards

> _Note: this issue was identified against the code base at commit `b68b44f8776c6c980f73bdfded705ce8f60fdeca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProjectProfile

## Description
The whole DataZone project-profile resource diverges from AWS: its responses serialize the two modeled timestamps in the wrong wire form and drop/invent members, and its lifecycle is unguarded (a duplicate name is admitted, an update is never applied, and a deleted profile stays readable). 8 causes, all on service datazone, all replayed from the simparity-wire-aws-v1 corpus with an empty owned_by and an empty stub_path.

Cause 1 of 8: CreateProjectProfile omits allowCustomProjectResourceTags and serializes createdAt/lastUpdatedAt as epoch numbers.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models CreateProjectProfile as POST /v2/domains/{domainIdentifier}/project-profiles, HTTP 201; CreateProjectProfileOutput declares allowCustomProjectResourceTags (Boolean) and createdAt / lastUpdatedAt targeting Timestamp with @timestampFormat "date-time", i.e. an ISO-8601 date-time STRING on the wire. The recording shows a 201 that carries allowCustomProjectResourceTags=false for a request that named no value for it (the service materializes the boolean's default rather than omitting the member) and both timestamps as date-time strings.
  Emulator: answers 201 but omits allowCustomProjectResourceTags entirely (`allow_custom_project_resource_tags: profile.allow_custom_project_resource_tags`, a straight echo of the absent input) and emits both timestamps as bare epoch numbers.
  Why: a client reading the boolean to decide whether custom resource tags may be supplied gets `null` instead of `false` and cannot distinguish "not supported" from "not answered"; an SDK that parses createdAt/lastUpdatedAt as a date-time string fails or silently yields no timestamp, so the create response cannot be deserialized into the modeled shape.
  Fix: the CreateProjectProfile handler's output projection and the shared project-profile timestamp serialization (services/service-com-amazonaws-datazone-datazone/src/ops/create_project_profile.rs around the CreateProjectProfileOutput construction, plus the ProjectProfile accessors in src/state.rs).
  Traces: datazone-asset-attribute-metadata-put-then-batch-get#setup#5 (representative); the same cluster also covers datazone-asset-governed-terms-associate-disassociate#setup#5 and datazone-project-profile-read-back-and-delete#task#5.

Cause 2 of 8: the same numeric-timestamp defect on a CreateProjectProfile whose request DID carry allowCustomProjectResourceTags.
  AWS: same Smithy citation — createdAt/lastUpdatedAt are @timestampFormat "date-time" members of CreateProjectProfileOutput; the recorded 201 carries date-time strings.
  Emulator: 201 with createdAt and lastUpdatedAt as epoch numbers (the only diverging keys in this cluster), confirming the serialization fault is in the shared projection and not conditioned on the request's tag members.
  Why: as Cause 1 — the create response does not deserialize as the modeled timestamp type.
  Fix: same projection/serializer as Cause 1.
  Traces: datazone-project-profile-lifecycle#task#7.

Cause 3 of 8: GetProjectProfile repeats the numeric timestamps and projects a caller identity into createdBy.
  AWS: Smithy models GetProjectProfile as GET /v2/domains/{domainIdentifier}/project-profiles/{identifier}, HTTP 200, with the same createdAt / lastUpdatedAt (@timestampFormat "date-time") and a required createdBy (CreatedBy). Recorded behavior only for createdBy: the recorded 200 carries createdBy as the empty string, i.e. AWS does not surface a caller principal for a project profile read back this way; the model constrains only its type.
  Emulator: 200 with both timestamps as epoch numbers and createdBy set to the emulator's synthetic caller user id (`caller_user_id()` stored at create time and echoed in services/service-com-amazonaws-datazone-datazone/src/ops/get_project_profile.rs).
  Why: the read response cannot be deserialized as the modeled date-time type, and a client that compares createdBy across the create/read pair or renders it as an identity sees a principal AWS does not report.
  Fix: the GetProjectProfile handler's output projection and the shared project-profile timestamp serialization.
  Traces: datazone-project-profile-lifecycle#task#8.

Cause 4 of 8: UpdateProjectProfile never changes the stored profile, so a read after an update serves the pre-update description and status.
  AWS: Smithy models UpdateProjectProfile as PATCH /v2/domains/{domainIdentifier}/project-profiles/{identifier}, HTTP 200, with mutable name / description / status / projectResourceTags / allowCustomProjectResourceTags / environmentConfigurations / domainUnitIdentifier, and GetProjectProfile must then report the updated values (status is the Status enum, ENABLED | DISABLED). The recording shows the profile's description changed to the updated text and status DISABLED after the update.
  Emulator: the subsequent GetProjectProfile 200 still reports the original description and status ENABLED, because `services/service-com-amazonaws-datazone-datazone/src/ops/update_project_profile.rs` is still the scaffold that answers 501 NotImplemented and writes nothing to the store, so no state transition ever happens. (The 501 on the update step itself is the scaffold's own filed stub; this cause is the READ divergence it leaves behind, which the replay reports as its own cluster with an empty owned_by.)
  Why: a client that disables a project profile and reads it back is told it is still ENABLED, so it will keep offering a profile the operator withdrew and will keep creating projects from it.
  Fix: implement the UpdateProjectProfile handler against the ProjectProfile record in src/state.rs (apply the named members, bump lastUpdatedAt), which is what makes the GetProjectProfile projection truthful.
  Traces: datazone-project-profile-lifecycle#task#11.

Cause 5 of 8: CreateProjectProfile admits a second profile with a name already in use instead of refusing it as a conflict.
  AWS: Smithy models ConflictException (httpError 409) on CreateProjectProfile, documented as "There is a conflict while performing this action"; the recorded response to a create that re-uses an existing profile's name in the same domain is HTTP 409 with message "Conflict with projectProfile <projectProfileId>" — the fixed text is "Conflict with projectProfile " and the variable part is the id of the EXISTING profile the name collides with, taken from the emulator's own state (the id in any one recording is a per-run value).
  Emulator: answers 201 and stores a second profile — create_project_profile.rs validates status, deploymentMode, domain state, domainUnitIdentifier and a profile-count cap, but never checks the name against `domain.project_profiles`, so no ConflictException is reachable; the body carries no message and no x-amzn-errortype header.
  Why: a caller that relies on the service to keep profile names unique silently ends up with duplicates, and any retry of a create (the usual reason a duplicate name arrives) mints an extra profile instead of being told the first one already exists.
  Fix: the CreateProjectProfile handler's validation — a name-uniqueness check over the domain's stored project profiles, returning ConflictException with that message.
  Traces: datazone-project-profile-lifecycle#task#12 (representative); the same cluster also covers datazone-project-profile-read-back-and-delete#task#7.

Cause 6 of 8: GetProjectProfile still answers 200 for a profile that was deleted.
  AWS: Smithy models DeleteProjectProfile as DELETE /v2/domains/{domainIdentifier}/project-profiles/{identifier}, HTTP 204, and GetProjectProfile models ResourceNotFoundException (httpError 404). After the delete, the recorded GetProjectProfile is HTTP 404 with message "Project Profile not found" (fixed text, no variable part) and an x-amzn-errortype naming the error.
  Emulator: answers 200 with the full profile body. `services/service-com-amazonaws-datazone-datazone/src/ops/delete_project_profile.rs` is still the scaffold that answers 501 NotImplemented and removes nothing from the store, so the profile remains in `domain.project_profiles` and get_project_profile.rs finds it. The handler already constructs the right refusal (ResourceNotFoundException with ResourceKind::ProjectProfile.not_found_message()); it is unreachable because nothing ever deletes.
  Why: a client that deletes a project profile and verifies the deletion is told the profile still exists, so cleanup never completes and the profile stays selectable.
  Fix: implement the DeleteProjectProfile handler so it removes the profile from the domain's project_profiles in src/state.rs; the GetProjectProfile 404 path then fires on its own.
  Traces: datazone-project-profile-lifecycle#task#14.

Cause 7 of 8: GetProjectProfile omits allowCustomProjectResourceTags and repeats the numeric timestamps and the createdBy projection on the read-back path.
  AWS: same GetProjectProfile citation as Cause 3 — allowCustomProjectResourceTags (Boolean) is declared on GetProjectProfileOutput, createdAt / lastUpdatedAt are @timestampFormat "date-time"; the recorded 200 carries allowCustomProjectResourceTags=false, the timestamps as date-time strings and createdBy empty (recorded behavior only for the latter).
  Emulator: 200 that omits allowCustomProjectResourceTags (reported as missing against the recorded false), emits createdAt/lastUpdatedAt as epoch numbers where the recording has strings (the replay reports this one as type_mismatch, the clearest statement of the fault), and sets createdBy to the synthetic caller id.
  Why: as Causes 1 and 3 — the read response does not round-trip the create response and does not deserialize as the modeled types.
  Fix: the GetProjectProfile handler's output projection plus the ProjectProfile record's default for allowCustomProjectResourceTags in src/state.rs.
  Traces: datazone-project-profile-read-back-and-delete#task#6.

Cause 8 of 8: a poll that waits for a deleted project profile to stop being readable never terminates.
  AWS: same citation as Cause 6 — after DeleteProjectProfile's 204, GetProjectProfile settles on HTTP 404 ResourceNotFoundException "Project Profile not found". A client is entitled to poll the read until it reports that error.
  Emulator: every one of 24 polled GetProjectProfile calls answers 200 with the profile body and no error code at all, for the same reason as Cause 6 (the delete is a non-writing 501 scaffold), so the wait can never be satisfied.
  Why: deletion is unobservable — any teardown or test that waits for the profile to disappear hangs rather than failing or succeeding.
  Fix: the same DeleteProjectProfile handler and state removal as Cause 6.
  Traces: datazone-project-profile-read-back-and-delete#task#9.

No open issue covers any of these eight causes (the replay reports all eight clusters with an empty owned_by). The nearest open issues are 20261209T121748Z-datazone-project-responses-serialize-timestamps-as-numbers-and.md, which is about the PROJECT resource (GetProject/CreateProject/UpdateProject/ListProjectMemberships) and not the project PROFILE resource, and 20261215T201428Z-datazone-getproject-createproject-never-report-environmentdeploymentdetails-so-a.md, which is about GetProject/CreateProject's environmentDeploymentDetails.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 783 steps, 580 passed, 179 mismatched, 24 blocked, score 74.1%, 52 divergence clusters. All eight clusters below carry stub_path="" and owned_by=[].

Cause 1 - CreateProjectProfile, expected 201, actual 201 (cluster of 3 steps):
  $.allowCustomProjectResourceTags: missing (expected False, got None)
  $.createdAt: value_mismatch (expected a date-time string, shape-asserted; got 1797377760)
  $.lastUpdatedAt: value_mismatch (expected a date-time string, shape-asserted; got 1797377760)
  Members: datazone-asset-attribute-metadata-put-then-batch-get#setup#5, datazone-asset-governed-terms-associate-disassociate#setup#5, datazone-project-profile-read-back-and-delete#task#5. The epoch numbers are per-run values; the defect is the wire form.

Cause 2 - CreateProjectProfile, expected 201, actual 201 (cluster of 1 step):
  $.createdAt / $.lastUpdatedAt: value_mismatch (expected date-time string, got 1797378684)
  Member: datazone-project-profile-lifecycle#task#7.

Cause 3 - GetProjectProfile, expected 200, actual 200 (cluster of 1 step):
  $.createdAt / $.lastUpdatedAt: value_mismatch (expected date-time string, got 1797378684)
  $.createdBy: value_mismatch (expected '', got 'e398d0a2-f1b6-4c5d-8e7a-0b9c1d2e3f40')
  Member: datazone-project-profile-lifecycle#task#8.

Cause 4 - GetProjectProfile after UpdateProjectProfile, expected 200, actual 200 (cluster of 1 step):
  $.description: value_mismatch (expected 'profile after update', got 'profile before update')
  $.status: value_mismatch (expected 'DISABLED', got 'ENABLED')
  (plus the Cause 3 timestamp/createdBy keys)
  Member: datazone-project-profile-lifecycle#task#11. Source: src/ops/update_project_profile.rs is marked 'SCAFFOLDED, NOT IMPLEMENTED: this operation answers HTTP 501 NotImplemented'.

Cause 5 - CreateProjectProfile with a duplicate name, expected 409, actual 201 (cluster of 2 steps):
  status: expected 400->no: expected 409, got 201
  $.message: missing (expected 'Conflict with projectProfile <existing profile id>', got None)
  $headers.x-amzn-errortype: missing (expected an error type, got None)
  Members: datazone-project-profile-lifecycle#task#12, datazone-project-profile-read-back-and-delete#task#7. Source: src/ops/create_project_profile.rs performs no name-uniqueness check before `stored.project_profiles.insert(id, profile)`.

Cause 6 - GetProjectProfile after DeleteProjectProfile, expected 404, actual 200 (cluster of 1 step):
  status: expected 404, got 200
  $.message: missing (expected 'Project Profile not found', got None)
  $headers.x-amzn-errortype: missing (expected an error type, got None)
  Member: datazone-project-profile-lifecycle#task#14. Source: src/ops/delete_project_profile.rs is marked 'SCAFFOLDED, NOT IMPLEMENTED ... answers HTTP 501 NotImplemented'; src/ops/get_project_profile.rs already carries the correct ResourceNotFoundException with ResourceKind::ProjectProfile.not_found_message().

Cause 7 - GetProjectProfile read-back, expected 200, actual 200 (cluster of 1 step):
  $.allowCustomProjectResourceTags: missing (expected False, got None)
  $.createdAt: type_mismatch (expected '1797378022' as a string, got 1797378022 as a number)
  $.lastUpdatedAt: type_mismatch (same)
  $.createdBy: value_mismatch (expected '', got 'e398d0a2-f1b6-4c5d-8e7a-0b9c1d2e3f40')
  Member: datazone-project-profile-read-back-and-delete#task#6.

Cause 8 - GetProjectProfile polled after delete, expected 404, actual 200 (cluster of 1 step):
  $: poll: error code None not in ['ResourceNotFoundException'] after 24 attempt(s) (expected {'message': 'Project Profile not found'}, got the full profile body)
  Member: datazone-project-profile-read-back-and-delete#task#9.

Smithy cited (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json): CreateProjectProfile POST /v2/domains/{domainIdentifier}/project-profiles (201) with errors ConflictException(409), ValidationException(400), ResourceNotFoundException(404); GetProjectProfile GET /v2/domains/{domainIdentifier}/project-profiles/{identifier} (200) with ResourceNotFoundException(404); UpdateProjectProfile PATCH ... (200); DeleteProjectProfile DELETE ... (204); outputs declare allowCustomProjectResourceTags (Boolean), createdBy (CreatedBy, required), createdAt/lastUpdatedAt (Timestamp, @timestampFormat date-time), status (Status enum).

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Causes 1-2 (create projection): fixture datazone-asset-attribute-metadata-put-then-batch-get step setup#5 and fixture datazone-project-profile-lifecycle step task#7 - CreateProjectProfile in an AVAILABLE domain and read the 201 body: createdAt/lastUpdatedAt are epoch numbers, not date-time strings, and allowCustomProjectResourceTags is absent where the recording has false.
4. Cause 3 / Cause 7 (read projection): datazone-project-profile-lifecycle#task#8 and datazone-project-profile-read-back-and-delete#task#6 - GET the profile; the same numeric timestamps come back and createdBy carries the emulator's synthetic user id instead of the recorded empty string.
5. Cause 4 (update is a no-op): datazone-project-profile-lifecycle#task#11 - PATCH the profile with a new description and status=DISABLED, then GET it: the body still has the old description and ENABLED.
6. Cause 5 (no name conflict): datazone-project-profile-lifecycle#task#12 - POST a second project profile with the SAME name in the same domain; the emulator answers 201 instead of 409 'Conflict with projectProfile <existing id>'.
7. Cause 6 / Cause 8 (delete is a no-op): datazone-project-profile-lifecycle#task#14 and datazone-project-profile-read-back-and-delete#task#9 - DELETE the profile, then GET it (and poll the GET): it keeps answering 200 with the profile body instead of settling on 404 ResourceNotFoundException 'Project Profile not found'.
8. Re-replay those eight fixture steps to confirm the fix.
