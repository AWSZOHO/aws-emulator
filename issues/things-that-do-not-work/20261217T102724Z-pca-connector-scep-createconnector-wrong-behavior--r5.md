Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 7425ff8204b29104ac7673b29b77b6268177398b

# A private CA in a non-ACTIVE status is refused synchronously, so the modelled PRIVATECA_INVALID_STATE connector status reason is unreachable

_Filed: 2026-12-17T10:27:24Z_
_Operation: CreateConnector | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7425ff8204b29104ac7673b29b77b6268177398b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateConnector` resolves `CertificateAuthorityArn` against Amazon Web Services Private CA and, when that service reports the CA in a status other than `ACTIVE`, refuses the call outright with a 400 `ValidationException` and persists nothing.

This crate's own state module declares the opposite outcome for exactly that condition: `REASON_PRIVATECA_INVALID_STATE` is documented as the `ConnectorStatusReason` "of a connector whose private CA exists but was in a status it could not be used from" — i.e. a connector that WAS created and then settled into `FAILED` carrying that reason. Because the handler refuses before any record is admitted, no connector of this emulator can ever carry it: the constant is dead in production code, used only by an in-crate unit-test helper.

The inconsistency is inside one handler. The same `creation_failure` computation in `create_connector.rs` produces the FOUR sibling `ConnectorStatusReason` constants declared immediately around the dead one — `PRIVATECA_RESOURCE_NOT_FOUND`, `PRIVATECA_ACCESS_DENIED`, `VPC_ENDPOINT_RESOURCE_NOT_FOUND`, `VPC_ENDPOINT_DNS_ENTRIES_NOT_FOUND` — all of which are reported ON the connector as an asynchronous creation failure, in line with the `StatusReason` member's own doc. Only the fifth, the one about the CA's status, is turned into a synchronous refusal, so one family of reasons is split across two answer shapes (a 202 + `FAILED` record, and a 400 with no record) for the same class of cause.

Effect on a caller: creating a connector against a private CA that is, say, still coming into service gets a 400 and no resource, instead of a 202 plus a connector whose `Status`/`StatusReason` report the failure — the exact pair of members the model provides for reporting it.

## Evidence

MODEL — `ConnectorStatusReason` (smithy_query query=shape shape=ConnectorStatusReason) declares the value:
`"values": ["INTERNAL_FAILURE", "PRIVATECA_ACCESS_DENIED", "PRIVATECA_INVALID_STATE", "PRIVATECA_RESOURCE_NOT_FOUND", "VPC_ENDPOINT_RESOURCE_NOT_FOUND", "VPC_ENDPOINT_DNS_ENTRIES_NOT_FOUND"]`
and `Connector$StatusReason`'s doc is `"<p>Information about why connector creation failed, if status is <code>FAILED</code>.</p>"`.

CRATE SIDE 1 — the declaration, services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:191-193:
```
/// `ConnectorStatusReason` of a connector whose private CA exists but was in a status it
/// could not be used from (smithy_query: shape ConnectorStatusReason).
pub const REASON_PRIVATECA_INVALID_STATE: &str = "PRIVATECA_INVALID_STATE";
```

CRATE SIDE 2 — the code that makes it unreachable, services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/create_connector.rs:273-277:
```
            if private_ca.is_not_active() {
                return Err(certificate_authority_not_active(
                    &input.certificate_authority_arn,
                ));
            }
```
and its builder at create_connector.rs:543-552, which states the choice explicitly: `/// A precondition of the call, not an outcome of provisioning: nothing is created` ... `CreateConnectorErrorModeled::ValidationException(ValidationException { message: crate::state::resources_not_active_message(...) ... })`.

CRATE SIDE 3 — the sibling reasons that ARE produced on the record, create_connector.rs:298-319:
```
        let creation_failure = match (private_ca_failure, input.vpc_endpoint_id.as_deref()) {
            (Some(reason), _) => Some(reason),
            (None, vpc_endpoint_id) => {
                if crate::service::provisioning_authorization::issuance_is_unauthorized(...)
                {
                    Some(crate::state::REASON_PRIVATECA_ACCESS_DENIED)
                } else {
                    match vpc_endpoint_id {
                        None => None,
                        Some(vpc_endpoint_id) => {
                            crate::service::vpc_endpoint::resolve(ctx, &region, vpc_endpoint_id)
                                .await
                                .failure_reason()
```
landing on the record at create_connector.rs:484-491 as `PendingOutcome::Status { status: STATUS_FAILED, reason: creation_failure.map(str::to_string) }`. `vpc_endpoint.rs:49-57` supplies the two `VPC_ENDPOINT_*` reasons and `state.rs:1000-1014` (`private_ca_failure_reason`) supplies `PRIVATECA_RESOURCE_NOT_FOUND` / `PRIVATECA_ACCESS_DENIED`.

DEAD-CONSTANT PROOF — grep for `REASON_PRIVATECA_INVALID_STATE|PRIVATECA_INVALID_STATE` across the crate returns only: the declaration (src/state.rs:193), the generated enum-value list (src/ops/types/shared_types.rs:91), a doc comment in tests/all/connector_projection_agreement.rs:67, and ONE use — inside the `mod tests` helper at src/service/scep/enrolment.rs:512-513:
```
            status_reason: (status == state::STATUS_FAILED)
                .then(|| state::REASON_PRIVATECA_INVALID_STATE.to_string()),
```
No production path assigns it.

TEST COVERAGE — tests/all/connector_ca_active_precondition.rs pins the current synchronous 400; tests/all/connector_private_ca_reachability.rs and tests/all/connector_vpc_endpoint.rs pin the asynchronous `FAILED` + reason path for the four sibling reasons. tests/all/connector_projection_agreement.rs:69 exercises `StatusReason` only with `PRIVATECA_RESOURCE_NOT_FOUND`.

## Steps to Reproduce

1. Create a private CA in the acm-pca emulator and leave it in a status other than ACTIVE (e.g. PENDING_CERTIFICATE) in the same partition, Region and account as the connector being created.
2. Call CreateConnector with that `CertificateAuthorityArn`.
3. Observe HTTP 400 `ValidationException` (`Validation error detected: Resource(s) are not active: <ca arn>.`) and that no connector record exists — ListConnectors returns nothing new.
4. Expected per the crate's own declaration at src/state.rs:191-193 and the `StatusReason` member's doc: HTTP 202 with a `ConnectorArn`, and a later GetConnector reporting `Status=FAILED` with `StatusReason=PRIVATECA_INVALID_STATE`.
5. Grep the crate for `PRIVATECA_INVALID_STATE`: the only assignment is in the unit-test helper src/service/scep/enrolment.rs:513, confirming no production path can produce the value.
