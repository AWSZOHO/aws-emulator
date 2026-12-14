// SPDX-License-Identifier: CC0-1.0

//! The two Amazon EC2 TRANSIT GATEWAY ROUTING BINDINGS a stack declares — the association
//! that binds one attachment to one route table, and the propagation that pushes that
//! attachment's routes into one — each made in Amazon EC2 itself.
//!
//! ## The rule this module carries
//!
//! A declared resource of a type whose owning service this emulator serves is CREATED in that
//! service, so the binding a template declares really holds there: the same rule
//! [`super::ec2_transit_gateway`] records for the gateway, its route tables and its
//! attachments, and [`super::ec2_vpc_network`], [`super::ec2_ipam`] and
//! [`super::ec2_network_plumbing`] for the rest of the VPC estate. A binding the stack only
//! RECORDED would leave the route table it names associated with nothing and propagating
//! nothing: `GetTransitGatewayRouteTableAssociations` and
//! `GetTransitGatewayRouteTablePropagations` would report an empty set for a table the
//! template wired an attachment into, nothing would forward through the gateway, and a client
//! that deployed the standard hub-and-spoke template would find the hub's routing unbuilt.
//!
//! These types live in their own module beside the rest of that family for the reason that
//! module records: the file that drives the algorithm is far past the length a change to this
//! repository may touch, so a type added now brings its own module. The seam that reaches them
//! is [`super::Owner`].
//!
//! ## What each type's properties are, and what identifies one
//!
//! Both types publish exactly the two properties their own call takes — the route table and
//! the attachment ([`BINDING_PROPERTIES`]):
//!
//! * `AWS::EC2::TransitGatewayRouteTableAssociation` is one
//!   `AssociateTransitGatewayRouteTable`, whose two required members those properties are
//!   (`smithy_query(query="operation",operation="AssociateTransitGatewayRouteTable")`), undone
//!   by `DisassociateTransitGatewayRouteTable`, which takes the same pair.
//! * `AWS::EC2::TransitGatewayRouteTablePropagation` is one
//!   `EnableTransitGatewayRouteTablePropagation` over that same pair, undone by
//!   `DisableTransitGatewayRouteTablePropagation`.
//!
//! Neither binding is a resource Amazon EC2 mints an identifier for: every call of that
//! service on one names the route table and the attachment TOGETHER, and the reports of one
//! (`TransitGatewayRouteTableAssociation`, `TransitGatewayRouteTablePropagation`) carry no id
//! of their own either. So what identifies one is what it binds — the type's primary
//! identifier is the COMPOSITE of its two properties ([`BINDING_IDENTITY`], registered with
//! [`crate::state::template::composite_identity_properties`]) — and the resource's physical id
//! is that pair, which is what every question below addresses the binding by
//! ([`bound_pair`]).
//!
//! ## The non-terminal state each comes up in
//!
//! Neither call answers the binding in force: an association comes back `associating` and a
//! propagation `enabling` (`smithy_query(query="shape",shape="TransitGatewayAssociationState")`
//! → `associating`, `associated`, `disassociating`, `disassociated`;
//! `smithy_query(query="shape",shape="TransitGatewayPropagationState")` → `enabling`,
//! `enabled`, `disabling`, `disabled`), so the stack holds the resource's creation open until
//! that service reports it in force ([`readiness`]) — nothing is associated or propagating
//! before then — and holds its REMOVAL open until that service reports the binding gone
//! ([`removal`]), because a route table whose associations are still being taken down refuses
//! its own delete, which is the next thing a teardown of such a stack asks for.

use std::collections::BTreeMap;

use serde_json::Value;

use super::ec2_ipam::result_set;
use super::ec2_vpc_network::{
    refuse_unmapped_properties, required, set_entry, EC2_API_VERSION, EC2_SIGNING_NAME,
    NOT_FOUND_SUFFIX,
};
use super::{call_query, Created, Readiness, Refusal, Removal};
use crate::state::provisioner::ec2_in_place::{
    applied_in_place, changed_properties, every_change_applied, UNAPPLIED,
};
use crate::state::template::COMPOSITE_IDENTITY_SEPARATOR;
use crate::state::StoredResource;

/// The resource types this module provisions.
pub(in crate::state) const EC2_TRANSIT_GATEWAY_ROUTE_TABLE_ASSOCIATION: &str =
    "AWS::EC2::TransitGatewayRouteTableAssociation";
pub(in crate::state) const EC2_TRANSIT_GATEWAY_ROUTE_TABLE_PROPAGATION: &str =
    "AWS::EC2::TransitGatewayRouteTablePropagation";

/// The two parts of either type's COMPOSITE primary identifier, in the order both the type's
/// own property list and the calls that make and unmake the binding name them: the route
/// table first, the attachment second.
///
/// Registered with [`crate::state::template::composite_identity_properties`], so a declared
/// binding's physical id — and what its `Ref` returns — is that pair joined, and the record
/// the stack's own teardown acts on carries exactly the pair to unbind.
pub(in crate::state) const BINDING_IDENTITY: &[&str] =
    &["TransitGatewayRouteTableId", "TransitGatewayAttachmentId"];

/// Every property either type publishes, which is that same pair: a declared property this
/// module does not apply is REFUSED ([`refuse_unmapped_properties`]), so a binding is never
/// reported made with less than its declaration asked for.
pub(in crate::state) const BINDING_PROPERTIES: &[&str] = BINDING_IDENTITY;

/// `TransitGatewayAssociationState`'s `associated`: the state an association is IN FORCE in,
/// and `associating`, the one every new association is answered in.
const ASSOCIATION_STATE_ASSOCIATED: &str = "associated";
const ASSOCIATION_STATE_ASSOCIATING: &str = "associating";

/// `TransitGatewayPropagationState`'s `enabled`: the state a propagation is IN FORCE in, and
/// `enabling`, the one every new propagation is answered in.
const PROPAGATION_STATE_ENABLED: &str = "enabled";
const PROPAGATION_STATE_ENABLING: &str = "enabling";

/// The code Amazon EC2 refuses a request its current state does not admit with, which is what
/// a binding that is not there answers an unbind with: the state the delete asks for is the
/// one that service is already in.
const INCORRECT_STATE: &str = "IncorrectState";

/// Which of this module's two bindings one resource is.
///
/// Visible to the whole of this service's state module, because it travels with
/// [`super::Owner`], as the other Amazon EC2 kinds do: the algorithm resolves a type's owner
/// once and passes it back to the arms here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Kind {
    /// `AWS::EC2::TransitGatewayRouteTableAssociation`.
    Association,
    /// `AWS::EC2::TransitGatewayRouteTablePropagation`.
    Propagation,
}

impl Kind {
    /// The call that MAKES this binding, and the one that takes it away.
    fn calls(self) -> (&'static str, &'static str) {
        match self {
            Self::Association => (
                "AssociateTransitGatewayRouteTable",
                "DisassociateTransitGatewayRouteTable",
            ),
            Self::Propagation => (
                "EnableTransitGatewayRouteTablePropagation",
                "DisableTransitGatewayRouteTablePropagation",
            ),
        }
    }

    /// The report of this binding Amazon EC2 serves for one route table, and the name that
    /// report's result set carries: the `xmlName` of the member each operation answers its
    /// list under (`associations`, `transitGatewayRouteTablePropagations`).
    fn report(self) -> (&'static str, &'static str) {
        match self {
            Self::Association => ("GetTransitGatewayRouteTableAssociations", "associations"),
            Self::Propagation => (
                "GetTransitGatewayRouteTablePropagations",
                "transitGatewayRouteTablePropagations",
            ),
        }
    }

    /// The state this binding is IN FORCE in, and the one it is still coming up in.
    fn in_force(self) -> (&'static str, &'static str) {
        match self {
            Self::Association => (ASSOCIATION_STATE_ASSOCIATED, ASSOCIATION_STATE_ASSOCIATING),
            Self::Propagation => (PROPAGATION_STATE_ENABLED, PROPAGATION_STATE_ENABLING),
        }
    }

    /// What one of these bindings is called in a sentence about it.
    fn noun(self) -> &'static str {
        match self {
            Self::Association => "transit gateway route table association",
            Self::Propagation => "transit gateway route table propagation",
        }
    }
}

/// The kind `resource_type` names, or `None` for a type this module does not own.
pub(super) fn kind_of(resource_type: &str) -> Option<Kind> {
    match resource_type {
        EC2_TRANSIT_GATEWAY_ROUTE_TABLE_ASSOCIATION => Some(Kind::Association),
        EC2_TRANSIT_GATEWAY_ROUTE_TABLE_PROPAGATION => Some(Kind::Propagation),
        _ => None,
    }
}

/// Make the binding one of these types declares, in Amazon EC2 itself — so a client that
/// deployed the stack and then calls `ec2 get-transit-gateway-route-table-associations` (or
/// `get-transit-gateway-route-table-propagations`) on the table the template named reads the
/// attachment back under it.
///
/// `Err` is EC2's own refusal of the call — a route table or an attachment it does not hold,
/// an attachment that is already associated with a route table ("you can associate only one
/// route table with an attachment"), a pair that already propagates — which is what the
/// resource fails with. The binding is never passed off as made on a call that did not answer
/// 2xx.
///
/// The resource keeps the physical id its type's composite identifier gives it: the binding is
/// addressed by the pair it binds rather than by an id of its own, and that pair IS that id.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, BINDING_PROPERTIES)?;
    let parameters = vec![
        (
            "TransitGatewayRouteTableId".to_string(),
            required(resource, "TransitGatewayRouteTableId")?,
        ),
        (
            "TransitGatewayAttachmentId".to_string(),
            required(resource, "TransitGatewayAttachmentId")?,
        ),
    ];
    let (make, _) = kind.calls();
    call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        make,
        &parameters,
    )
    .await?;
    Ok(Created::attributes(BTreeMap::new()))
}

/// Apply a CHANGED declaration to the binding the stack made.
///
/// Neither property can be applied to a binding that exists: both are the binding it IS, so
/// re-pointing either asks for a DIFFERENT binding — which the deployment makes by replacing
/// the resource, every part of a composite identifier being a create-only property of its type
/// ([`crate::state::template::replacement_properties`]). So no change is applied here, and one
/// that reaches this is reported as not applied (`Ok(None)`), which [`super::reconcile`] turns
/// into the resource's failure rather than a success that dropped the caller's change.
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

/// Whether Amazon EC2 reports the binding in force.
///
/// Neither call answers one in force — an association comes back `associating` and a
/// propagation `enabling` — so this ASKS rather than assumes: the state the binding is still
/// coming up in is waited out, the one it is in force in is ready, and every other state is
/// one no wait brings it out of (a binding being taken down out of this stack's reach, one
/// that service no longer reports at all).
pub(super) async fn readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some((route_table_id, attachment_id)) = bound_pair(physical_resource_id) else {
        return Ok(Readiness::Failed(unbound_reason(kind, physical_resource_id)));
    };
    let (in_force, coming_up) = kind.in_force();
    let Some(state) = reported_state(ctx, region, kind, route_table_id, attachment_id).await?
    else {
        return Ok(Readiness::Failed(format!(
            "Amazon EC2 reports no {noun} of {attachment_id} with {route_table_id}",
            noun = kind.noun(),
        )));
    };
    if state == in_force {
        return Ok(Readiness::Ready);
    }
    if state == coming_up {
        return Ok(Readiness::Pending(state));
    }
    Ok(Readiness::Failed(format!(
        "Amazon EC2 reports the {noun} of {attachment_id} with {route_table_id} in state \
         {state}",
        noun = kind.noun(),
    )))
}

/// Whether Amazon EC2 has finished taking the binding down.
///
/// Each unbind moves the binding into the transient state of that work rather than taking it
/// away as it answers, and that service reports when it has finished — so the stack holds the
/// deletion open until that service no longer reports the pair. Which matters beyond the
/// report: "if there are any route tables associated with the transit gateway route table, you
/// must first run DisassociateRouteTable before you can delete the transit gateway route
/// table", so a teardown that read this removal as finished early would then be refused the
/// delete of the very table the binding named.
pub(super) async fn removal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    physical_resource_id: &str,
) -> Result<Removal, Refusal> {
    let Some((route_table_id, attachment_id)) = bound_pair(physical_resource_id) else {
        return Ok(Removal::Gone);
    };
    match reported_state(ctx, region, kind, route_table_id, attachment_id).await? {
        None => Ok(Removal::Gone),
        Some(state) => Ok(Removal::Pending(state)),
    }
}

/// Take the binding a stack made down, addressed by the pair it binds — which is this
/// resource's physical id, and what `Ref` returns for the type.
///
/// A pair that service no longer holds a binding for is already in the state the delete asks
/// for, judged on the CODE its unbind answers and never on a message: a route table or an
/// attachment it no longer holds ([`NOT_FOUND_SUFFIX`]), and a pair it holds no binding
/// between ([`INCORRECT_STATE`], the code this resource family answers a request its current
/// state does not admit).
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let Some((route_table_id, attachment_id)) = bound_pair(&resource.physical_resource_id) else {
        // The resource was never bound to a pair at all, so there is nothing to unbind: a
        // declaration short of either half is refused by the create
        // ([`create`] requires both), which is what such a record is left by.
        return Ok(());
    };
    let (_, unbind) = kind.calls();
    match call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        unbind,
        &[
            (
                "TransitGatewayRouteTableId".to_string(),
                route_table_id.to_string(),
            ),
            (
                "TransitGatewayAttachmentId".to_string(),
                attachment_id.to_string(),
            ),
        ],
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal)
            if refusal.code.ends_with(NOT_FOUND_SUFFIX) || refusal.code == INCORRECT_STATE =>
        {
            Ok(())
        }
        Err(refusal) => Err(refusal),
    }
}

/// The state Amazon EC2 reports the binding of `attachment_id` with `route_table_id` in, or
/// `None` for a pair it reports no binding between.
///
/// The one read behind [`readiness`] and [`removal`], so the two ask that service the same
/// question and read its answer the same way: the report is given the ONE route table and
/// filtered to the ONE attachment (`transit-gateway-attachment-id`, a filter both operations
/// publish), so its result set holds at most one entry and the entry's own `<state>` is read
/// out of that set rather than as the first element of that name anywhere in the document.
async fn reported_state(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    route_table_id: &str,
    attachment_id: &str,
) -> Result<Option<String>, Refusal> {
    let (report, set) = kind.report();
    let answered = match call_query(
        ctx,
        EC2_SIGNING_NAME,
        region,
        EC2_API_VERSION,
        report,
        &[
            (
                "TransitGatewayRouteTableId".to_string(),
                route_table_id.to_string(),
            ),
            (
                "Filter.1.Name".to_string(),
                "transit-gateway-attachment-id".to_string(),
            ),
            ("Filter.1.Value.1".to_string(), attachment_id.to_string()),
        ],
    )
    .await
    {
        Ok(answered) => answered,
        // A route table that service no longer holds holds no binding either, which is the
        // same answer as an empty report.
        Err(refusal) if refusal.code.ends_with(NOT_FOUND_SUFFIX) => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    // A report of a table that holds no binding for the filtered attachment carries an EMPTY
    // result set rather than a refusal, so an answer with no entry is a pair it holds nothing
    // for.
    if result_set(&answered, set).is_none() {
        return Ok(None);
    }
    Ok(set_entry(&answered, set, "state"))
}

/// The pair a binding's physical id is: the route table and the attachment it binds, as its
/// type's composite primary identifier joins them
/// ([`crate::state::template::COMPOSITE_IDENTITY_SEPARATOR`]).
///
/// `None` for an id that is not such a pair — the identity a declaration short of either half
/// keeps, which no call of this module can be made with.
fn bound_pair(physical_resource_id: &str) -> Option<(&str, &str)> {
    let (route_table_id, attachment_id) =
        physical_resource_id.split_once(COMPOSITE_IDENTITY_SEPARATOR)?;
    (!route_table_id.is_empty() && !attachment_id.is_empty())
        .then_some((route_table_id, attachment_id))
}

/// Why a resource whose physical id is no pair is failed: nothing identifies the binding it
/// was meant to be, so no read of that service could be made about it.
fn unbound_reason(kind: Kind, physical_resource_id: &str) -> String {
    format!(
        "{physical_resource_id} names no {noun}: a binding is identified by the transit \
         gateway route table and the attachment it binds",
        noun = kind.noun(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every type this module owns is resolved to its own kind, and a type it does not
    /// own to none — the rows differing along which of the two bindings the name is, and
    /// covering the types of the same family another module owns.
    #[test]
    fn each_declared_type_resolves_to_its_own_kind() {
        let rows: &[(&str, Option<Kind>)] = &[
            (
                EC2_TRANSIT_GATEWAY_ROUTE_TABLE_ASSOCIATION,
                Some(Kind::Association),
            ),
            (
                EC2_TRANSIT_GATEWAY_ROUTE_TABLE_PROPAGATION,
                Some(Kind::Propagation),
            ),
            ("AWS::EC2::TransitGatewayRouteTable", None),
            ("AWS::EC2::TransitGatewayAttachment", None),
            ("AWS::EC2::SubnetRouteTableAssociation", None),
        ];
        for (resource_type, expected) in rows {
            let resolved = kind_of(resource_type);
            assert_eq!(
                resolved, *expected,
                "case {resource_type:?}: expected {expected:?}, got {resolved:?}"
            );
        }
    }

    /// RULE: a binding is addressed by the pair its composite identity joins, so the id the
    /// identity rules give it reads back as exactly that pair — and an id that is no pair
    /// names no binding, whichever way it falls short.
    #[test]
    fn a_binding_is_addressed_by_the_pair_its_identity_joins() {
        let joined = format!("tgw-rtb-0a1b2c3d4e5f60718{COMPOSITE_IDENTITY_SEPARATOR}tgw-attach-0a1b2c3d4e5f60719");
        assert_eq!(
            bound_pair(&joined),
            Some((
                "tgw-rtb-0a1b2c3d4e5f60718",
                "tgw-attach-0a1b2c3d4e5f60719"
            )),
            "case {joined:?}: expected the pair the identity joins, got {:?}",
            bound_pair(&joined)
        );
        for case in [
            // The generated name a declaration short of a half keeps, a pair missing either
            // side, and the empty id.
            "routing-stack-Association-ABCDEFGH",
            "tgw-rtb-0a1b2c3d4e5f60718",
            "|tgw-attach-0a1b2c3d4e5f60719",
            "tgw-rtb-0a1b2c3d4e5f60718|",
            "",
        ] {
            let read = bound_pair(case);
            assert!(
                read.is_none(),
                "case {case:?}: expected no pair, got {read:?}"
            );
        }
    }

    /// Each kind's calls, report and states are the ones of its own operation family: the
    /// association's and the propagation's cannot be crossed.
    #[test]
    fn each_kind_names_its_own_operations() {
        for (kind, make, unbind, report) in [
            (
                Kind::Association,
                "AssociateTransitGatewayRouteTable",
                "DisassociateTransitGatewayRouteTable",
                "GetTransitGatewayRouteTableAssociations",
            ),
            (
                Kind::Propagation,
                "EnableTransitGatewayRouteTablePropagation",
                "DisableTransitGatewayRouteTablePropagation",
                "GetTransitGatewayRouteTablePropagations",
            ),
        ] {
            assert_eq!(
                kind.calls(),
                (make, unbind),
                "case {kind:?}: expected the calls of its own family, got {:?}",
                kind.calls()
            );
            assert_eq!(
                kind.report().0,
                report,
                "case {kind:?}: expected the report of its own family, got {:?}",
                kind.report()
            );
            let (in_force, coming_up) = kind.in_force();
            assert_ne!(
                in_force, coming_up,
                "case {kind:?}: expected the state in force to differ from the transient one, \
                 got {in_force}"
            );
        }
    }
}
