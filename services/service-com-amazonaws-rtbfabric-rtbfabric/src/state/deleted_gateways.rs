// SPDX-License-Identifier: CC0-1.0

//! What the store holds about a gateway whose DELETION it has accepted.
//!
//! A gateway delete is the control-plane ACCEPT of an asynchronous teardown, not the
//! teardown itself: `DeleteRequesterGateway` and `DeleteResponderGateway` answer a
//! `status` of the gateway's own status enum, and the member that status enum carries
//! for a teardown in progress is [`GATEWAY_STATUS_PENDING_DELETION`], with
//! [`GATEWAY_STATUS_DELETED`](super::GATEWAY_STATUS_DELETED) the terminal one
//! (`smithy_query(query="shape", shape="RequesterGatewayStatus")`). So the delete
//! records the teardown here with the instant the clock makes it due, exactly as a
//! create records the gateway coming up, and the clock moves it to the terminal status
//! from there.
//!
//! The record also OUTLIVES the gateway it names, which is what lets a later call tell a
//! gateway this service knows was deleted from an id it never minted
//! ([`gateway_deleted_message`]): the first is answered with the gateway named and
//! stated deleted, the second with the service-wide wording
//! ([`RESOURCE_NOT_FOUND_MESSAGE`](super::RESOURCE_NOT_FOUND_MESSAGE)), since no path
//! may echo an id the caller invented back at them. It is held per KIND of gateway
//! ([`GatewayKind`]), because the two kinds are separate resources reached through
//! separate surfaces: a requester gateway's surface never minted the id a responder
//! gateway's delete released, so it answers for it exactly as for an id nothing minted.
//!
//! The gateway's own record and everything held BECAUSE of it are released by the delete
//! as before — nothing readable survives a delete — so what is retained here is one
//! fixed-size entry per deleted gateway, bounded by [`DELETIONS_RETAINED`].

use std::time::SystemTime;

/// `RequesterGatewayStatus`/`ResponderGatewayStatus` member: the teardown of the gateway
/// is accepted and under way, and the gateway is no longer usable.
pub const GATEWAY_STATUS_PENDING_DELETION: &str = "PENDING_DELETION";

/// How many accepted deletions the store remembers, oldest dropped first.
///
/// One entry per gateway that was deleted, so the bound is the gateway quota
/// ([`GATEWAY_QUOTA`](super::GATEWAY_QUOTA)) for each of the two kinds: a caller may
/// create and delete gateways without end, and this is what keeps the memory of them
/// finite. Each entry holds one id and two instants, so nothing a caller supplies grows
/// the bytes retained per entry.
pub const DELETIONS_RETAINED: usize = 2 * super::GATEWAY_QUOTA;

/// What a not-found refusal says when the gateway asked for is one this service knows
/// was deleted: fixed text naming the gateway, whose variable part is the id the request
/// addressed.
#[must_use]
pub fn gateway_deleted_message(gateway_id: &str) -> String {
    format!("Gateway with id: {gateway_id} is deleted")
}

/// Which of the two kinds of gateway a call, and a deletion record, is about.
///
/// The two are separate resources with separate stores and separate surfaces, so the
/// kind is part of what identifies a gateway this service once held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GatewayKind {
    /// The gateway a link is requested FROM: `/requester-gateway/{gatewayId}`.
    Requester,
    /// The gateway a link is requested OF: `/responder-gateway/{gatewayId}`.
    Responder,
}

/// The teardown of one gateway, as its delete accepted it.
#[derive(Debug, Clone)]
pub struct GatewayDeletion {
    /// The gateway the delete released, which the delete answers with.
    pub gateway_id: String,
    /// Which kind of gateway that was, so only that kind's surface answers for it.
    pub kind: GatewayKind,
    /// The status of that teardown: [`GATEWAY_STATUS_PENDING_DELETION`] until the clock
    /// makes the terminal status due.
    pub status: String,
    /// The instant the clock makes
    /// [`GATEWAY_STATUS_DELETED`](super::GATEWAY_STATUS_DELETED) due; `None` once the
    /// teardown has settled.
    pub settles_at: Option<SystemTime>,
    /// When the delete was accepted, which is the order deletions are forgotten in once
    /// [`DELETIONS_RETAINED`] of them are held.
    pub accepted_at: SystemTime,
}

impl GatewayDeletion {
    /// The teardown a delete accepted at `now` records: pending, with the move to the
    /// terminal status owed one provisioning span later — the same span a create's own
    /// pending status is owed over
    /// ([`PROVISIONING_DELAY`](super::PROVISIONING_DELAY)), so a caller acting straight
    /// after the delete still observes the transient status.
    pub fn accepted(kind: GatewayKind, gateway_id: &str, now: SystemTime) -> Self {
        Self {
            gateway_id: gateway_id.to_string(),
            kind,
            status: GATEWAY_STATUS_PENDING_DELETION.to_string(),
            settles_at: Some(now + super::PROVISIONING_DELAY),
            accepted_at: now,
        }
    }

    /// Materialise the transition the clock has already made due — the accepted teardown
    /// completing — exactly as a gateway's own
    /// [`settle`](super::RequesterGateway::settle) materialises its pending status.
    pub fn settle(&mut self, now: SystemTime) {
        if self.settles_at.is_some_and(|due| due <= now) {
            self.status = super::GATEWAY_STATUS_DELETED.to_string();
            self.settles_at = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::state::{GATEWAY_STATUS_DELETED, PROVISIONING_DELAY};

    /// RULE: an accepted teardown is recorded in the pending status and reaches the
    /// terminal one when the clock the delete started makes it due — never before.
    ///
    /// The rows span the instants a later call can read the record at: the instant of
    /// the delete itself, just before the transition comes due, exactly at it, and well
    /// past it.
    #[test]
    fn an_accepted_teardown_reaches_the_terminal_status_when_the_clock_makes_it_due() {
        let accepted_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let due = PROVISIONING_DELAY;
        // (case, when the record is read, the status it then carries)
        let rows: &[(&str, Duration, &str)] = &[
            ("at the delete itself", Duration::ZERO, GATEWAY_STATUS_PENDING_DELETION),
            (
                "just before the transition comes due",
                due - Duration::from_nanos(1),
                GATEWAY_STATUS_PENDING_DELETION,
            ),
            ("exactly as it comes due", due, GATEWAY_STATUS_DELETED),
            (
                "well past it",
                due + Duration::from_secs(3_600),
                GATEWAY_STATUS_DELETED,
            ),
        ];
        for (case, elapsed, want) in rows {
            let mut deletion = GatewayDeletion::accepted(
                GatewayKind::Requester,
                "rtb-gw-0000000000000001",
                accepted_at,
            );
            deletion.settle(accepted_at + *elapsed);
            assert_eq!(
                deletion.status, *want,
                "case {case:?}: expected {want:?}, got {:?}",
                deletion.status
            );
        }
    }

    /// RULE: the refusal for a gateway this service knows was deleted names that
    /// gateway, whichever id the request addressed.
    #[test]
    fn the_refusal_names_the_gateway_it_was_asked_for() {
        // The ids span the forms the modelled `^rtb-gw-[a-z0-9-]{1,25}$` admits: one of
        // the minted shape, the shortest, and one carrying every character class.
        for gateway_id in ["rtb-gw-0000000000000001", "rtb-gw-a", "rtb-gw-a9-z"] {
            let message = gateway_deleted_message(gateway_id);
            assert_eq!(
                message,
                format!("Gateway with id: {gateway_id} is deleted"),
                "case {gateway_id:?}: expected the gateway to be named, got {message:?}"
            );
        }
    }
}
