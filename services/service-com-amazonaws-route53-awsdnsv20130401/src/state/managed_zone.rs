// SPDX-License-Identifier: CC0-1.0

//! The zone another emulated service created and MANAGES, which every hosted-zone read
//! reports as `LinkedService`.
//!
//! `HostedZone$LinkedService` is "if the hosted zone was created by another service, the
//! service that created the hosted zone", and it names that service's own principal
//! (`ServicePrincipal`) and the resource the zone was created for (`Description`). A private
//! DNS namespace of Cloud Map is the standing case: the namespace IS a private hosted zone
//! Cloud Map created and manages for it, so every hosted-zone read of that zone reports
//! Cloud Map as its linked service and the namespace it belongs to.
//!
//! The managing service records that here, on the zone THIS service minted the id of, right
//! after its `CreateHostedZone` answered: the key is a Route 53 zone id, so nothing a caller
//! supplies decides which zone carries the marker and no request can claim one. Reached the
//! way every other fact one emulated service writes and another reads is reached — through
//! the one shared engine, with this service's own store as the single home of it — so the
//! zone and its linked service cannot disagree.
//!
//! Only this store's lock is taken, and only for the one write, so the calling service holds
//! no lock of its own while it runs.
//!
//! The marker is also what makes the zone's LIFECYCLE that other service's.
//! `DeleteHostedZone`'s own documentation states the rule — "If the hosted zone was created
//! by another service, such as Cloud Map, see Deleting Public Hosted Zones That Were Created
//! by Another Service in the Amazon Route 53 Developer Guide for information about how to
//! delete it. (The process is the same for public and private hosted zones that were created
//! by another service.)" — so a direct delete is refused naming that service and the resource
//! the zone belongs to ([`managed_elsewhere_refusal`]), and the managing service ENDS that
//! lifecycle by releasing the marker ([`release_zone_from_service`]) before it deletes the
//! zone through Route 53's own API.

use crate::state::StoredZone;

/// The name AWS states a managing service by in the refusal above, per service principal.
///
/// The principal is what the zone itself records (`LinkedService$ServicePrincipal`), and the
/// Amazon Route 53 Developer Guide's page for zones another service created is what maps it
/// to the service's own name: a zone whose `ServicePrincipal` is
/// `servicediscovery.amazonaws.com` was created by AWS Cloud Map, whose namespace the zone
/// belongs to. A principal with no row keeps the principal itself, which is the only name for
/// that service there is evidence for.
const MANAGING_SERVICE_NAMES: &[(&str, &str)] =
    &[("servicediscovery.amazonaws.com", "AWS Cloud Map")];

/// The name the refusal states `service_principal` by ([`MANAGING_SERVICE_NAMES`]).
fn managing_service_name(service_principal: &str) -> &str {
    MANAGING_SERVICE_NAMES
        .iter()
        .find(|(principal, _)| *principal == service_principal)
        .map_or(service_principal, |(_, name)| *name)
}

/// The sentence a request to manage `zone` DIRECTLY is refused with, when another service
/// created and manages it — naming the zone's own resource path and the resource of that
/// service the zone belongs to — and `None` for a zone whose lifecycle is its caller's.
///
/// `zone_id` is the zone's bare id, as this store keys it, so the resource the sentence names
/// is the one Route 53 holds rather than whichever spelling the request arrived in. A marker
/// naming no principal, or no resource, states nothing to point the caller at, so the request
/// is left to the operation's own rules.
#[must_use]
pub fn managed_elsewhere_refusal(zone_id: &str, zone: &StoredZone) -> Option<String> {
    let linked = zone.linked_service.as_ref()?;
    let principal = linked.service_principal.as_deref()?;
    let resource = linked.description.as_deref()?;
    Some(format!(
        "The resource hostedzone/{zone_id} can only be managed through {} ({resource})",
        managing_service_name(principal)
    ))
}

/// Release the management of the hosted zone `zone_id` that `service_principal` holds, so the
/// zone's lifecycle is no longer that service's and Route 53's own delete carries it out.
///
/// For the MANAGING service alone, as the last step of the resource the zone belongs to:
/// `false` when no zone is stored under that id or another service manages it, in which case
/// nothing is written — one service can never release another's zone.
pub fn release_zone_from_service<Eng: Send + Sync + 'static>(
    engine: &Eng,
    zone_id: &str,
    service_principal: &str,
) -> bool {
    let Some(state) = crate::state::service_state(engine) else {
        return false;
    };
    let mut store = state.lock();
    let Some(zone) = store.zones.get_mut(crate::state::normalize_zone_id(zone_id)) else {
        return false;
    };
    let managed_by_caller = zone
        .linked_service
        .as_ref()
        .and_then(|linked| linked.service_principal.as_deref())
        .is_some_and(|principal| principal == service_principal);
    if managed_by_caller {
        zone.linked_service = None;
    }
    managed_by_caller
}

/// Record that `service_principal` created and manages the hosted zone `zone_id` for the
/// resource `description` names (its ARN).
///
/// `false` when no zone is stored under that id — the zone was deleted meanwhile, or this
/// engine carries no Route 53 store at all — in which case nothing is written and nothing is
/// reported: a linked service is a fact of a zone, and a zone that is not there has none.
pub fn link_zone_to_service<Eng: Send + Sync + 'static>(
    engine: &Eng,
    zone_id: &str,
    service_principal: &str,
    description: &str,
) -> bool {
    let Some(state) = crate::state::service_state(engine) else {
        return false;
    };
    let mut store = state.lock();
    let Some(zone) = store.zones.get_mut(crate::state::normalize_zone_id(zone_id)) else {
        return false;
    };
    zone.linked_service = Some(crate::ops::types::LinkedService {
        service_principal: Some(service_principal.to_string()),
        // `LinkedService$Description`, "if the health check or hosted zone was created by
        // another service, an optional description that can be provided by the other
        // service": the resource the zone was created for.
        description: Some(description.to_string()),
    });
    true
}
