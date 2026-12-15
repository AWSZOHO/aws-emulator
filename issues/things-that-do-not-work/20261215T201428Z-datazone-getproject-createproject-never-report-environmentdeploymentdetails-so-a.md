Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datazone.associate-governed-terms-disabled-term-rejected datazone.governed-term-carries-into-published-asset-listing
Issue-Shape-Id: com.amazonaws.datazone#DataZone
Issue-Key: datazone.associate-governed-terms-disabled-term-rejected|<lambda>#7|KeyError|lambda p: p["environmentDeploymentDetails"]["overallDeploymentStatus"]
Issue-Key: datazone.governed-term-carries-into-published-asset-listing|<lambda>#7|KeyError|lambda p: p["environmentDeploymentDetails"]["overallDeploymentStatus"]
Issue-Finder-Service: com.amazonaws.datazone#DataZone
Issue-Trace-Services: com.amazonaws.datazone#DataZone
Issue-Commit: f14ea6d81f4ca84dea1ebfdbe38c20f5b2346143

# datazone GetProject/CreateProject never report environmentDeploymentDetails, so a project created from a project profile never reaches a deployment status

> _Note: this issue was identified against the code base at commit `f14ea6d81f4ca84dea1ebfdbe38c20f5b2346143`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProject

## Description
Cause 1 of 1: the project read and create projections hard-code `environmentDeploymentDetails` to absent, so a client that waits for a project created from a project profile to finish deploying never sees a deployment status at all and the whole project-profile workflow is unusable.

AWS: Smithy `GetProject` output (GET /v2/domains/{domainIdentifier}/projects/{identifier}, 200) and `CreateProject` output (POST /v2/domains/{domainIdentifier}/projects, 201) both declare the member `environmentDeploymentDetails` targeting the structure `EnvironmentDeploymentDetails {overallDeploymentStatus: OverallDeploymentStatus, environmentFailureReasons: EnvironmentFailureReasons}`, documented as "The environment deployment status of a project" / "The overall deployment status of the environment." `OverallDeploymentStatus` is the enum PENDING_DEPLOYMENT | IN_PROGRESS | SUCCESSFUL | FAILED_VALIDATION | FAILED_DEPLOYMENT. A project created in a V2 domain with a `projectProfileId` deploys the profile's environment configurations, and AWS reports that progress in this member: the project is first readable with a non-terminal status (PENDING_DEPLOYMENT/IN_PROGRESS) and then settles on a terminal one (SUCCESSFUL, or FAILED_VALIDATION/FAILED_DEPLOYMENT with `environmentFailureReasons` naming the failing environment). The status values and the member are the model's; the ordering of the transitions is recorded/documented behavior only.

Emulator: `CreateProject` 201 and every subsequent `GetProject` 200 omit the key entirely. `services/service-com-amazonaws-datazone-datazone/src/ops/get_project.rs` builds its output with `environment_deployment_details: None`, and `src/ops/create_project.rs` does the same; the `Project` record in `src/state.rs` carries no deployment state to project from, so no call can ever report one. The two failing checks both die with `KeyError: 'environmentDeploymentDetails'` while polling `GetProject` for `p["environmentDeploymentDetails"]["overallDeploymentStatus"]`, i.e. before they reach the governance behavior they were written to exercise.

Why: a client cannot tell whether a project's environments are still deploying, have deployed, or failed. Every caller that creates a project from a project profile and then waits for deployment (the documented way to use `projectProfileId`) either crashes on the absent member or waits forever, and a failed deployment is reported as no failure at all because `environmentFailureReasons` is never emitted either.

Fix: the project state (`src/state.rs` `Project`: record a deployment status settled by the existing clock, as `settle_clock` already does for the domain lifecycle) plus the two projections that build the member — the `CreateProject` handler and the `GetProject` handler. A project created WITHOUT a `projectProfileId` has no environments to deploy and AWS omits the member there, so the member must be emitted for profile-backed projects, not unconditionally.

Note: open issue 20261209T121748Z-datazone-project-responses-serialize-timestamps-as-numbers-and.md also touches these handlers but covers different members (numeric createdAt/lastUpdatedAt, missing domainUnitId/projectType, UpdateProject 409, membership owner); it does not mention environmentDeploymentDetails and does not cover this cause.

Traces: datazone.associate-governed-terms-disabled-term-rejected, datazone.governed-term-carries-into-published-asset-listing.

## Evidence
Replay of simparity-behavioral-aws-v1 (datazone 62/75).

- [error] datazone.associate-governed-terms-disabled-term-rejected:
  File "check_datazone_associate_governed_terms_disabled_term_rejected.py", line 139, in <lambda>
    lambda p: p["environmentDeploymentDetails"]["overallDeploymentStatus"]
  KeyError: 'environmentDeploymentDetails'
  The check creates a V2 domain, a project profile (status ENABLED) and a project with that `projectProfileId`, then waits for GetProject's `environmentDeploymentDetails.overallDeploymentStatus` to be one of SUCCESSFUL / FAILED_VALIDATION / FAILED_DEPLOYMENT.

- [error] datazone.governed-term-carries-into-published-asset-listing: identical failure at line 140, same lambda, same KeyError.

Emulator source: services/service-com-amazonaws-datazone-datazone/src/ops/get_project.rs:238 `environment_deployment_details: None,` and services/service-com-amazonaws-datazone-datazone/src/ops/create_project.rs:364 `environment_deployment_details: None,` (comment: "No environments were configured, so there is no user parameter set and no deployment to report.").

Model (services/service-com-amazonaws-datazone-datazone/smithy-model/com-amazonaws-datazone-datazone.json): GetProjectOutput.environmentDeploymentDetails -> EnvironmentDeploymentDetails; CreateProjectOutput.environmentDeploymentDetails -> EnvironmentDeploymentDetails; EnvironmentDeploymentDetails.overallDeploymentStatus -> OverallDeploymentStatus enum [PENDING_DEPLOYMENT, IN_PROGRESS, SUCCESSFUL, FAILED_VALIDATION, FAILED_DEPLOYMENT].

Expected: the 200/201 body carries environmentDeploymentDetails with an overallDeploymentStatus from that enum (settling on a terminal value) for a project created from a project profile. Actual: the member is absent from every response.

## Steps to Reproduce
1. CreateDomain with domainVersion=V2, singleSignOn.type=DISABLED; wait for status AVAILABLE.
2. CreateProjectProfile in that domain with status=ENABLED.
3. CreateProject in that domain with projectProfileId set to the profile's id — the 201 body has no `environmentDeploymentDetails` key.
4. GET /v2/domains/{domainId}/projects/{projectId} (GetProject) repeatedly — the 200 body never carries `environmentDeploymentDetails`, so `overallDeploymentStatus` can never be read and a deployment wait never terminates.
5. Re-replay the behavioral checks datazone.associate-governed-terms-disabled-term-rejected and datazone.governed-term-carries-into-published-asset-listing to confirm the fix (both currently raise KeyError: 'environmentDeploymentDetails').
