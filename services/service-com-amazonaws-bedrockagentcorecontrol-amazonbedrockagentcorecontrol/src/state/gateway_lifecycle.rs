// SPDX-License-Identifier: CC0-1.0

//! The precondition a change of a GATEWAY's own CONFIGURATION puts on the status
//! that gateway reports: which `GatewayStatus` values a gateway has SETTLED in,
//! and the refusal a change that arrives while a transition is still owed answers.
//!
//! One concern, kept beside the gateway record it reads rather than in any one
//! `ops/` file, so no two operations that change a gateway's configuration can put
//! different preconditions on the same status.
//!
//! The DELETION of the gateway is not one of those calls: it is the terminal
//! transition of the lifecycle, so it supersedes a transition still owed rather
//! than waiting for it and is served from every status
//! ([`crate::ops::delete_gateway`]).
//!
//! Re-exported from [`crate::state`], so a handler names `crate::state::…` for
//! these exactly as it does for the record they are about.

use std::time::SystemTime;

use crate::ops::types::ValidationException;

use super::{gateway_status_conflict, GatewayRecord, STATUS_FAILED, STATUS_READY};

/// `GatewayStatus` for a gateway an attempted update left unusable: the status
/// such a gateway settles in. The enum's full value list is
/// [`crate::ops::types::GATEWAY_STATUS_VALUES`].
///
/// A gateway reporting it is at REST — nothing further is owed to it — which is
/// why it belongs beside [`STATUS_READY`] in [`is_settled_gateway_status`] and not
/// beside `UPDATING`.
pub const STATUS_UPDATE_UNSUCCESSFUL: &str = "UPDATE_UNSUCCESSFUL";

/// Whether a gateway reporting `status` has SETTLED: the clock owes it no
/// transition out of that status, so the gateway is in a state that can take a
/// change to its own configuration.
///
/// `GatewayStatus` is `CREATING | UPDATING | UPDATE_UNSUCCESSFUL | DELETING |
/// READY | FAILED` ([`crate::ops::types::GATEWAY_STATUS_VALUES`], from
/// `smithy_query shape=GatewayStatus`). Three of those six are where a gateway
/// comes to REST: `READY` for one that provisioned, and `FAILED` and
/// [`STATUS_UPDATE_UNSUCCESSFUL`] for one that did not — a gateway in either of
/// those is going nowhere on its own, so a change asked of it is answered rather
/// than deferred. The other three are transitions in flight: `CREATING` and `UPDATING`
/// are owed a settled status, and `DELETING` is owed the record's removal.
pub fn is_settled_gateway_status(status: &str) -> bool {
    status == STATUS_READY || status == STATUS_FAILED || status == STATUS_UPDATE_UNSUCCESSFUL
}

/// The modelled refusal a change of `gateway`'s own CONFIGURATION owes at `now`,
/// or `None` when the gateway is in a status that serves it.
///
/// A gateway takes a configuration change only from a status it has settled in
/// ([`is_settled_gateway_status`]): while the clock still owes it a transition —
/// into a settled status after a create or an update, or into nothing at all once
/// its deletion is accepted — the change is refused with the status the caller has
/// to wait out, in the one sentence this service refuses a gateway write on status
/// in ([`gateway_status_conflict`]), and nothing is written.
///
/// Only a change of the CONFIGURATION waits this way, because the configuration
/// has to be applied to a gateway that is not mid-transition. The gateway's own
/// deletion asks for no later status of it at all, so it is served from every
/// status the gateway reports.
pub fn refusal_for_gateway_change(
    operation: &str,
    gateway: &GatewayRecord,
    now: SystemTime,
) -> Option<ValidationException> {
    let status = gateway.status_at(now);
    (!is_settled_gateway_status(status)).then(|| gateway_status_conflict(operation, status))
}

