// SPDX-License-Identifier: CC0-1.0

//! The Site-to-Site VPN CONNECTION a stack declares, created in Amazon EC2 itself.
//!
//! ## The rule this module carries
//!
//! A declared resource of a type whose owning service this emulator serves is CREATED in that
//! service, so the physical id the stack publishes for it — the value a `Ref`, an `Fn::GetAtt`
//! and an `Outputs` entry resolve to — is the identifier that service minted, and the resource
//! is readable through that service's own API. The same rule [`super::ec2_vpc_network`],
//! [`super::ec2_network_plumbing`] (which owns the CUSTOMER GATEWAY this connection terminates
//! at) and [`super::ec2_transit_gateway`] record for the rest of the VPC estate. A connection
//! the stack only RECORDED would publish the `<stack name>-<logical id>-<unique id>` name
//! CloudFormation generates for a resource whose identity IS a name, which is no VPN connection
//! id any EC2 operation accepts: `DescribeVpnConnections` reports nothing for it, a tag-filtered
//! read of that service answers an empty set, and `CreateVpnConnectionRoute`,
//! `ModifyVpnConnection` and `DeleteVpnConnection` have nothing to act on.
//!
//! This type lives in its own module beside the sibling EC2 arms for the reason those modules
//! record: the file that drives the algorithm is far past the length a change to this repository
//! may touch, so a type added now brings its own module. The seam that reaches it is
//! [`super::Owner`].
//!
//! ## What the type's properties are
//!
//! `AWS::EC2::VPNConnection`'s are `CreateVpnConnection`'s own `CustomerGatewayId`, `Type` and
//! whichever of `VpnGatewayId` / `TransitGatewayId` the Amazon side is
//! (`smithy_query(query="operation",operation="CreateVpnConnection")`), beside the members of
//! that call's `Options` structure
//! (`smithy_query(query="shape",shape="VpnConnectionOptionsSpecification")`) — the acceleration
//! switch, the static-routes switch, the four local/remote network CIDRs, the outside address
//! type and its transport attachment, and the inside IP version — each travelling under the
//! structure's own name as `ec2Query` spells a structure (`Options.StaticRoutesOnly`). The
//! type's `VpnTunnelOptionsSpecifications` are that structure's `TunnelOptions` list, which the
//! protocol flattens under the member's own name numbered from one
//! (`Options.TunnelOptions.1.PreSharedKey`), and the two members a declaration states for one
//! tunnel are the two that list's entries publish ([`TUNNEL_MEMBERS`]).
//!
//! "Ref returns the VPN connection ID" — the `vpn-…` id EC2 mints — which is also the type's one
//! published attribute ([`VPN_CONNECTION_ID_ATTRIBUTE`]). A new connection comes up in the
//! non-terminal state `CreateVpnConnection` answers it in, so the stack holds its creation open
//! until `DescribeVpnConnections` reports it `available` ([`readiness`]) and holds its deletion
//! open until that service reports it gone ([`removal`]).
//!
//! The create carries only members of the call it is made with: a declared property this module
//! does not apply is REFUSED ([`refuse_unmapped_properties`]), so a resource is never reported
//! created with less than its declaration asked for. The ec2Query declaration readers and the
//! one call that tags a resource that exists are [`super::ec2_vpc_network`]'s, shared rather
//! than copied.

use std::collections::BTreeMap;

use serde_json::Value;

use super::ec2_ipam::{declared_member, result_set, structures};
use super::ec2_vpc_network::{
    refuse_unmapped_properties, reported, required, scalar, set_entry, tag_resource,
    EC2_API_VERSION, EC2_SIGNING_NAME, NOT_FOUND_SUFFIX,
};
use super::{call_query, Created, Readiness, Refusal, Removal};
use crate::state::provisioner::{
    ec2_in_place::{applied_in_place, changed_properties, every_change_applied, UNAPPLIED},
    tags_of,
};
use crate::state::StoredResource;

/// The resource type this module provisions.
pub(in crate::state) const EC2_VPN_CONNECTION: &str = "AWS::EC2::VPNConnection";

/// The one `Fn::GetAtt` attribute the type publishes, from its own "Return values" section:
/// the identifier Amazon EC2 assigned, which is what `Ref` returns too. Named here, beside the
/// arm that reads the value off the create's answer, so the return-value catalogue
/// ([`crate::state::template`]) and this module cannot name the attribute differently.
pub(in crate::state) const VPN_CONNECTION_ID_ATTRIBUTE: &str = "VpnConnectionId";

/// The `VpnState` members this module reads a created connection's progress by
/// (`smithy_query(query="shape",shape="VpnState")` → `pending`, `available`, `deleting`,
/// `deleted`): the state a usable connection is in, the state a new one is still coming out of,
/// and the terminal state a deletion has finished in.
const STATE_AVAILABLE: &str = "available";
const STATE_PENDING: &str = "pending";
const STATE_DELETED: &str = "deleted";

/// Every property `AWS::EC2::VPNConnection` publishes, from AWS's CloudFormation resource
/// reference for the type read against `CreateVpnConnection`'s member list.
const VPN_CONNECTION_PROPERTIES: &[&str] = &[
    "CustomerGatewayId",
    "EnableAcceleration",
    "LocalIpv4NetworkCidr",
    "LocalIpv6NetworkCidr",
    "OutsideIpAddressType",
    "RemoteIpv4NetworkCidr",
    "RemoteIpv6NetworkCidr",
    "StaticRoutesOnly",
    "Tags",
    "TransitGatewayId",
    "TransportTransitGatewayAttachmentId",
    "TunnelInsideIpVersion",
    "Type",
    "VpnGatewayId",
    "VpnTunnelOptionsSpecifications",
];

/// The properties that are that call's OWN top-level members under the same name: the two
/// endpoints of the connection beside the connection type. `CustomerGatewayId` and `Type` are
/// required by both sides, so they are sent through [`required`] instead.
const CONNECTION_SCALAR_MEMBERS: &[&str] = &["TransitGatewayId", "VpnGatewayId"];

/// The properties that are SCALAR members of that call's `Options` structure under the same
/// name, each travelling beneath the structure's own name as `ec2Query` spells a structure
/// (`Options.EnableAcceleration`).
const OPTION_MEMBERS: &[&str] = &[
    "EnableAcceleration",
    "LocalIpv4NetworkCidr",
    "LocalIpv6NetworkCidr",
    "OutsideIpAddressType",
    "RemoteIpv4NetworkCidr",
    "RemoteIpv6NetworkCidr",
    "StaticRoutesOnly",
    "TransportTransitGatewayAttachmentId",
    "TunnelInsideIpVersion",
];

/// The one property that is a LIST of structures inside that structure
/// (`VpnConnectionOptionsSpecification$TunnelOptions`), which the protocol flattens under the
/// member's own name numbered from one.
const TUNNEL_OPTIONS_PROPERTY: &str = "VpnTunnelOptionsSpecifications";
const TUNNEL_OPTIONS_MEMBER: &str = "TunnelOptions";

/// The members one entry of that list publishes, which are the two a declaration states for a
/// tunnel: "the pre-shared key (PSK) to establish initial authentication" and "the range of
/// inside IPv4 addresses for the tunnel"
/// (`smithy_query(query="shape",shape="VpnTunnelOptionsSpecification")`).
const TUNNEL_MEMBERS: &[&str] = &["PreSharedKey", "TunnelInsideCidr"];

/// The structure `CreateVpnConnection` answers the connection in, and the members this module
/// reads out of its answers, each spelled as that member's own `xmlName`.
const VPN_CONNECTION_ELEMENT: &str = "vpnConnection";
const VPN_CONNECTION_ID_MEMBER: &str = "vpnConnectionId";
const VPN_CONNECTION_SET: &str = "vpnConnectionSet";
const STATE_MEMBER: &str = "state";

/// The code Amazon EC2 refuses a VPN connection id it holds no connection for with on the READ
/// that reports one, which does not carry [`NOT_FOUND_SUFFIX`]
/// (`DescribeVpnConnections`): a describe given an id the account holds nothing for is a
/// refusal, which for this module is a connection that service does not hold.
const INVALID_VPN_CONNECTION_ID: &str = "InvalidVpnConnectionId";

/// Create the VPN connection an `AWS::EC2::VPNConnection` declares, in Amazon EC2 itself — so a
/// client that deployed the stack and then calls `ec2 describe-vpn-connections`, with the id the
/// stack published or with a filter over the tags it propagated, reads the connection back.
///
/// `Err` is EC2's own refusal of the create — a customer gateway it does not hold, a connection
/// type outside the one it offers, a request naming both Amazon-side gateways or neither — which
/// is what the resource fails with. The resource is never passed off as created on a call that
/// did not answer 2xx.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, VPN_CONNECTION_PROPERTIES)?;
    let mut parameters = vec![
        (
            "CustomerGatewayId".to_string(),
            required(resource, "CustomerGatewayId")?,
        ),
        ("Type".to_string(), required(resource, "Type")?),
    ];
    for member in CONNECTION_SCALAR_MEMBERS {
        if let Some(value) = scalar(resource, member) {
            parameters.push(((*member).to_string(), value));
        }
    }
    for member in OPTION_MEMBERS {
        if let Some(value) = scalar(resource, member) {
            parameters.push((format!("Options.{member}"), value));
        }
    }
    for (index, declared) in structures(&resource.properties, TUNNEL_OPTIONS_PROPERTY)
        .iter()
        .enumerate()
    {
        let position = index + 1;
        for member in TUNNEL_MEMBERS {
            if let Some(value) = declared_member(declared, member) {
                parameters.push((
                    format!("Options.{TUNNEL_OPTIONS_MEMBER}.{position}.{member}"),
                    value,
                ));
            }
        }
    }
    let answered = call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        "CreateVpnConnection",
        &parameters,
    )
    .await?;
    let vpn_connection_id = reported(
        &answered,
        VPN_CONNECTION_ELEMENT,
        VPN_CONNECTION_ID_MEMBER,
    )?;
    tag_resource(
        ctx,
        region,
        &vpn_connection_id,
        &tags_of(&resource.properties, propagated),
    )
    .await?;
    let mut attributes = BTreeMap::new();
    attributes.insert(
        VPN_CONNECTION_ID_ATTRIBUTE.to_string(),
        vpn_connection_id.clone(),
    );
    Ok(Created {
        physical_resource_id: Some(vpn_connection_id),
        attributes,
    })
}

/// The properties a connection that already exists can take a NEW VALUE for.
///
/// Only its TAG SET: every other property of the type is a member of the create, and the calls
/// Amazon EC2 publishes for changing one on a connection that exists — `ModifyVpnConnection`
/// moves it to another gateway, `ModifyVpnConnectionOptions` restates its network CIDRs — are
/// not applied here, so a changed declaration is reported as not applied rather than as a
/// success that dropped the caller's change.
fn updatable_properties() -> &'static [&'static str] {
    &["Tags"]
}

/// Apply a CHANGED declaration to the connection the stack created.
///
/// Nothing but the tag set can have been applied, and that is reconciled after the configuration
/// change ([`retag`]), so such a change IS applied; every other change is reported as not
/// applied (`Ok(None)`), which [`super::reconcile`] turns into the resource's replacement rather
/// than a success that dropped it.
pub(super) fn update(
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let changed = changed_properties(&resource.properties, declared);
    if !every_change_applied(&changed, updatable_properties()) {
        return Ok(UNAPPLIED);
    }
    Ok(applied_in_place())
}

/// Bring the tags of the connection a record names to the ones this deployment gives it, through
/// Amazon EC2's own `CreateTags` and `DeleteTags` ([`retag_ec2_resource`]).
///
/// The connection is addressed by the id its create answered — which IS the resource's physical
/// id.
pub(super) async fn retag(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    crate::state::provisioner::ec2_in_place::retag_ec2_resource(
        ctx,
        region,
        &resource.physical_resource_id,
        &tags_of(declared, propagated),
    )
    .await
}

/// Whether Amazon EC2 reports the created connection ready for a client to use.
///
/// `CreateVpnConnection` answers the connection in a state no traffic passes through — a tunnel
/// of a `pending` connection is not up yet — so this asks rather than assumes:
/// [`STATE_AVAILABLE`] is ready, [`STATE_PENDING`] is waited out, and every other state is one no
/// wait brings it out of (a connection being torn down out of this stack's reach, one that
/// service no longer holds at all).
pub(super) async fn readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(state) = reported_state(ctx, region, physical_resource_id).await? else {
        return Ok(Readiness::Failed(format!(
            "Amazon EC2 holds no VPN connection for {physical_resource_id}"
        )));
    };
    if state == STATE_AVAILABLE {
        return Ok(Readiness::Ready);
    }
    if state == STATE_PENDING {
        return Ok(Readiness::Pending(state));
    }
    Ok(Readiness::Failed(format!(
        "Amazon EC2 reports the VPN connection {physical_resource_id} in state {state}"
    )))
}

/// Whether Amazon EC2 has finished removing a deleted connection.
///
/// `DeleteVpnConnection` moves the connection into `deleting` rather than taking it away as it
/// answers, and that service reports when it has finished — so the stack holds the deletion open
/// until the connection is gone there or reports [`STATE_DELETED`], and a client that reads the
/// deletion as complete finds nothing still being torn down.
pub(super) async fn removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    match reported_state(ctx, region, physical_resource_id).await? {
        None => Ok(Removal::Gone),
        Some(state) if state == STATE_DELETED => Ok(Removal::Gone),
        Some(state) => Ok(Removal::Pending(state)),
    }
}

/// Delete the connection a stack created, addressed by the identifier Amazon EC2 minted for it —
/// this resource's physical id, which is what `Ref` returns for the type.
///
/// A connection that service no longer holds is already in the state the delete asks for, judged
/// on the CODE its delete answers for one it does not hold ([`NOT_FOUND_SUFFIX`]) and never on a
/// message.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    match call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        "DeleteVpnConnection",
        &[(
            "VpnConnectionId".to_string(),
            resource.physical_resource_id.clone(),
        )],
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if not_held(&refusal) => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The state Amazon EC2 reports the connection in, or `None` for one it does not hold.
///
/// The one read behind [`readiness`] and [`removal`], so the two ask that service the same
/// question and read its answer the same way: the describe is given the ONE id, so its result set
/// holds one entry, and the entry's own `<state>` is read out of that set rather than as the
/// first element of that name anywhere in the document.
async fn reported_state(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<String>, Refusal> {
    let answered = match call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        "DescribeVpnConnections",
        &[(
            "VpnConnectionId.1".to_string(),
            physical_resource_id.to_string(),
        )],
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if not_held(&refusal) => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    // An answer carrying no result set at all is a connection that service does not hold, read
    // the way the sibling arms read one ([`super::ec2_transit_gateway`]).
    if result_set(&answered, VPN_CONNECTION_SET).is_none() {
        return Ok(None);
    }
    Ok(set_entry(&answered, VPN_CONNECTION_SET, STATE_MEMBER))
}

/// Whether a refusal says Amazon EC2 holds no connection under the id the call named.
///
/// The read and the delete of a connection word that one answer with two codes — the describe's
/// carries no [`NOT_FOUND_SUFFIX`] ([`INVALID_VPN_CONNECTION_ID`]) — so both are read here,
/// never a message.
fn not_held(refusal: &Refusal) -> bool {
    refusal.code == INVALID_VPN_CONNECTION_ID || refusal.code.ends_with(NOT_FOUND_SUFFIX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every member an arm sends is a published property of the type it sends it for, so the set
    /// a declaration may carry and the set the create applies cannot drift apart.
    #[test]
    fn every_sent_member_is_a_published_property() {
        for member in CONNECTION_SCALAR_MEMBERS.iter().chain(OPTION_MEMBERS) {
            assert!(
                VPN_CONNECTION_PROPERTIES.contains(member),
                "case {member:?}: expected the sent member to be a published property of \
                 {EC2_VPN_CONNECTION}, got none"
            );
        }
        for property in ["CustomerGatewayId", "Type", TUNNEL_OPTIONS_PROPERTY] {
            assert!(
                VPN_CONNECTION_PROPERTIES.contains(&property),
                "case {property:?}: expected the sent member to be a published property of \
                 {EC2_VPN_CONNECTION}, got none"
            );
        }
    }

    /// RULE: a refusal that says the service holds no connection under the id is read as one,
    /// whichever of the two codes that answer carries, and every other refusal is left to fail
    /// the resource — the rows differing along the code.
    #[test]
    fn a_connection_that_service_does_not_hold_is_read_from_the_code() {
        let rows: &[(&str, bool)] = &[
            (INVALID_VPN_CONNECTION_ID, true),
            ("InvalidVpnConnectionID.NotFound", true),
            ("InvalidCustomerGatewayID.NotFound", true),
            ("InvalidParameterValue", false),
            ("IncorrectState", false),
            ("", false),
        ];
        for (code, expected) in rows {
            let refusal = Refusal {
                code: (*code).to_string(),
                message: String::new(),
            };
            let read = not_held(&refusal);
            assert_eq!(
                read, *expected,
                "case {code:?}: expected not-held {expected:?}, got {read:?}"
            );
        }
    }
}
