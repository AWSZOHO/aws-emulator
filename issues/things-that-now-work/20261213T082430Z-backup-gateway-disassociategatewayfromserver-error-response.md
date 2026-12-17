Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 747094b330495ac667623a2770a089cc5076583b

# The refusal-status rule says every client refusal of this service answers HTTP 400 "whatever status the modelled error shape's @httpError declares", while the two ConflictException refusals answer the modelled 409 and are absent from the census that states it

_Filed: 2026-12-13T08:24:30Z_
_Operation: DisassociateGatewayFromServer | Class: error-response_

> _Note: this issue was identified against the code base at commit `747094b330495ac667623a2770a089cc5076583b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/refusals_name_the_condition.rs` is this crate's one statement of HOW it refuses a client request. Its rule is phrased without exception: "a client refusal of this service answers HTTP 400 — whatever status the modelled error shape's `@httpError` declares". Two client refusals of this crate do not: `DisassociateGatewayFromServer`'s `GatewayNotAssociated` and `AssociateGatewayToServer`'s `GatewayAlreadyAssociated` are returned as `Scaffolded::Modeled(ConflictException { .. })`, which keeps the shape's own `@httpError` of 409 — and that 409 is deliberate, pinned by two other suites and required by `src/state.rs`'s own wording for both constants ("the requirement is the shape, its status and the `ErrorCode`").

The suite's census of the class it spans never names either condition: it enumerates seven conditions and none of them is "a gateway already associated with another server" or "a gateway associated with no server", and the file can not even express a 409 row — its only two `Refusal` constructors hard-code `status: 400`. So the one place a reader goes to learn which status a refusal of this service carries states a universal rule that two of the service's own refusals contradict, and nothing in the file carves them out.

The companion suite `overridden_refusal_status_is_one_answer.rs` states the narrower, correct rule — only TWO conditions take a status the shape does not declare (a missing resource, and the metadata-sync property-mappings precondition), both 400 — so the crate holds two incompatible statements of the same rule. A maintainer who trusts the broad one will "fix" the two ConflictException refusals to 400, changing wire behaviour and breaking `gateway_server_disassociation.rs` / `gateway_server_association.rs`; a maintainer who trusts the narrow one is left with a census that silently omits two of the service's refusal conditions.

Secondary symptom of the same omission, same clause: the rule also says a refusal "words it in the FIXED sentence AWS states for that condition, which carries no part of the request: no ARN, no host, no name, no identifier the caller sent", while `crate::state::gateway_already_associated_message` formats a stored server ARN into its sentence — another refusal of this service that the sentence-level half of the rule does not describe and the table does not hold.

## Evidence

The rule, stated without exception — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/refusals_name_the_condition.rs:5-6`:
```
//! The rule under test: a client refusal of this service answers HTTP 400 — whatever status
//! the modelled error shape's `@httpError` declares — states in `ErrorCode` the condition
```
The census of the class it spans, which names neither conflict condition — `tests/all/refusals_name_the_condition.rs:17-23`:
```
//! The table below spans the class: every condition this service refuses a request for a
//! resource it cannot resolve with — a missing gateway, a missing hypervisor, a hypervisor
//! that carries no property mappings, a missing virtual machine, an ARN that identifies no
//! resource of this endpoint at all, a request whose parameters
//! the service will not act on, and a request only a gateway can carry out for a hypervisor
//! no gateway serves — each asked for through the operations that reach it
```
The file's only two refusal constructors, both hard-coding 400, so no 409 row is expressible — `tests/all/refusals_name_the_condition.rs:70-78` and `:80-88`:
```
/// The modelled `ResourceNotFoundException`, as this service answers it.
fn not_found(error_code: &'static str, message: &'static str) -> Refusal {
    Refusal {
        status: 400,
...
/// The common `ValidationException`, as this service answers it.
fn invalid(error_code: &'static str, message: &'static str) -> Refusal {
    Refusal {
        status: 400,
```
(`grep -n 'Conflict|409|ASSOCIATED' tests/all/refusals_name_the_condition.rs` -> no match.)

The refusal that contradicts it — `src/ops/disassociate_gateway_from_server.rs:209-221`:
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
`.into()` lifts it to `Scaffolded::Modeled` (`src/ops/disassociate_gateway_from_server.rs` alias; `src/scaffolded.rs:311` `Self::Modeled(e) => e.http_status()`), so the status is the shape's — `smithy_query(query="operation",operation="DisassociateGatewayFromServer")` -> `{"shape": "ConflictException", "errorKind": "client", "httpError": 409}`. The sibling does the same at `src/ops/associate_gateway_to_server.rs:240-248`.

That the 409 is the crate's deliberate answer, not an oversight — `src/state.rs:452-456`:
```
/// See [`GATEWAY_NOT_ASSOCIATED`]: the sentence the refusal states, phrased like
/// [`gateway_already_associated_message`] so the two halves of one link are worded alike.
/// AWS publishes no wording for the member, so this sentence is an example; the
/// requirement is the shape, its status and the `ErrorCode`.
pub const GATEWAY_NOT_ASSOCIATED_MESSAGE: &str = "The gateway is not associated with a server.";
```
and pinned over the wire — `tests/all/gateway_server_disassociation.rs:223`:
```
                        (409, Some("ConflictException"), Some(GATEWAY_NOT_ASSOCIATED)),
```
with `tests/all/gateway_server_disassociation.rs:620-621` and `tests/all/gateway_server_association.rs:595-600` doing the same for `GatewayAlreadyAssociated`.

The narrower, correct statement of the same rule elsewhere in the crate — `tests/all/overridden_refusal_status_is_one_answer.rs:8-13`:
```
//! The two conditions this service states such a status for are the ones under test here:
//! a resource it holds no record of, built by `MissingResource::refusal` and answered at
//! `MissingResource::status`, and the property-mappings precondition of a metadata sync,
//! answered at `MAPPINGS_NOT_CONFIGURED_STATUS`. Both answer 400 while keeping the modelled
//! shape, its members and its wire discriminator
```

The sentence-level half of the same clause, against a non-fixed sentence — `src/state.rs:429-436`:
```
/// See [`GATEWAY_ALREADY_ASSOCIATED`]: the sentence the refusal states, naming the server
/// the gateway is associated with — read off the stored link, so the caller learns which
/// server it has to disassociate the gateway from.
...
pub fn gateway_already_associated_message(server_arn: &str) -> String {
    format!("The gateway is already associated with the server '{server_arn}'.")
}
```

Test coverage: the 409 answers are covered by `tests/all/gateway_server_disassociation.rs` and `tests/all/gateway_server_association.rs`; `tests/all/refusals_name_the_condition.rs` and `tests/all/overridden_refusal_status_is_one_answer.rs` cover the 400 answers. No suite reconciles the two statements, which is why the broad one can stand.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/refusals_name_the_condition.rs:5-6` and read the rule: "a client refusal of this service answers HTTP 400 — whatever status the modelled error shape's `@httpError` declares".
2. Read the census at `:17-23`: seven conditions, none of them "a gateway already associated with another server" or "a gateway associated with no server".
3. Run `grep -n 'Conflict\|409\|ASSOCIATED' tests/all/refusals_name_the_condition.rs` — no match; and note the file's only refusal constructors (`:70-78`, `:80-88`) hard-code `status: 400`, so a 409 row cannot be written in it.
4. Read `src/ops/disassociate_gateway_from_server.rs:209-221`: the `NotAssociated` arm returns `ConflictException` through `.into()` (plain `Scaffolded::Modeled`), so `src/scaffolded.rs:311` serves the shape's own status.
5. Ask the model: `smithy_query(query="operation",operation="DisassociateGatewayFromServer")` -> `ConflictException` carries `httpError: 409`.
6. Confirm the 409 is intended, not drift: `src/state.rs:452-456` ("the requirement is the shape, its status and the `ErrorCode`") and `tests/all/gateway_server_disassociation.rs:223` (`(409, Some("ConflictException"), Some(GATEWAY_NOT_ASSOCIATED))`).
7. Compare with the narrower statement of the same rule at `tests/all/overridden_refusal_status_is_one_answer.rs:8-13` ("The two conditions this service states such a status for") — the two statements of one rule cannot both hold.
