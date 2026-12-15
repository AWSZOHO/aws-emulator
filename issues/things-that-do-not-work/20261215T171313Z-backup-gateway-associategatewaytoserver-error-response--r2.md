Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 1edf689c52cfc44d1ce1d0e39bcf796f91b44932

# The two operations that DO answer ConflictException leave its census entry as the generated model sentence, naming neither the condition nor the @required ErrorCode the handler fills

_Filed: 2026-12-15T17:13:13Z_
_Operation: AssociateGatewayToServer | Class: error-response_

> _Note: this issue was identified against the code base at commit `1edf689c52cfc44d1ce1d0e39bcf796f91b44932`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states a rule for the `## Errors` census every handler carries: an entry "has to state what THAT handler really answers it for — the condition, the status this service answers at and the `ErrorCode` the answer carries — or state that the operation never answers it", and that "the generated line restating the model's documentation is not that statement".

`AssociateGatewayToServer` and `DisassociateGatewayFromServer` are the ONLY two operations of this service whose handlers ever construct `ConflictException`, and in both files that entry is exactly the generated line and nothing else: "The operation cannot proceed because it is not supported." Neither names the condition the handler decides (a gateway already linked to a DIFFERENT server; a gateway linked to no server at all) nor the `ErrorCode` the answer carries — `GatewayAlreadyAssociated` / `GatewayNotAssociated` — although `ConflictException$ErrorCode` is `@required` in the model, so every such answer carries one and a client reading the operation's contract cannot predict its value.

That the omission is the stale half, and not a choice, is visible inside the very same files: `associate_gateway_to_server.rs` states its `ValidationException` entry in full (the condition AND `crate::state::INVALID_RESOURCE_ARN`) two lines below the bare `ConflictException` entry, and its `ResourceNotFoundException` entry explains the widening. Sibling handlers that DO NOT answer `ConflictException` annotate their entry ("No condition this handler decides establishes it — no path of it constructs the shape — so this operation never answers it"), and `TestHypervisorConfiguration`'s census was already brought up to the rule. Only the two operations that really answer the shape still carry the generated text.

The automated guard cannot catch this: `every_census_entry_says_whether_its_operation_answers_the_shape` only asserts the answered / not-answered half, and the per-entry condition+ErrorCode assertion exists only for `TestHypervisorConfiguration` (`the_configuration_tests_census_predicts_every_answer_a_client_can_get`) and, in `validation_census_names_every_cause.rs`, only for `ValidationException`.

## Evidence

The rule, stated by this crate's own test — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/error_census_states_what_the_handler_answers.rs:6-13`:
```
//! The rule under test: a census entry is the operation's own contract for the shape it
//! names, so it has to state what THAT handler really answers it for — the condition, the
//! status this service answers at and the `ErrorCode` the answer carries — or state that the
//! operation never answers it. The generated line restating the model's documentation is not
//! that statement: the shapes an operation models are the shapes it MAY answer, and this
//! service answers some of them at a status their `@httpError` does not declare and does not
//! answer others at all, so a reader holding the generated line alone is told about shapes no
//! request can produce and misled about the status of the ones it can.
```

The entry that is nothing but that generated line — `src/ops/associate_gateway_to_server.rs:84-85`:
```
//! * `ConflictException` (HTTP 409) — The operation cannot proceed because it is not
//!   supported.
```
and the same bare entry in the sibling — `src/ops/disassociate_gateway_from_server.rs:68-69`:
```
//! * `ConflictException` (HTTP 409) — The operation cannot proceed because it is not
//!   supported.
```

What those two handlers really answer it with — `src/ops/associate_gateway_to_server.rs:251-259`:
```
                crate::state::AssociationRefusal::AlreadyAssociated(current) => {
                    AssociateGatewayToServerErrorModeled::ConflictException(ConflictException {
                        error_code: crate::state::GATEWAY_ALREADY_ASSOCIATED.to_string(),
                        message: Some(crate::state::gateway_already_associated_message(
                            &current,
                        )),
                    })
                    .into()
                }
```
and `src/ops/disassociate_gateway_from_server.rs:209-221`:
```
            Err(crate::state::DisassociationRefusal::NotAssociated) => {
                return Err(
                    DisassociateGatewayFromServerErrorModeled::ConflictException(
                        ConflictException {
                            error_code: crate::state::GATEWAY_NOT_ASSOCIATED.to_string(),
                            message: Some(
                                crate::state::GATEWAY_NOT_ASSOCIATED_MESSAGE.to_string(),
                            ),
                        },
                    )
                    .into(),
                );
            }
```

The member the census omits is modelled `@required` — `smithy_query(query="shape",shape="ConflictException")`:
```
"ConflictException": {"type": "structure", "errorKind": "client", "httpError": 409, "members": {"ErrorCode": {"target": "string", "required": true, "doc": "<p>A description of why the operation is not supported.</p>"}, ...}}
```

The same file knows how to state an entry properly — `src/ops/associate_gateway_to_server.rs:86-91`:
```
//! * `ValidationException` (HTTP 400) — the service-common validation refusal, answered for
//!   a `GatewayArn` or a `ServerArn` whose region segment is not this endpoint's, or whose
//!   resource type is not the kind that member names, with `ErrorCode`
//!   [`crate::state::INVALID_RESOURCE_ARN`] — the two ends asked in the order the store
//!   resolves them. An ARN of the right region and kind that names no record is the
//!   missing resource below instead.
```
and the siblings that never answer the shape annotate it — `src/ops/delete_hypervisor.rs:64-66`:
```
//! * `ConflictException` (HTTP 409) — The operation cannot proceed because it is not
//!   supported. No condition this handler decides establishes it — no path of it constructs
//!   the shape — so this operation never answers it.
```
(identically at `src/ops/update_hypervisor.rs:79-81` and `src/ops/update_gateway_information.rs:64-66`).

The conditions and codes the census should carry are documented in state.rs — `src/state.rs:434-443` (`GATEWAY_ALREADY_ASSOCIATED`: "`ConflictException$ErrorCode` for associating a gateway that is already associated with a DIFFERENT server ... whose `ErrorCode` member is REQUIRED") and `src/state.rs:454-466` (`GATEWAY_NOT_ASSOCIATED`: "`ConflictException$ErrorCode` for disassociating a gateway that is associated with NO server").

Test coverage: the behaviour itself is pinned by `tests/all/gateway_server_association.rs` and `tests/all/gateway_server_disassociation.rs`; the census guard `tests/all/error_census_states_what_the_handler_answers.rs:94-132` only asserts the answered/not-answered half (`states_it_is_not_answered`, lines 64-69), and the per-entry condition+ErrorCode assertion at lines 259-267 runs for `test_hypervisor_configuration.rs` alone, which is why these two bare entries stand.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/error_census_states_what_the_handler_answers.rs:6-13` and read the rule this crate states for every `## Errors` entry: it must state the condition, the status and the `ErrorCode`, or state that the operation never answers the shape — "The generated line restating the model's documentation is not that statement".
2. Open `src/ops/associate_gateway_to_server.rs:84-85`: the `ConflictException` entry is exactly that generated line, with no condition and no `ErrorCode`.
3. Read the handler in the same file, `src/ops/associate_gateway_to_server.rs:251-259`: a gateway already associated with a different server IS answered with `ConflictException`, carrying `ErrorCode` `crate::state::GATEWAY_ALREADY_ASSOCIATED` and a message naming the stored server.
4. Do the same for the sibling: `src/ops/disassociate_gateway_from_server.rs:68-69` (bare entry) against `:209-221` (answers `ConflictException` with `crate::state::GATEWAY_NOT_ASSOCIATED`).
5. Confirm the omitted member is mandatory: `smithy_query(query="shape",shape="ConflictException")` -> `ErrorCode` is `"required": true`, documented "A description of why the operation is not supported." — so every such answer carries a code the contract never names.
6. Confirm the crate words such entries properly elsewhere: `src/ops/associate_gateway_to_server.rs:86-91` (its own `ValidationException` entry names condition + `INVALID_RESOURCE_ARN`) and `src/ops/delete_hypervisor.rs:64-66` / `update_hypervisor.rs:79-81` ("so this operation never answers it").
7. Confirm nothing fails today: `tests/all/error_census_states_what_the_handler_answers.rs:94-132` only checks `states_it_is_not_answered` against whether the file contains `Modeled::ConflictException`, which these two files do — so the bare entries pass the guard.
