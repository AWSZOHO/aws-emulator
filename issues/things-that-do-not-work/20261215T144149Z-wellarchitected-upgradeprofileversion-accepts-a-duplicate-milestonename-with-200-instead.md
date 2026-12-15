Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-workload-profile-version-upgrade
Issue-Step: task#11
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-workload-profile-version-upgrade
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|UpgradeProfileVersion|4xx->2xx|$
Issue-Key: wellarchitected|UpgradeProfileVersion|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: wellarchitected|UpgradeProfileVersion|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: b07fd03bfface369a1fb26b21563e64bb3e18a53

# UpgradeProfileVersion accepts a duplicate MilestoneName with 200 instead of refusing it 409 ConflictException

> _Note: this issue was identified against the code base at commit `b07fd03bfface369a1fb26b21563e64bb3e18a53`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpgradeProfileVersion

## Description
Cause 1 of 1: UpgradeProfileVersion does not apply the workload's milestone-name uniqueness rule, so an upgrade that would create a milestone whose name is already taken on that workload succeeds silently instead of being refused as a conflict. (Fixture wellarchitected-workload-profile-version-upgrade, step task#11.)

AWS: UpgradeProfileVersion (Smithy: PUT /workloads/{WorkloadId}/profiles/{ProfileArn}/upgrade, input member MilestoneName @length 3..100, modelled errors include ConflictException with httpError 409) creates a milestone on the workload named by MilestoneName as part of moving the workload to the profile's latest version. Milestone names are unique per workload and are compared ignoring capitalization and whitespace, so naming one that already exists under that workload is refused with HTTP 409 and error code ConflictException (serialized with the x-amzn-errortype response header, as the service's REST-JSON error envelope requires). Recorded response message: "[Conflict] Milestone with name <MilestoneName> already exists under workload <WorkloadId>. Capitalization and whitespace are ignored in milestone names." The fixed text is "[Conflict] Milestone with name " ... " already exists under workload " ... ". Capitalization and whitespace are ignored in milestone names."; the two variable parts are the MilestoneName taken from the request and the 32-hex WorkloadId taken from the request path (in the recording these happened to be the generated name sim2real-probe-waupgms-f61b4136 and workload 852121342260f060b4cf8d796da357ef — per-run values that fill the template, not part of it). Smithy also models ConflictException's ResourceId and ResourceType as required, so the error payload carries the conflicting resource identity alongside Message.

Emulator: the step replays as HTTP 200 with an empty JSON body ({}) and no x-amzn-errortype header — the duplicate milestone name is accepted and the upgrade reports success. No ConflictException is produced at all.

Why: a client that relies on the uniqueness rule to detect that an upgrade milestone already exists (for example, retry/idempotency logic that catches ConflictException and reuses the existing milestone, or a workflow that probes with a candidate name before committing) sees success where AWS refuses. It then believes a second, distinctly-named milestone was created, while the workload's milestone list is unchanged or now contains a duplicate — so subsequent GetMilestone/ListMilestones lookups by name resolve to the wrong snapshot, and no error is ever surfaced for an operator to correct.

Fix: UpgradeProfileVersion's handler and the shared milestone-creation path in workload state — the case-and-whitespace-insensitive milestone-name uniqueness check that CreateMilestone enforces must also run when UpgradeProfileVersion mints its milestone, raising ConflictException (409) with AWS's wording and populated ResourceId/ResourceType rather than returning an empty 200.

Traces: wellarchitected-workload-profile-version-upgrade#task#11.

Related open issues that do NOT cover this step (none of them carries its replay key): 20261209T101337Z-wellarchitected-9-net-new-causes-in-the-profile.md (profile-plane behavioral causes, including profile versioning and the upgrade flow, but not the milestone-name conflict) and 20261215T075919Z-wellarchitected-serves-invented-lens-and-profile-question-catalogs.md (catalog content).

## Evidence
Replay of fixture wellarchitected-workload-profile-version-upgrade, step task#11 (UpgradeProfileVersion), verdict mismatch:
- status: expected 409, got 200
- body: expected {"Message": "[Conflict] Milestone with name <MilestoneName> already exists under workload <WorkloadId>. Capitalization and whitespace are ignored in milestone names."} (recorded instance: milestone name sim2real-probe-waupgms-f61b4136, workload 852121342260f060b4cf8d796da357ef), got {} (empty_body)
- headers: $headers.x-amzn-errortype expected present (error type ConflictException), got None
Smithy: UpgradeProfileVersion models ConflictException @httpError 409; ConflictException requires Message, ResourceId, ResourceType.

## Steps to Reproduce
1. CreateWorkload and CreateProfile, then AssociateProfiles to attach the profile to the workload.
2. Create a milestone on that workload whose name is N (either via CreateMilestone or via an earlier UpgradeProfileVersion that used MilestoneName=N).
3. UpdateProfile so a newer profile version exists.
4. Call UpgradeProfileVersion(WorkloadId=<wid>, ProfileArn=<arn>, MilestoneName=N) — reusing the same name, or the same name differing only in capitalization/whitespace.
5. Observe HTTP 200 with an empty body and no x-amzn-errortype header; AWS answers 409 ConflictException with "[Conflict] Milestone with name N already exists under workload <wid>. Capitalization and whitespace are ignored in milestone names."
Equivalently: replay fixture wellarchitected-workload-profile-version-upgrade and inspect step task#11.
