Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.launchwizard#LaunchWizard
Issue-Commit: 0d95e0d5a13d0c0f973fb89b60d222926c05f3e3

# UpdateDeployment refuses a published workloadVersionName as "workload does not exist" unless it is the newest one

_Filed: 2026-12-13T01:10:42Z_
_Operation: UpdateDeployment | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0d95e0d5a13d0c0f973fb89b60d222926c05f3e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateDeployment` judges the request's `workloadVersionName` by equality with the pattern record's single `workload_version_name` (the NEWEST entry of the catalogue entry's version line) and answers anything else with the workload-not-found 404 — even though the seeded catalogue builds a workload's version line and its deployment pattern's published versions from the SAME list, so the older entries of that line are versions the catalogue demonstrably holds for that workload (`GetDeploymentPatternVersion` / `ListDeploymentPatternVersions` report them with 200).

The handler's own comment above the check states the looser rule it does not implement ("has to be one the catalogue holds for this deployment's workload and pattern"), and the sibling member a dozen lines below is judged by exactly that looser rule: `deploymentPatternVersionName` is accepted for ANY entry of the same list (`DeploymentPattern::update_target_refusal` -> `self.version(version).is_none()`). So one and the same string drawn from `workload.versions` (e.g. "1.0.1" for the SAP entry) is applied when it arrives on `deploymentPatternVersionName` and refused with `ResourceNotFoundException` "The specified workload does not exist or insufficient permissions." when it arrives on `workloadVersionName`.

Two consequences, both of the same class:
* the 404 names the wrong missing resource kind — the workload exists and the catalogue publishes it at the named version;
* the member is inert. `CreateDeployment` stores `workload_version_name` from `pattern.workload_version_name`, so the only value an update can ever name without a 404 is the one the deployment already deploys — which is accepted and moves nothing, while the pattern-version member refuses the already-deployed value outright (`UpdateTargetRefusal::AlreadyDeployed`). The two version members therefore disagree both about older published versions and about the already-deployed version.

No existing test covers this: the suites only drive versions the catalogue does not publish at all, and the current version.

## Evidence

The check, and the comment above it stating the rule it does not implement — services/service-com-amazonaws-launchwizard-launchwizard/src/ops/update_deployment.rs:244-266:
```
244  // A version the caller names has to be one the catalogue holds for this
245  // deployment's workload and pattern: naming one it does not is a resource that
246  // cannot be found rather than a setting that is merely odd. ...
255  if input
256      .workload_version_name
257      .as_ref()
258      .is_some_and(|requested| *requested != pattern.workload_version_name)
259  {
260      return Err(UpdateDeploymentErrorModeled::ResourceNotFoundException(
261          ResourceNotFoundException {
262              message: Some(crate::state::WORKLOAD_NOT_FOUND_MESSAGE.to_string()),
```

The sibling member in the SAME handler, judged by the looser rule — update_deployment.rs:279-290 calls `pattern.update_target_refusal(&deployed_pattern_version, requested)`, whose Unpublished arm is state.rs:519-521:
```
519  if self.version(version).is_none() {
520      Some(UpdateTargetRefusal::Unpublished)
```
and `DeploymentPattern::version` (state.rs:446-450) searches `self.versions`, the pattern's whole published line.

Both lines come from ONE seeded list — services/service-com-amazonaws-launchwizard-launchwizard/src/state/catalogue.rs:2301-2320:
```
2301  let current_version = workload.versions.first().copied().unwrap_or_default();
...
2315  workload_version_name: current_version.to_string(),
2316  versions: seeded_pattern_versions(
2317      workload.versions,
```
so `workload_version_name` is only `workload.versions[0]` while `versions` is every entry of `workload.versions` (e.g. the SAP-family rows seed `versions: &["1.0.27", "1.0.1", "1.0.0"]`, cf. catalogue.rs:2264 for the DeepRacer row `versions: &["1.3.1", "1.3.0", "1.2.0"]`).

The catalogue's own statement of what it holds for a workload — state.rs:120-124:
```
/// Every `DeploymentPatternVersionName` the catalogue publishes for a deployment pattern
/// of the workload `workload`, NEWEST FIRST — the first entry is the version that
/// workload's patterns currently deploy, which is the one `ListWorkloadDeploymentPatterns`
/// and `GetWorkloadDeploymentPattern` report as BOTH `workloadVersionName` and
/// `deploymentPatternVersionName`.
```

Test coverage that does NOT pin this case: tests/all/not_found_resource_kind.rs:60-74 drives `workloadVersionName` only with values where "none of them is an entry of `state::catalogue_pattern_versions`"; tests/all/deployment_update.rs:904-909 uses the same four absent values, and lines 882-887/959-963 only ever submit `data["workloadVersionName"]` — the CURRENT version — as the accepted case, under the comment "The versions the catalogue publishes for this pattern are accepted, together and one at a time."

(No fixed issue covers `workloadVersionName`: the resolved backlog for this service concerns the catalogue seed, GetWorkload's icon/doc URL and ListDeploymentPatternVersions' page scope.)

## Steps to Reproduce

1. POST /getWorkloadDeploymentPattern with {"workloadName": "SAP", "deploymentPatternName": "SapHanaHA"} and note the reported workloadVersionName (the newest entry of the entry's line, e.g. "1.0.27").
2. POST /listDeploymentPatternVersions with the same workload and pattern and observe that the published line also carries the older entries of the SAME seeded list (e.g. "1.0.1", "1.0.0"); POST /getDeploymentPatternVersion for "1.0.1" and observe HTTP 200 — the catalogue holds that version for this workload's pattern.
3. POST /createDeployment for that workload/pattern with conforming specifications and poll /getDeployment until status COMPLETED (an in-flight lifecycle refuses updates).
4. POST /updateDeployment with {deploymentId, specifications: <conforming>, "workloadVersionName": "1.0.1", "dryRun": false, "force": false}: the emulator answers HTTP 404 ResourceNotFoundException "The specified workload does not exist or insufficient permissions." for a version the catalogue just reported.
5. POST the same /updateDeployment body with "deploymentPatternVersionName": "1.0.1" instead: the identical string is accepted and the update is applied (status UPDATE_IN_PROGRESS) — one list, two contradictory answers.
6. POST /updateDeployment with "workloadVersionName" set to the CURRENT version: accepted, but it moves no version, while the same experiment on "deploymentPatternVersionName" is refused as already deployed — so no value of workloadVersionName can ever move anything.
