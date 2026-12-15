Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.launchwizard#LaunchWizard
Issue-Commit: 41564608172820a29363d578c7c3d3b2e4fd4090

# Tagging operations answer unmodeled NotFoundException/BadRequestException instead of the ResourceNotFoundException/ValidationException their model declares

_Filed: 2026-12-14T20:53:37Z_
_Operation: ListTagsForResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `41564608172820a29363d578c7c3d3b2e4fd4090`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All three tagging operations (`ListTagsForResource`, `TagResource`, `UntagResource`) declare `ResourceNotFoundException` (HTTP 404) and `ValidationException` (HTTP 400) in this service's own Smithy model, yet the handlers answer both of those failure modes through the UNMODELED error channel with codes the model declares no shape for: `NotFoundException` for an ARN that names no deployment, and `BadRequestException` for an ARN the service cannot parse.

Two things are wrong with this:

1. The justification written above the constant is contradicted by the model. `state.rs:1431-1433` says the not-found code is "the shared tagging layer's own not-found code, which this service's model does not declare (it declares the operation-specific `ResourceNotFoundException` the deployment reads raise)" — but the model declares `ResourceNotFoundException` on `ListTagsForResource`, `TagResource` and `UntagResource` themselves, not only on the deployment reads, and documents it as exactly this trigger: "The specified workload or deployment resource can't be found."

2. The SAME condition is answered two different ways inside this one crate. An absent `deploymentId` is answered with the modelled `ResourceNotFoundException` by `GetDeployment`, `UpdateDeployment`, `DeleteDeployment` and `ListDeploymentEvents`, and with the unmodeled `NotFoundException` by the three tagging handlers — for the same stored record, resolved out of the same `store.deployments` map, with the same `DEPLOYMENT_NOT_FOUND_MESSAGE`-class meaning. A client branching on the modelled error of `ListTagsForResource` (which an SDK generates from this model) never sees it; it gets an error code its client model has no variant for.

The same applies to the unparseable-ARN refusal: it is a 400 that the operation's declared `ValidationException` covers, answered as `BadRequestException` instead.

## Evidence

MODEL (smithy_query query="operation", operation="ListTagsForResource,TagResource,UntagResource", model_path="services/service-com-amazonaws-launchwizard-launchwizard/smithy-model/com-amazonaws-launchwizard-launchwizard.json") — identical for all three:
  "errors": [{"shape": "InternalServerException", "errorKind": "server", "httpError": 500}, {"shape": "ResourceNotFoundException", "errorKind": "client", "httpError": 404}, {"shape": "ValidationException", "errorKind": "client", "httpError": 400}]
and `ResourceNotFoundException`'s documented trigger, quoted in the handler header at ops/list_tags_for_resource.rs (modeled-contract block) and ops/tag_resource.rs:
  "* `ResourceNotFoundException` (HTTP 404) — The specified workload or deployment resource can't be found."
OPERATIONS.md:32 restates it: "**Errors:** `InternalServerException (HTTP 500)`, `ResourceNotFoundException (HTTP 404)`, `ValidationException (HTTP 400)`".

CODE — src/state.rs:1429-1435:
  /// The wire error code the tagging APIs answer for a resource that does not exist.
  ///
  /// This is the shared tagging layer's own not-found code, which this service's model
  /// does not declare (it declares the operation-specific `ResourceNotFoundException`
  /// the deployment reads raise), so it is answered through
  /// [`crate::scaffolded::Scaffolded::unmodeled`].
  pub const TAGGING_NOT_FOUND_CODE: &str = "NotFoundException";
src/state.rs:1437-1439:
  /// The wire error code the tagging APIs answer for a `resourceArn` they cannot parse.
  pub const TAGGING_BAD_REQUEST_CODE: &str = "BadRequestException";
src/state.rs:1447-1449:
  pub fn tagging_resource_not_found<E>() -> crate::scaffolded::Scaffolded<E> {
      crate::scaffolded::Scaffolded::unmodeled(TAGGING_NOT_FOUND_CODE, 404, "Resource was not found")
src/state.rs:1454-1459:
      crate::scaffolded::Scaffolded::unmodeled(TAGGING_BAD_REQUEST_CODE, 400, "Invalid input resource arn")

CALL SITES — src/ops/list_tags_for_resource.rs:149-163:
  let deployment_id = crate::state::deployment_id_in_arn(&input.resource_arn)
      .ok_or_else(crate::state::tagging_invalid_resource_arn)?;
  ...
  let Some(deployment) = store.deployments.get(deployment_id) else {
      return Err(crate::state::tagging_resource_not_found());
src/ops/tag_resource.rs:144-145 and :191-193, src/ops/untag_resource.rs:144-145 and :181-183 — the same two helpers.

REPO INCONSISTENCY (same crate, same condition) — src/ops/get_deployment.rs:151-161:
  let Some(deployment) = store.deployments.get(&input.deployment_id) else {
      return Err(GetDeploymentErrorModeled::ResourceNotFoundException(
          ResourceNotFoundException { message: Some(crate::state::DEPLOYMENT_NOT_FOUND_MESSAGE.to_string()) },
      ).into());
and src/ops/update_deployment.rs:196-204 / src/ops/list_deployment_events.rs:160-168 do the same — modelled `ResourceNotFoundException` for an absent deployment, while the tagging handlers answer `NotFoundException` for the very same lookup against the very same map.

TEST COVERAGE pinning the current (divergent) codes, with no recording cited: tests/all/resource_tagging.rs:11-13 ("refused `BadRequestException` (400)" / "refused `NotFoundException` (404)"), :331, :347, :358 (BadRequestException rows) and :387, :402, :419, :453, :464 (NotFoundException rows); tests/all/tagging_refreshes_modified_at.rs:352. By contrast tests/all/not_found_contract.rs:7-9 states the service-wide rule: "a lookup that resolves no resource answers `ResourceNotFoundException` (HTTP 404)".

## Steps to Reproduce

1. Start the emulator and create a deployment: POST /createDeployment with a seeded workload/pattern (e.g. workloadName=SAP, deploymentPatternName=SapHanaSingle).
2. Build an ARN for a deployment id the store never minted, in the minted form: arn:aws:launchwizard:us-east-1:<account>:deployment/8f1a2b3c-4d5e-6f70-8192-a3b4c5d6e7f8
3. GET /tags/<url-encoded ARN> (ListTagsForResource).
4. Observe HTTP 404 with body {"__type":"NotFoundException","message":"Resource was not found"} — a code the operation's modelled error list does not contain; an SDK client cannot match it to ResourceNotFoundException. Expected: the modelled ResourceNotFoundException the operation declares, as GetDeployment answers for the same absent deployment.
5. Repeat with POST /tags/<ARN> (TagResource) and DELETE /tags/<ARN>?tagKeys=k (UntagResource) — same unmodeled code.
6. Now use a malformed ARN (e.g. arn:aws:launchwizard::<account>:deployment/<id>, empty region) on any of the three: observe HTTP 400 {"__type":"BadRequestException","message":"Invalid input resource arn"} instead of the modelled ValidationException the operation declares.
