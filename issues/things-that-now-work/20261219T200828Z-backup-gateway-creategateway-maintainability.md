Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: e07ba2bf14c3d4e7d77ced26db019cb0f1268742

# State the store-ceiling refusal once: CreateGateway and ImportHypervisorConfiguration each open-code the same gate, log and ValidationException

_Filed: 2026-12-19T20:08:28Z_
_Operation: CreateGateway | Class: maintainability_

> _Note: this issue was identified against the code base at commit `e07ba2bf14c3d4e7d77ced26db019cb0f1268742`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate composes every other refusal CLASS in exactly one place — `crate::state::MissingResource::refusal` for a missing resource, `crate::state::resolve_resource_arn` for an unidentifiable resource ARN, `crate::state::invalid_request_parameters` for a request this service will not act on, `ComAmazonawsBackupgatewayBackuponpremisesV20210101State::resume_page_after` for an unresolvable page token, `crate::service::handler_constraint_violation` for a hand-refused member constraint — so that one condition cannot be answered two different ways.

The emulator's own STORE CEILING is the one refusal class that escaped that treatment: it is written out twice, once in `create_gateway.rs` and once in `import_hypervisor_configuration.rs`. Each copy repeats the same four parts — the `count() >= MAX_STORED_*` branch, the `tracing::info!` record with `reason = "store ceiling"`, the `ValidationException { error_code: None, .. }` construction, and the `format!` sentence that states the ceiling and names no member. The import handler's own comment asserts the two are one answer, and a test asserts the same across both operations, yet nothing in the code makes them one: a change to the shape, the `ErrorCode`, the log record or the sentence template of one copy silently leaves the other behind.

The fix is to hoist the refusal into one constructor beside the crate's other refusal constructors in `crate::state` (taking the count, the ceiling and the noun/verb the sentence differs in, and the caller's own `ValidationException` variant the way `resolve_resource_arn` and `resume_page_after` already take theirs). Every response byte — status 400, shape `ValidationException`, absent `ErrorCode`, and each sentence verbatim — and every existing test stay unchanged.

## Evidence

Copy 1 — services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/create_gateway.rs:238-256:
```
        if store.gateway_count() >= crate::state::MAX_STORED_GATEWAYS {
            tracing::info!(
                operation = "CreateGateway",
                region = %region,
                created_by = %created_by,
                outcome = "refused",
                reason = "store ceiling",
                "refused a create at this emulator's gateway-store ceiling"
            );
            return Err(CreateGatewayErrorModeled::ValidationException(ValidationException {
                error_code: None,
                message: Some(format!(
                    "This emulator stores at most {} gateways and already holds that many; \
                     delete one before creating another.",
                    crate::state::MAX_STORED_GATEWAYS
                )),
            })
            .into());
        }
```

Copy 2 — services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/import_hypervisor_configuration.rs:214-237:
```
        if store.hypervisor_count() >= crate::state::MAX_STORED_HYPERVISORS {
            // Not an AWS quota: the emulator's own store ceiling, refused the way the
            // sibling `CreateGateway` refuses its own (`MAX_STORED_GATEWAYS`) so one
            // service answers one way for the one condition.
            tracing::info!(
                operation = "ImportHypervisorConfiguration",
                region = %region,
                created_by = %created_by,
                outcome = "refused",
                reason = "store ceiling",
                "refused an import at this emulator's hypervisor-store ceiling"
            );
            return Err(ImportHypervisorConfigurationErrorModeled::ValidationException(
                ValidationException {
                    error_code: None,
                    message: Some(format!(
                        "This emulator stores at most {} hypervisors and already holds \
                         that many; delete one before importing another.",
                        crate::state::MAX_STORED_HYPERVISORS
                    )),
                },
            )
            .into());
        }
```
The comment at import_hypervisor_configuration.rs:215-217 claims the two copies are ONE answer ("refused the way the sibling `CreateGateway` refuses its own (`MAX_STORED_GATEWAYS`) so one service answers one way for the one condition"), while nothing shared composes either.

The crate's own convention the two copies break — services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:4019-4020 (on `resolve_resource_arn`):
```
/// The one place the answer to that condition is composed, as [`MissingResource::refusal`]
/// is the one place a missing resource's is.
```
and state.rs:3164-3167 (on `resume_page_after`):
```
/// Where a paginated listing of `resource_type` records of `region` under `filters`
/// starts the page the request's own `NextToken` asks for — the whole
/// token-resolution rule of this service, in one place, as [`page_limit`] is the one
/// place its page SIZE rule lives.
```

Test coverage that must stay unchanged — services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/error_census_states_what_the_handler_answers.rs:566-568:
```
/// The rows are the two operations of this service that answer a store ceiling — the ones
/// whose censuses word both conditions in one entry — so neither can drift into attributing
/// the other condition's sentence to this one.
```
and its `a_store_ceiling_refusal_states_the_ceiling_and_names_no_member` (error_census_states_what_the_handler_answers.rs:569-656) asserting `(400, Some("ValidationException"), None)`, that the sentence contains the ceiling and no `" at '"` member clause, and that no record is minted. Also covered by tests/all/gateway_lifecycle.rs:1111-1174, tests/all/hypervisor_import_is_not_deduplicated.rs:534-598 and 701-727, and tests/all/validation_census_names_every_cause.rs:118-160 and 514/526.

## Steps to Reproduce

1. Open services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/create_gateway.rs and read the store-ceiling branch at lines 238-256.
2. Open services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/import_hypervisor_configuration.rs and read the store-ceiling branch at lines 214-237: the same gate, the same `tracing::info!` fields with `reason = "store ceiling"`, the same `ValidationException { error_code: None, .. }`, and the same sentence template.
3. Note the comment at import_hypervisor_configuration.rs:215-217 asserting the two refusals are one answer for one condition, with no shared code backing that claim.
4. Compare with state.rs:4019-4020 and state.rs:3164-3167, where this crate records that every other refusal class is composed in exactly one place.
5. Confirm the behaviour is pinned across both operations by `a_store_ceiling_refusal_states_the_ceiling_and_names_no_member` in tests/all/error_census_states_what_the_handler_answers.rs:569, so hoisting the branch into one `crate::state` constructor (parameterised by the count, the ceiling and the noun/verb) leaves every response and every test unchanged.
