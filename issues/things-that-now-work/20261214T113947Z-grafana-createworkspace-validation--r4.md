Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: b75bee1c6f62b12bbc99a670d59a6ed176d44bee

# CreateWorkspace stores a workspaceDescription outside the pattern its own model documents, though the crate hand-enforces every other prose-documented form

_Filed: 2026-12-14T11:39:47Z_
_Operation: CreateWorkspace | Class: validation_

> _Note: this issue was identified against the code base at commit `b75bee1c6f62b12bbc99a670d59a6ed176d44bee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateWorkspaceRequest$workspaceDescription` documents a pattern in the MEMBER'S documentation (`^[\p{L}\p{Z}\p{N}\p{P}]{0,2048}$`), while the target shape `Description` carries only `@length(min:0,max:2048)` and no `@pattern` trait — so the request-boundary validator has no constraint to check and admits any string inside the length bound. The handler stores the member straight onto the record (`description: input.workspace_description,`) and `DescribeWorkspace` / `ListWorkspaces` then report it, so a description containing characters the documented form excludes (anything outside letters, separators, numbers and punctuation — e.g. `$`, `+`, `=`, `^`, a control character) is accepted and persisted.

This is exactly the class of constraint this crate states it enforces by hand: `src/state/pattern_refusal.rs` says a form "the model states in a member's DOCUMENTATION rather than as a `@pattern` trait" is raised as the modelled `ValidationException` through `value_outside_pattern`, and `UpdatePermissions` already does this for `User$id`/`SsoId` (`identity_outside_pattern`, a fix recorded in `20261202T232348Z-grafana-updatepermissions-validation.md`). The same CreateWorkspace handler hand-enforces three other prose-only rules (the ORGANIZATION/organizational-units rule, `organizationRoleName` vs `permissionType`, `workspaceRoleArn` required for CUSTOMER_MANAGED, the JSON `configuration`, the tag key/value bounds) but skips this one, so one prose-documented member value reaches the store through a path that checks less than its siblings. `UpdateWorkspaceRequest$workspaceDescription` carries NO documented pattern, so the gap is scoped to the create.

## Evidence

Smithy, `smithy_query(query="doc", shape="CreateWorkspaceRequest", member="workspaceDescription")`:
  "<p>A description for the workspace. This is used only to help you identify this workspace.</p> <p>Pattern: <code>^[\\p{L}\\p{Z}\\p{N}\\p{P}]{0,2048}$</code> </p>"
Smithy, `smithy_query(query="shape", shape="com.amazonaws.grafana#Description")`:
  {"type": "string", "length": {"min": 0, "max": 2048}, "sensitive": true}  — no `pattern` key, so nothing is enforced at the boundary.

The crate's own rule — services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/state/pattern_refusal.rs:12-16:
  "the door that reads a value out of the request URI (`crate::service::body_door`) states it alone, and a handler enforcing a form the model states in a member's DOCUMENTATION rather than as a `@pattern` trait — where the request walk has no constraint to check and so admits every value within the member's length — raises it as the modelled `ValidationException` ([`value_outside_pattern`])"

The sibling that does it — src/state/permissions.rs:251-255:
  "The model states that form in the MEMBER'S DOCUMENTATION and the target shape `SsoId` carries no `@pattern` trait, so the request boundary has no constraint to check and admits any string inside `@length(min: 1, max: 47)`."
and src/ops/update_permissions.rs:174-178: `if let Some(refusal) = crate::state::identity_outside_pattern(&input.update_instruction_batch) { return Err(...ValidationException(refusal).into()); }`

The handler that skips it — src/ops/create_workspace.rs:384:
  `            description: input.workspace_description,`
with no check anywhere between the authorization call (line 221) and the insert (line 445), although lines 243-333 of the same handler enforce four other prose-only rules.

Test coverage: no test in tests/all/ pins a `workspaceDescription` value outside the documented form — every description the suite sends is letters/digits/spaces/hyphens/commas (e.g. tests/all/workspace_lifecycle.rs:317 `"workspaceDescription": "bootstrap demo"`, tests/all/workspace_refusal_messages/organization_role_name_condition.rs:165 `"the combination the condition rules out"`), all of which the pattern admits, so nothing pins the current acceptance.

## Steps to Reproduce

1. POST /workspaces with a body naming the required members and `"workspaceDescription": "cost: $5 + tax = 100%"` (the `$`, `+` and `=` are outside `\p{L}\p{Z}\p{N}\p{P}`).
2. Observe 202 Accepted: the value passes the boundary (it is inside `@length(0,2048)`) and src/ops/create_workspace.rs:384 stores it unchecked.
3. GET /workspaces/{workspaceId} and see the stored description reported back verbatim.
4. Compare with PATCH /workspaces/{workspaceId}/permissions carrying a `User$id` outside the pattern `User$id` documents: that prose-only form is refused with the modelled ValidationException built by `crate::state::value_outside_pattern` (src/ops/update_permissions.rs:174-178).
