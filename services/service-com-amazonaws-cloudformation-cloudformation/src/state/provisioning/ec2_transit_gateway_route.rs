// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 transit gateway STATIC ROUTE a stack declares — the entry that sends one
//! destination prefix of one transit gateway route table to an attachment, or drops what
//! matches it — created in Amazon EC2 itself.
//!
//! ## The rule this module carries
//!
//! A declared resource of a type whose owning service this emulator serves is CREATED in that
//! service, so what the stack declares really holds there: the same rule
//! [`super::ec2_transit_gateway`] records for the gateway, its route tables and its
//! attachments, [`super::ec2_transit_gateway_routing`] for the two bindings a table carries,
//! and [`super::ec2_vpc_network`], [`super::ec2_ipam`] and [`super::ec2_network_plumbing`] for
//! the rest of the VPC estate. A route the stack only RECORDED would leave the table it names
//! holding nothing: `SearchTransitGatewayRoutes` on the table a template wired a destination
//! into would report an empty route set, nothing would forward across the gateway, and a
//! client that deployed the standard hub-and-spoke template would find the hub's routing
//! unbuilt even though every resource of the stack reported itself created.
//!
//! This type lives in its own module beside the rest of that family for the reason those
//! modules record: the file that drives the algorithm is far past the length a change to this
//! repository may touch, so a type added now brings its own module. The seam that reaches it
//! is [`super::Owner`].
//!
//! ## What the type's properties are, and what identifies one
//!
//! `AWS::EC2::TransitGatewayRoute` publishes exactly the four members
//! `CreateTransitGatewayRoute` takes beside its `DryRun`
//! (`smithy_query(query="operation",operation="CreateTransitGatewayRoute")`): the route table
//! the route is created in, the destination it matches, the attachment it forwards to, and
//! whether it drops that traffic instead ([`ROUTE_PROPERTIES`]). Each travels under its own
//! name, the blackhole switch as the boolean that call's member is. The route is taken away by
//! `DeleteTransitGatewayRoute`, which takes the table and the destination and nothing else.
//!
//! Amazon EC2 mints no identifier for a route: every call of that service on one — the create,
//! the delete, the replacement — names the TABLE and the DESTINATION together, and the report
//! of one (`TransitGatewayRoute`) carries no id of its own either. So what identifies a route
//! is that pair — the type's primary identifier is the COMPOSITE of those two properties
//! ([`ROUTE_IDENTITY`], registered with
//! [`crate::state::template::composite_identity_properties`]) — and the resource's physical id
//! is that pair, which is what the delete below addresses the route by ([`routed_pair`]). The
//! `AWS::EC2::Route` of a VPC route table is identified the same way and for the same reason
//! ([`crate::state::template::ec2_route_identity`]).
//!
//! ## Why nothing is waited out
//!
//! `CreateTransitGatewayRoute` answers the route in a TERMINAL member of its state catalog —
//! `active` for one that forwards and `blackhole` for one that drops
//! (`smithy_query(query="shape",shape="TransitGatewayRouteState")` → `pending`, `active`,
//! `blackhole`, `deleting`, `deleted`) — so a created route is already carrying traffic and
//! there is nothing for the stack to hold its creation open for; and the delete takes the
//! route out of its table as it answers, so there is nothing to hold its removal open for
//! either.

use std::collections::BTreeMap;

use serde_json::Value;

use super::ec2_vpc_network::{
    refuse_unmapped_properties, required, scalar, EC2_API_VERSION, EC2_SIGNING_NAME,
    NOT_FOUND_SUFFIX,
};
use super::{call_query, Created, Refusal};
use crate::state::provisioner::ec2_in_place::{
    applied_in_place, changed_properties, every_change_applied, UNAPPLIED,
};
use crate::state::StoredResource;

/// The resource type this module provisions.
pub(in crate::state) const EC2_TRANSIT_GATEWAY_ROUTE: &str = "AWS::EC2::TransitGatewayRoute";

/// The two parts of the type's COMPOSITE primary identifier, in the order both the calls that
/// make and unmake a route and that type's own reference name them: the route table first, the
/// destination it matches second.
///
/// Registered with [`crate::state::template::composite_identity_properties`], so a declared
/// route's physical id — and what its `Ref` returns — is that pair joined, and the record the
/// stack's own teardown acts on carries exactly the route to take out.
pub(in crate::state) const ROUTE_IDENTITY: &[&str] =
    &["TransitGatewayRouteTableId", "DestinationCidrBlock"];

/// Every property the type publishes: the pair that identifies the route, the attachment it
/// forwards to and the switch that makes it drop the traffic instead.
///
/// A declared property this module does not apply is REFUSED
/// ([`refuse_unmapped_properties`]), so a route is never reported created with less than its
/// declaration asked for.
pub(in crate::state) const ROUTE_PROPERTIES: &[&str] = &[
    "Blackhole",
    "DestinationCidrBlock",
    "TransitGatewayAttachmentId",
    "TransitGatewayRouteTableId",
];

/// Create the static route an `AWS::EC2::TransitGatewayRoute` declares, in Amazon EC2 itself —
/// so a client that deployed the stack and then calls `ec2 search-transit-gateway-routes` on
/// the table the template named reads the destination back out of it.
///
/// `Err` is EC2's own refusal of the create — a route table or an attachment it does not hold,
/// a destination that table already routes, a request that asks for both an attachment and a
/// blackhole — which is what the resource fails with. The route is never passed off as created
/// on a call that did not answer 2xx.
///
/// The resource keeps the physical id its type's composite identifier gives it: a route is
/// addressed by the table and the destination rather than by an id of its own, and that pair IS
/// that id.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, ROUTE_PROPERTIES)?;
    let mut parameters = vec![
        (
            "TransitGatewayRouteTableId".to_string(),
            required(resource, "TransitGatewayRouteTableId")?,
        ),
        (
            "DestinationCidrBlock".to_string(),
            required(resource, "DestinationCidrBlock")?,
        ),
    ];
    // The two optional members, each sent only where the declaration states it: a route that
    // names no attachment and no blackhole is one that service refuses, and the refusal it
    // words for it is what the resource fails with.
    for property in ["TransitGatewayAttachmentId", "Blackhole"] {
        if let Some(value) = scalar(resource, property) {
            parameters.push((property.to_string(), value));
        }
    }
    call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        "CreateTransitGatewayRoute",
        &parameters,
    )
    .await?;
    Ok(Created::attributes(BTreeMap::new()))
}

/// Apply a CHANGED declaration to the route the stack created.
///
/// No property of the type can be applied to a route that exists: the table and the destination
/// are the route it IS, and the target it forwards to is fixed by the create — so every one of
/// them is a create-only property of the type
/// ([`crate::state::template::replacement_properties`]) and a changed declaration asks for a
/// DIFFERENT route, which the deployment makes by replacing the resource. So no change is
/// applied here, and one that reaches this is reported as not applied (`Ok(None)`), which
/// [`super::reconcile`] turns into the resource's failure rather than a success that dropped
/// the caller's change.
pub(super) fn update(
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let changed = changed_properties(&resource.properties, declared);
    if !every_change_applied(&changed, &[]) {
        return Ok(UNAPPLIED);
    }
    Ok(applied_in_place())
}

/// Take the route a stack created out of its table, addressed by the pair that names it — which
/// is this resource's physical id, and what `Ref` returns for the type.
///
/// A pair that service no longer holds a route for is already in the state the delete asks for,
/// judged on the CODE the delete answers and never on a message: a route table it no longer
/// holds and a destination it holds no route for both answer a code ending in
/// [`NOT_FOUND_SUFFIX`] (`InvalidTransitGatewayRouteTableId.NotFound`,
/// `InvalidRoute.NotFound`).
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let Some((route_table_id, destination)) = routed_pair(&resource.physical_resource_id) else {
        // The resource never named a route at all, so there is nothing to take out: a
        // declaration short of either half is refused by the create ([`create`] requires both),
        // which is what such a record is left by.
        return Ok(());
    };
    match call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        "DeleteTransitGatewayRoute",
        &[
            (
                "TransitGatewayRouteTableId".to_string(),
                route_table_id.to_string(),
            ),
            ("DestinationCidrBlock".to_string(), destination.to_string()),
        ],
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code.ends_with(NOT_FOUND_SUFFIX) => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The pair a route's physical id is: the route table it is in and the destination it matches.
///
/// The id is read apart by the ONE reader of such an identity
/// ([`crate::state::template::composite_identity_pair_parts`], the counterpart of the join the
/// identity rules make one with), so the readings of that separator cannot diverge; a half that
/// is EMPTY names no route either, which is what the check beside it tells apart. `None`
/// therefore for an id that is not such a pair — the generated name a declaration short of
/// either half keeps, which no call of this module can be made with.
fn routed_pair(physical_resource_id: &str) -> Option<(&str, &str)> {
    let (route_table_id, destination) =
        crate::state::template::composite_identity_pair_parts(physical_resource_id)?;
    (!route_table_id.is_empty() && !destination.is_empty()).then_some((route_table_id, destination))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a route is addressed by the pair its composite identity joins, so the id the
    /// identity rules give it reads back as exactly that pair — and an id that is no pair names
    /// no route, whichever way it falls short.
    #[test]
    fn a_route_is_addressed_by_the_pair_its_identity_joins() {
        let rows: &[(&str, Option<(&str, &str)>)] = &[
            (
                "tgw-rtb-0a1b2c3d4e5f60718|10.1.0.0/16",
                Some(("tgw-rtb-0a1b2c3d4e5f60718", "10.1.0.0/16")),
            ),
            // The default route, and an IPv6 destination, are pairs the same way.
            (
                "tgw-rtb-0a1b2c3d4e5f60718|0.0.0.0/0",
                Some(("tgw-rtb-0a1b2c3d4e5f60718", "0.0.0.0/0")),
            ),
            (
                "tgw-rtb-0a1b2c3d4e5f60718|2001:db8::/64",
                Some(("tgw-rtb-0a1b2c3d4e5f60718", "2001:db8::/64")),
            ),
            // The generated name a declaration short of a half keeps, a pair missing either
            // side, an id carrying more than the two parts the identity joins, and the empty id.
            ("routing-stack-Route-ABCDEFGH", None),
            ("tgw-rtb-0a1b2c3d4e5f60718", None),
            ("|10.1.0.0/16", None),
            ("tgw-rtb-0a1b2c3d4e5f60718|", None),
            ("tgw-rtb-0a1b2c3d4e5f60718|10.1.0.0/16|10.2.0.0/16", None),
            ("", None),
        ];
        for (identity, expected) in rows {
            let read = routed_pair(identity);
            assert_eq!(
                read, *expected,
                "case {identity:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// Every part of the identity is a property the type publishes, so the id the identity
    /// rules build and the create this module makes read the same declaration.
    #[test]
    fn every_identity_part_is_a_published_property() {
        for part in ROUTE_IDENTITY {
            assert!(
                ROUTE_PROPERTIES.contains(part),
                "case {part:?}: expected the identity part to be a published property, got \
                 {ROUTE_PROPERTIES:?}"
            );
        }
    }
}
