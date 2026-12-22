// SPDX-License-Identifier: CC0-1.0

//! The precondition an operation on a GATEWAY ITSELF puts on the status that
//! gateway reports: which `GatewayStatus` values a gateway has SETTLED in, and
//! the refusal a call that arrives while a transition is still owed answers.
//!
//! One concern, kept beside the gateway record it reads rather than in any one
//! `ops/` file, so no two operations on a gateway can put different
//! preconditions on the same status.
//!
//! Both operations that act on the gateway as a whole share it: a change of the
//! gateway's own CONFIGURATION ([`crate::ops::update_gateway`]) and the
//! gateway's DELETION ([`crate::ops::delete_gateway`]). A gateway that has not
//! come to rest is still being provisioned or changed, and the service refuses
//! to act on it until it has — the caller waits the transition out and retries.
//!
//! Re-exported from [`crate::state`], so a handler names `crate::state::…` for
//! these exactly as it does for the record they are about.

use std::time::SystemTime;

use crate::ops::types::ValidationException;

use super::{gateway_status_conflict, GatewayRecord, AUTHORIZER_TYPE_NONE, STATUS_CREATING, STATUS_FAILED, STATUS_READY};

/// `GatewayStatus` for a gateway an attempted update left unusable: the status
/// such a gateway settles in. The enum's full value list is
/// [`crate::ops::types::GATEWAY_STATUS_VALUES`].
///
/// A gateway reporting it is at REST — nothing further is owed to it — which is
/// why it belongs beside [`STATUS_READY`] in [`is_settled_gateway_status`] and not
/// beside `UPDATING`.
pub const STATUS_UPDATE_UNSUCCESSFUL: &str = "UPDATE_UNSUCCESSFUL";

/// Whether a gateway reporting `status` has SETTLED: the clock owes it no
/// transition out of that status, so the gateway is in a state that can take an
/// operation on itself.
///
/// `GatewayStatus` is `CREATING | UPDATING | UPDATE_UNSUCCESSFUL | DELETING |
/// READY | FAILED` ([`crate::ops::types::GATEWAY_STATUS_VALUES`], from
/// `smithy_query shape=GatewayStatus`). Three of those six are where a gateway
/// comes to REST: `READY` for one that provisioned, and `FAILED` and
/// [`STATUS_UPDATE_UNSUCCESSFUL`] for one that did not — a gateway in either of
/// those is going nowhere on its own, so a call asked of it is answered rather
/// than deferred. The other three are transitions in flight: `CREATING` and `UPDATING`
/// are owed a settled status, and `DELETING` is owed the record's removal.
pub fn is_settled_gateway_status(status: &str) -> bool {
    status == STATUS_READY || status == STATUS_FAILED || status == STATUS_UPDATE_UNSUCCESSFUL
}

/// The status a gateway reports from the call that CREATES it and the instant the clock
/// owes its transition at: the transient status, the settled status and the due instant
/// its record is written with.
///
/// A create owes a `CREATING` dwell only while there is something to PUT IN PLACE for the
/// gateway. What a gateway's create puts in place for it is its AUTHORIZER — the inbound
/// caller's token or credentials have to be validated against something before the gateway
/// serves a request — so a gateway created with `NONE`, "No authorization"
/// (`smithy_query(query="doc",shape="CreateGatewayRequest",member="authorizerType")`), has
/// nothing to wait for and is READY from the call that creates it, while every other
/// authorizer type is `CREATING` until the span the family settles on
/// ([`super::GATEWAY_SETTLE_DELAY`]) passes.
///
/// Stated here, beside the status gate the gateway's own operations read
/// ([`refusal_for_gateway_write`]), because the two are one rule: what a gateway with no
/// authorizer never reports is exactly what a call on it is never refused for.
pub fn created_gateway_lifecycle(
    authorizer_type: &str,
    now: SystemTime,
) -> (String, String, SystemTime) {
    if authorizer_type == AUTHORIZER_TYPE_NONE {
        return (
            STATUS_READY.to_string(),
            STATUS_READY.to_string(),
            now,
        );
    }
    (
        STATUS_CREATING.to_string(),
        STATUS_READY.to_string(),
        now + super::GATEWAY_SETTLE_DELAY,
    )
}

/// The modelled refusal an operation on `gateway` ITSELF — a change of its
/// configuration, or its deletion — owes at `now`, or `None` when the gateway is
/// in a status that serves it.
///
/// A gateway takes an operation on itself only from a status it has settled in
/// ([`is_settled_gateway_status`]): while the clock still owes it a transition —
/// into a settled status after a create or an update — the call is refused with
/// the status the caller has to wait out, in the one sentence this service
/// refuses a gateway write on status in ([`gateway_status_conflict`]), and
/// nothing is written. The caller retries once the gateway has come to rest.
///
/// The one call this does NOT refuse is the repeat of a DELETION already
/// accepted: `DeleteGateway` is `@idempotent`, so a repeat reports the same
/// gateway rather than being refused for the `DELETING` its own first call left
/// behind — which is why that handler answers an accepted deletion before it
/// consults this precondition.
pub fn refusal_for_gateway_write(
    operation: &str,
    gateway: &GatewayRecord,
    now: SystemTime,
) -> Option<ValidationException> {
    let status = gateway.status_at(now);
    (!is_settled_gateway_status(status)).then(|| gateway_status_conflict(operation, status))
}
