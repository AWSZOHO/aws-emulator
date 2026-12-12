Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.ssmsap#SsmSap
Issue-Commit: a4cbcfde66753cdc77bdeb9f3708ace80cd3e54c

# ListOperations refuses a `StatusMessage` filter name its sibling listing admits on the same stated basis

_Filed: 2026-12-12T22:33:06Z_
_Operation: ListOperations | Class: validation_

> _Note: this issue was identified against the code base at commit `a4cbcfde66753cdc77bdeb9f3708ace80cd3e54c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate derives each filtered listing's `Filter$Name` catalogue by one stated rule: "the string-valued members the model gives <the shape that listing returns> — every one of them ... so every value a reported row carries can be filtered by and none of them is refused as unknown". `ListConfigurationCheckOperations` applies that rule literally and admits `StatusMessage`, and `StoredConfigurationCheckOperation::filter_attribute` compares against it. `ListOperations` returns `Operation`, which the model also gives a string `StatusMessage` member that the handler's projection reports, and `StoredOperation` holds that value — yet `OPERATION_FILTER_NAMES` leaves it out and `StoredOperation::filter_attribute` has no arm for it, so `validate_filters` refuses the request with a `ValidationException` naming the member as outside the catalogue. The same filter, on the same kind of member, is served by one listing of this crate and refused 400 by the other; the only reason given for the exclusion is self-referential ("claims no wider a basis than the six names it holds"), not an implementation or fidelity obstacle — the attribute is present and projected.

## Evidence

The rule, and the sibling that follows it: `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4433-4450` — "The `Name` values a `ListConfigurationCheckOperations` filter may carry: the string-valued members the model gives `ConfigurationCheckOperation`, which is the shape that listing returns — every one of them, spelled and ordered as that shape declares them ... so every value a reported row carries can be filtered by and none of them is refused as unknown." followed by `pub const CONFIGURATION_CHECK_FILTER_NAMES: &[&str] = &[ "Id", "ApplicationId", "Status", "StatusMessage", ... ];` and `services/service-com-amazonaws-ssmsap-ssmsap/src/state/configuration_checks.rs:1026` — `"StatusMessage" => self.status_message.as_deref(),`.

The side that breaks it: `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:4452-4464` — "The `Name` values a `ListOperations` filter may carry: the identifying and status members the model gives `Operation`, which is the shape that listing returns — its `StatusMessage` is deliberately not among them, so this catalogue claims no wider a basis than the six names it holds." with `pub const OPERATION_FILTER_NAMES: &[&str] = &[ "Id", "Type", "Status", "ResourceType", "ResourceId", "ResourceArn" ];`, and `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:1928-1938` — `pub fn filter_attribute(&self, name: &str) -> Option<&str> { match name { "Id" => ..., "ResourceArn" => Some(self.resource_arn.as_str()), _ => None } }` (no `StatusMessage` arm).

The value exists and is reported: `services/service-com-amazonaws-ssmsap-ssmsap/src/state.rs:1691` — `pub status_message: Option<String>,` on `StoredOperation`, and `state.rs:1946` — `status_message: self.status_message.clone(),` in `StoredOperation::view()`. The model declares it: `smithy_query(query="shape", shape="Operation")` gives `"StatusMessage": {"target": "String", "doc": "<p>The status message of the operation.</p>"}`.

The refusal path: `services/service-com-amazonaws-ssmsap-ssmsap/src/ops/list_operations.rs:171-176` — `crate::state::validate_filters(&filters, crate::state::FilterOperators::Modelled, crate::state::OPERATION_FILTER_NAMES).map_err(ListOperationsErrorModeled::ValidationException)?;` and `state.rs:4609` — `value_within_catalogue("Filter Name", allowed_names, &filter.name)?;`.

Test coverage: `tests/all/filter_validation.rs` drives both catalogues off these same constants (it imports `OPERATION_FILTER_NAMES` and `OPERATION_EVENT_FILTER_NAMES` at line 30) and `tests/all/list_operations.rs` / `tests/all/configuration_check_filter_members.rs` exercise the per-listing name sets, so the asymmetry is carried by the constants rather than pinned by a hand-written expectation about `StatusMessage`.

## Steps to Reproduce

1. Register an application whose registration fails (e.g. on an EC2 instance the mounted EC2 does not hold), so its `RegisterApplication` operation record settles with a non-empty `StatusMessage`.
2. POST /list-configuration-check-operations with `{"ApplicationId": "<id>", "Filters": [{"Name": "StatusMessage", "Value": "<text>", "Operator": "Equals"}]}` — the filter name is accepted and the listing is served.
3. POST /list-operations with `{"ApplicationId": "<id>", "Filters": [{"Name": "StatusMessage", "Value": "<text>", "Operator": "Equals"}]}`.
4. Observe HTTP 400 `ValidationException` refusing `Filter Name` as outside the catalogue, even though `Operation$StatusMessage` is a string member the listing's own rows report and `StoredOperation` holds.
