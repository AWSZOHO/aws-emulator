Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wellarchitected.deleted-profile-stays-on-its-workload
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected.deleted-profile-stays-on-its-workload|run#19|AssertionError|assert [(p["ProfileArn"] == arn, p["ProfileVersion"]) for p in held] == [(True, version)], (
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 4f9aaee6a6ea567d58529151bbc646a38efd5931

# DeleteProfile detaches the profile from every workload that holds it — AWS keeps the deleted profile on the workload it was created with

> _Note: this issue was identified against the code base at commit `4f9aaee6a6ea567d58529151bbc646a38efd5931`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteProfile

## Description
One net-new root cause in the profile plane, reached only now that the deleted-profile refusal wording earlier in the same check passes.

Cause 1 of 1: DeleteProfile removes the profile association from workloads that already hold the profile, so GetWorkload afterwards reports Workload.Profiles as empty.

AWS: deleting a profile does not detach it from the workloads already using it. Smithy: Workload.Profiles targets WorkloadProfiles, a list with @length max 1 of WorkloadProfile{ProfileArn, ProfileVersion}; GetWorkload returns 200 with that member. Recorded behavior: after DeleteProfile(ProfileArn) succeeds, GetWorkload(WorkloadId) on a workload created with ProfileArns=[that profile] still returns exactly one WorkloadProfile, with ProfileArn equal to the deleted profile's ARN and ProfileVersion equal to the version that was attached — the association survives the delete. Only the profile itself stops resolving: GetProfile(ProfileArn) and a NEW CreateWorkload naming it are refused 404 ResourceNotFoundException with Message "[ResourceNotFound] PROFILE with id <ProfileArn> not found" (fixed text "[ResourceNotFound] PROFILE with id " … " not found", the one variable part being the ProfileArn from the request), and the profile stops appearing in ListProfiles under its name prefix. AWS documents this split in https://docs.aws.amazon.com/wellarchitected/latest/userguide/tool-deleting-profiles.html.

Emulator: the DeleteProfile succeeds and cascades into workload state — GetWorkload on the holding workload returns 200 with zero profiles (Workload.Profiles empty / absent), so the workload's record of which profile it was reviewed against is destroyed. The refusals and the de-listing are correct; only the retention is wrong.

Why: a client that reads a workload's Profiles to show, audit or re-create the profiled review loses that information the moment the profile is deleted, and cannot tell a workload that never had a profile from one whose profile was deleted. Anything deriving the prioritized review (PrioritizedRiskCounts, ListAnswers QuestionPriority) silently falls back to the no-profile branch for a workload AWS still reports as profiled.

Fix: DeleteProfile's handler/state — delete the profile record (and keep refusing lookups and omitting it from listings) without mutating any workload's profile association. The cascade that currently clears holding workloads' associations is the thing to remove; disassociation remains DisassociateProfiles' job. Related open issue 20261209T101337Z-wellarchitected-9-net-new-causes-in-the-profile.md carries this check's replay id for a DIFFERENT assertion (its Cause 1, the not-found wording, keyed at run#16) and does not cover this retention cause; the resolved issue 20261027T134937Z-wellarchitected-deleteprofile-wrong-behavior--r2.md touched the same cascade but only for the holding workload's UpdatedAt stamp, not for whether the association is dropped at all.

Traces: wellarchitected.deleted-profile-stays-on-its-workload.

## Evidence
Cause 1: check wellarchitected.deleted-profile-stays-on-its-workload, assertion `[(p["ProfileArn"] == arn, p["ProfileVersion"]) for p in held] == [(True, version)]` against GetWorkload after DeleteProfile.
Expected: GetWorkload(WorkloadId).Workload.Profiles == [{ProfileArn: <the deleted profile's ARN>, ProfileVersion: <the version CreateProfile returned>}] — one entry, unchanged by the delete.
Actual: AssertionError "after the delete the workload holds 0 profile(s), versions []; expected the deleted profile kept" — GetWorkload returns 200 with an empty Profiles list.
The same check's earlier assertions pass: before the delete GetWorkload reports the profile at its version, the profile lists under its name prefix, and after the delete GetProfile and a new CreateWorkload naming the profile are both refused 404 ResourceNotFoundException "[ResourceNotFound] PROFILE with id <profile-arn> not found" and the profile no longer lists. So the divergence is isolated to the workload-side cascade.

## Steps to Reproduce
1. GetProfileTemplate and build one answer per TemplateQuestion with its minimum number of leading choices.
2. CreateProfile(ProfileName=<unique>, ProfileQuestions=<those answers>, ClientRequestToken=<uuid>) — note ProfileArn and ProfileVersion.
3. CreateWorkload(WorkloadName=<unique>, Environment=PRODUCTION, Lenses=["wellarchitected"], AwsRegions=[<region>], ReviewOwner="Richard Roe", ProfileArns=[<that ProfileArn>], ClientRequestToken=<uuid>).
4. GetWorkload(WorkloadId) — Workload.Profiles holds the profile at its version (passes).
5. DeleteProfile(ProfileArn=<that ARN>, ClientRequestToken=<uuid>).
6. GetWorkload(WorkloadId) again — AWS still returns the one WorkloadProfile for the deleted profile; the emulator returns an empty Profiles list.
Or replay the check in trace_ids.
