Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.grafana#AWSGrafanaControlPlane
Issue-Commit: b75bee1c6f62b12bbc99a670d59a6ed176d44bee

# The ORGANIZATION / workspaceOrganizationalUnits rule is built twice — once in CreateWorkspace and once in UpdateWorkspace — while its two sibling cross-member rules live in one shared helper each

_Filed: 2026-12-14T11:39:47Z_
_Operation: CreateWorkspace | Class: maintainability_

> _Note: this issue was identified against the code base at commit `b75bee1c6f62b12bbc99a670d59a6ed176d44bee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The cross-member rule `accountAccessType` documents ("If you specify ORGANIZATION, you must specify which organizational units the workspace can access in the workspaceOrganizationalUnits parameter") is implemented twice in this crate: the condition, the message, the `reason` and the one-entry `fieldList` are spelled out in full in `create_workspace.rs` and again in `update_workspace.rs`. The two copies produce byte-identical responses, so they can silently drift — one earlier divergence of exactly this kind is already recorded as fixed for this pair (`20261128T124817Z-grafana-updateworkspace-error-response.md`, where UpdateWorkspace reported `reason: OTHER` while the rest of the crate reported `FIELD_VALIDATION_FAILED`).

The crate already states the opposite practice for the two sibling rules of the very same shape: `workspace_role_arn_required` and `organization_role_name_not_permitted` each live once in `crate::state` and are called from both writers, with the comments in both handlers saying the judgement is made "through the same construction". Extracting the ORGANIZATION check into the same module (e.g. `crate::state::organizational_units_required(access_after, units_after)`) and calling it from both handlers leaves every response and every existing test unchanged.

## Evidence

Copy 1 — services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/ops/create_workspace.rs:243-262:
```
        if input.account_access_type == "ORGANIZATION"
            && input.workspace_organizational_units.as_ref().is_none_or(Vec::is_empty)
        {
            return Err(CreateWorkspaceErrorModeled::ValidationException(ValidationException {
                message: "workspaceOrganizationalUnits must name at least one organizational unit when accountAccessType is ORGANIZATION".to_string(),
                reason: "FIELD_VALIDATION_FAILED".to_string(),
                field_list: Some(vec![ValidationExceptionField { name: "workspaceOrganizationalUnits".to_string(), message: "required when accountAccessType is ORGANIZATION".to_string() }]),
            }).into());
        }
```
Copy 2 — src/ops/update_workspace.rs:338-352 (same sentence, same reason, same field entry):
```
        if access_after == "ORGANIZATION" && units_after.is_empty() {
            return Err(UpdateWorkspaceErrorModeled::ValidationException(ValidationException {
                message: "workspaceOrganizationalUnits must name at least one organizational unit when accountAccessType is ORGANIZATION".to_string(),
                reason: FIELD_VALIDATION_FAILED.to_string(),
                field_list: Some(vec![ValidationExceptionField { name: "workspaceOrganizationalUnits".to_string(), message: "required when accountAccessType is ORGANIZATION".to_string() }]),
            }).into());
        }
```
The practice the crate states for the two sibling rules — src/ops/update_workspace.rs:360-363: "The judgement is the one `CreateWorkspace`, the other writer of this record, makes on the record its own call leaves behind, so both make it through one construction." (calling `crate::state::workspace_role_arn_required` at line 372-374 and `crate::state::organization_role_name_not_permitted` at line 394-397, the same helpers create_workspace.rs:273-294 calls).

Tests that pin the current responses and must stay unchanged:
- tests/all/workspace_lifecycle.rs:1117 `organization_access_without_organizational_units_is_refused` (the create side)
- tests/all/workspace_lifecycle.rs:619 `update_workspace_mutates_only_the_members_the_request_carries`, rows at 814-832 ("switching to ORGANIZATION with no organizational units stored", "emptying the organizational units of an ORGANIZATION workspace")
- tests/all/workspace_refusal_messages/validation_exception_reason.rs:188-190 and :321-330 (the `reason` and `fieldList` both copies must report)

## Steps to Reproduce

1. Read src/ops/create_workspace.rs:243-262 and src/ops/update_workspace.rs:338-352 side by side: the same condition, sentence, reason and fieldList entry are constructed twice.
2. Read src/ops/create_workspace.rs:273-294 and src/ops/update_workspace.rs:364-399: the two sibling cross-member rules of the same shape are each built once, in `crate::state`, and called from both writers.
3. Note the already-fixed drift of this pair in 20261128T124817Z-grafana-updateworkspace-error-response.md, where one copy of a duplicated refusal reported a different `reason` than the other.
