Issue-Source: trace-sweep-divergence
Issue-Trace: datazone-asset-attribute-metadata-put-then-batch-get
Issue-Step: setup#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: datazone-asset-attribute-metadata-put-then-batch-get datazone-asset-governed-terms-associate-disassociate
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone|CreateProject|2xx->2xx|$.environmentDeploymentDetails
Issue-Key: datazone|GetProject|2xx->2xx|$.environmentDeploymentDetails
Issue-Key: datazone|GetProject|2xx->2xx|$.environmentDeploymentDetails.overallDeploymentStatus
Issue-Related: 20261209T121748Z-datazone-project-responses-serialize-timestamps-as-numbers-and.md
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: b68b44f8776c6c980f73bdfded705ce8f60fdeca

# datazone project create and read responses omit domainUnitId, projectType and environmentDeploymentDetails

> _Note: this issue was identified against the code base at commit `b68b44f8776c6c980f73bdfded705ce8f60fdeca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProject

## Description
The project create and read projections drop members that AWS always reports for a project created from a project profile, so a client cannot learn which domain unit the project hangs under, what category/type it is, or whether its environments have deployed. 3 causes, all on service datazone, all replayed from simparity-wire-aws-v1 with an empty owned_by and an empty stub_path.

Cause 1 of 3: CreateProject's 201 omits domainUnitId and environmentDeploymentDetails and serializes createdAt/lastUpdatedAt as epoch numbers.
  AWS: Smithy (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json) models CreateProject as POST /v2/domains/{domainIdentifier}/projects, HTTP 201; CreateProjectOutput declares domainUnitId (DomainUnitId), environmentDeploymentDetails (EnvironmentDeploymentDetails {overallDeploymentStatus: OverallDeploymentStatus = PENDING_DEPLOYMENT | IN_PROGRESS | SUCCESSFUL | FAILED_VALIDATION | FAILED_DEPLOYMENT, environmentFailureReasons}) and createdAt / lastUpdatedAt targeting Timestamp with @timestampFormat "date-time" (an ISO-8601 STRING on the wire). The recording shows a project created with a projectProfileId answering 201 with domainUnitId set to the domain unit the project was created under and environmentDeploymentDetails = {environmentFailureReasons: {}, overallDeploymentStatus: PENDING_DEPLOYMENT} - a profile-backed project starts out not yet deployed.
  Emulator: answers 201 but omits domainUnitId and environmentDeploymentDetails entirely and emits both timestamps as bare epoch numbers.
  Why: a caller that needs the project's domain unit to apply governance (ownership, policies) has to guess it, an SDK parsing the modeled date-time timestamps fails or yields nothing, and a caller that waits for deployment has no member to read at all.
  Fix: the CreateProject handler's output projection plus the Project record in src/state.rs (it must carry the resolved domain unit and a deployment status for profile-backed projects); the timestamps belong to the shared project timestamp serialization.
  Traces: datazone-asset-attribute-metadata-put-then-batch-get#setup#6 (representative); the same cluster also covers datazone-asset-governed-terms-associate-disassociate#setup#6.

Cause 2 of 3: GetProject repeats the same omissions, also drops projectType, and never lets a deployment wait terminate.
  AWS: Smithy models GetProject as GET /v2/domains/{domainIdentifier}/projects/{identifier}, HTTP 200, with the same domainUnitId, environmentDeploymentDetails and @timestampFormat "date-time" timestamps. Recorded behavior only for projectType: the recorded 200 carries a projectType member (e.g. the closed/V1 project kind) that this bundled model revision does not declare, so its value set is recorded, not modeled. The recording shows the profile-backed project settling on environmentDeploymentDetails.overallDeploymentStatus = SUCCESSFUL with environmentFailureReasons = {}.
  Emulator: answers 200 with domainUnitId, environmentDeploymentDetails and projectType all absent and the timestamps as epoch numbers; a poll of environmentDeploymentDetails.overallDeploymentStatus for SUCCESSFUL therefore fails after 60 attempts because the member is never present.
  Why: the documented way to use projectProfileId is to create the project and then wait for its environments to deploy; against the emulator that wait never terminates and a failed deployment is indistinguishable from a succeeding one, so the whole project-profile workflow is unusable.
  Fix: the GetProject handler's output projection and the Project record it reads from (a deployment status settled by the existing clock, the way settle_clock already drives the domain lifecycle).
  Traces: datazone-asset-attribute-metadata-put-then-batch-get#setup#7.

Cause 3 of 3: the same GetProject deployment-status wait fails on its own, with no other diverging member.
  AWS: same GetProject citation - environmentDeploymentDetails.overallDeploymentStatus must reach a terminal value (SUCCESSFUL, or FAILED_VALIDATION / FAILED_DEPLOYMENT with environmentFailureReasons naming the failing environment) for a project created from a project profile.
  Emulator: 200 bodies in which the member is absent on every one of 60 polled attempts, so the status never enters the allowed set. This cluster isolates the deployment-status fault from the projection faults in Cause 2, which is why it replays as its own cluster.
  Why: as Cause 2 - a client polling for deployment completion hangs forever.
  Fix: the same project deployment state and GetProject projection as Cause 2.
  Traces: datazone-asset-governed-terms-associate-disassociate#setup#7.

Open issues that do NOT cover these clusters (the replay reports all three with an empty owned_by): 20261209T121748Z-datazone-project-responses-serialize-timestamps-as-numbers-and.md owns the numeric-timestamp / missing-domainUnitId-and-projectType defect only on OTHER fixtures' clusters (CreateProject/GetProject/UpdateProject/ListProjectMemberships in the project-rename and asset-filter fixtures) and does not mention environmentDeploymentDetails; 20261215T201428Z-datazone-getproject-createproject-never-report-environmentdeploymentdetails-so-a.md is a BEHAVIORAL issue grounded in two check ids and carries no wire replay key, so none of these three fixture steps are exercised by it.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 783 steps, 580 passed, 179 mismatched, 24 blocked, score 74.1%, 52 divergence clusters. All three clusters carry stub_path="" and owned_by=[].

Cause 1 - CreateProject, expected 201, actual 201 (cluster of 2 steps):
  $.domainUnitId: missing (expected the project's domain unit id, got None)
  $.environmentDeploymentDetails: missing (expected {'environmentFailureReasons': {}, 'overallDeploymentStatus': 'PENDING_DEPLOYMENT'}, got None)
  $.createdAt / $.lastUpdatedAt: value_mismatch (expected a date-time string, shape-asserted; got 1797377760)
  Members: datazone-asset-attribute-metadata-put-then-batch-get#setup#6, datazone-asset-governed-terms-associate-disassociate#setup#6. The ids and epoch numbers are per-run values; the defect is the absent members and the wire form.

Cause 2 - GetProject, expected 200, actual 200 (cluster of 1 step):
  $.domainUnitId: missing (expected the project's domain unit id, got None)
  $.environmentDeploymentDetails: missing (expected {'environmentFailureReasons': {}, 'overallDeploymentStatus': 'SUCCESSFUL'}, got None)
  $.projectType: missing (expected the recorded project kind, got None)
  $.createdAt / $.lastUpdatedAt: value_mismatch (expected date-time string, got 1797377760)
  $.environmentDeploymentDetails.overallDeploymentStatus: poll: not in ['SUCCESSFUL'] after 60 attempt(s) (got None)
  Member: datazone-asset-attribute-metadata-put-then-batch-get#setup#7.

Cause 3 - GetProject, expected 200, actual 200 (cluster of 1 step):
  $.environmentDeploymentDetails.overallDeploymentStatus: poll: not in ['SUCCESSFUL'] after 60 attempt(s) (got None)
  Member: datazone-asset-governed-terms-associate-disassociate#setup#7.

No HTTP status, error code or error message diverges for any of the three causes; these are body-content and state defects.

Smithy cited: CreateProjectOutput.domainUnitId -> DomainUnitId; CreateProjectOutput.environmentDeploymentDetails -> EnvironmentDeploymentDetails; GetProjectOutput.environmentDeploymentDetails -> EnvironmentDeploymentDetails; OverallDeploymentStatus enum [PENDING_DEPLOYMENT, IN_PROGRESS, SUCCESSFUL, FAILED_VALIDATION, FAILED_DEPLOYMENT]; CreateProjectOutput/GetProjectOutput createdAt & lastUpdatedAt -> Timestamp with @timestampFormat date-time. projectType is not declared in this model revision - recorded behavior only.

## Steps to Reproduce
1. git_clone the project repo and build/boot the emulator from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: fixture datazone-asset-attribute-metadata-put-then-batch-get, step setup#6 - CreateDomain (V2), CreateProjectProfile, then POST /v2/domains/{domainId}/projects with that projectProfileId. Read the 201 body: no domainUnitId, no environmentDeploymentDetails, and createdAt/lastUpdatedAt are epoch numbers. Repeats at datazone-asset-governed-terms-associate-disassociate#setup#6.
4. Cause 2: same fixture, step setup#7 - GET /v2/domains/{domainId}/projects/{projectId} repeatedly. The 200 body never carries domainUnitId, projectType or environmentDeploymentDetails, so the poll for overallDeploymentStatus=SUCCESSFUL exhausts its 60 attempts.
5. Cause 3: fixture datazone-asset-governed-terms-associate-disassociate, step setup#7 - the same GetProject deployment wait, which fails with the deployment status as its only diverging key.
6. Re-replay those three fixture steps to confirm the fix.
