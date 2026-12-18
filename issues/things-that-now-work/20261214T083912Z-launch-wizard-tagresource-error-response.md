Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.launchwizard#LaunchWizard
Issue-Commit: 1fcd5a2c9ad2fa2315aa07d511782470e898e27c

# Tagging operations answer unmodeled NotFoundException/BadRequestException for failure modes the model binds to ResourceNotFoundException/ValidationException

_Filed: 2026-12-14T08:39:12Z_
_Operation: TagResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `1fcd5a2c9ad2fa2315aa07d511782470e898e27c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

All three tagging operations (`TagResource`, `UntagResource`, `ListTagsForResource`) declare exactly three errors in this service's model: `InternalServerException` (500), `ResourceNotFoundException` (404) and `ValidationException` (400). The handlers nevertheless answer two of those failure modes through the UNMODELED error channel:

* a `resourceArn` that names no stored deployment -> `crate::state::tagging_resource_not_found()`, which emits the code `NotFoundException` at 404 instead of the modelled `ResourceNotFoundException`;
* a `resourceArn` the service cannot parse -> `crate::state::tagging_invalid_resource_arn()`, which emits `BadRequestException` at 400 instead of the modelled `ValidationException`.

The in-crate justification for using the unmodeled channel misstates the model: the doc comment above `TAGGING_NOT_FOUND_CODE` says the model "declares ... the operation-specific `ResourceNotFoundException` the deployment reads raise", i.e. that the tagging operations themselves have no such modelled error — but the crate's own generated `OPERATIONS.md` lists `ResourceNotFoundException (HTTP 404)` and `ValidationException (HTTP 400)` for each of the three tagging routes. Contrast the sibling unmodeled code in the same module, `DRY_RUN_OPERATION_CODE`, whose comment correctly observes the code is one "which this service's model declares no shape for" — for the tagging codes the model does declare shapes.

The same inconsistency shows up inside one handler: `ops/tag_resource.rs` reports a malformed TAG MAP through the modelled `TagResourceErrorModeled::ValidationException`, while a malformed `resourceArn` in the very same request goes out as the unmodeled `BadRequestException`. A client that branches on the modelled error shape (the only thing the model lets it compile against) sees an unknown error code for the most common tagging failure — tagging a deployment that does not exist. Either the modelled errors should be used, or the comment should be corrected to cite the recording that justifies the divergence; as written the crate contradicts its own model documentation.

## Evidence

Model/OPERATIONS.md (generated from the model) — services/service-com-amazonaws-launchwizard-launchwizard/OPERATIONS.md:32 `## ListTagsForResource ... - **Errors:** `InternalServerException (HTTP 500)`, `ResourceNotFoundException (HTTP 404)`, `ValidationException (HTTP 400)``; :39 (TagResource) and :47 (UntagResource) carry the identical error list. `smithy_query(query="operation", operation="TagResource")` confirms: `"errors": [... {"shape": "ResourceNotFoundException", "errorKind": "client", "httpError": 404}, {"shape": "ValidationException", "errorKind": "client", "httpError": 400}]`.

Handler/state side — services/service-com-amazonaws-launchwizard-launchwizard/src/state.rs:1424-1430:
```
/// The wire error code the tagging APIs answer for a resource that does not exist.
///
/// This is the shared tagging layer's own not-found code, which this service's model
/// does not declare (it declares the operation-specific `ResourceNotFoundException`
/// the deployment reads raise), so it is answered through
/// [`crate::scaffolded::Scaffolded::unmodeled`].
pub const TAGGING_NOT_FOUND_CODE: &str = "NotFoundException";
```
state.rs:1442-1444: `pub fn tagging_resource_not_found<E>() -> crate::scaffolded::Scaffolded<E> { crate::scaffolded::Scaffolded::unmodeled(TAGGING_NOT_FOUND_CODE, 404, "Resource was not found") }`
state.rs:1449-1455: `tagging_invalid_resource_arn` -> `Scaffolded::unmodeled(TAGGING_BAD_REQUEST_CODE, 400, "Invalid input resource arn")` with `TAGGING_BAD_REQUEST_CODE: &str = "BadRequestException"` (state.rs:1434).

Same-handler inconsistency — src/ops/tag_resource.rs:191-203:
```
let Some(deployment) = store.deployments.get_mut(&deployment_id) else {
    return Err(crate::state::tagging_resource_not_found());
};
// 4. Only now what step 2 found about the map the caller sent.
if let Some(message) = refusal {
    return Err(
        TagResourceErrorModeled::ValidationException(ValidationException {
            message: Some(message),
        })
        .into(),
    );
}
```
and src/ops/tag_resource.rs:144-146 / untag_resource.rs:144-146 / list_tags_for_resource.rs:149-150 all route the ARN failure through `crate::state::tagging_invalid_resource_arn`.

Contrast with the justified unmodeled code in the same module — state.rs:1460-1466: "The code is the one that documentation names, which this service's model declares no shape for".

Test coverage that currently pins the unmodeled codes (no recording cited, the stated rule is the ORDER of the checks, not the codes): tests/all/resource_tagging.rs:7-15 ("The rule under test is an ORDER ... refused `BadRequestException` (400) ... refused `NotFoundException` (404)"), with assertions at tests/all/resource_tagging.rs:331, 387, 402, 419, 453, 464 and tests/all/tagging_refreshes_modified_at.rs:352.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-launchwizard-launchwizard/OPERATIONS.md:26-47` (or run `smithy_query(query="operation", operation="TagResource,UntagResource,ListTagsForResource")`) and note each tagging operation declares `ResourceNotFoundException` (404) and `ValidationException` (400).
2. Open `src/state.rs:1424-1455` and note `tagging_resource_not_found()` answers the unmodeled code `NotFoundException` and `tagging_invalid_resource_arn()` the unmodeled code `BadRequestException`, justified by a comment asserting the model declares `ResourceNotFoundException` only for "the deployment reads".
3. Call `GET /tags/arn:aws:launchwizard:us-east-1:<account>:deployment/8f1a2b3c-4d5e-6f70-8192-a3b4c5d6e7f8` (a well-formed ARN naming no stored deployment): the response carries error code `NotFoundException`, not the modelled `ResourceNotFoundException` an SDK client deserializes.
4. Call `POST /tags/not-an-arn` with a valid tag map: the response carries `BadRequestException` 400, while the same handler reports a malformed tag map as the modelled `ValidationException` 400 (src/ops/tag_resource.rs:196-203).
