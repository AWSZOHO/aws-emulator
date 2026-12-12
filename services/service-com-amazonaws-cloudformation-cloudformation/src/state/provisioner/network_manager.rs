// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of AWS Network Manager's own global-network control plane:
//! the global network an `AWS::NetworkManager::GlobalNetwork` declares, the site, device and
//! link that describe a network inside it, the device-to-device connection, and the three
//! BINDINGS a template declares over them — a device wired to a link, a transit gateway
//! registered with the global network, and a customer gateway associated with a device. One
//! file of [`super`]'s per-type arms, dispatched to by its `Provisioner`.
//!
//! Every object of that service lives INSIDE a global network, which each of its operations
//! binds as the `GlobalNetworkId` `@httpLabel` of `/global-networks/{GlobalNetworkId}/…`
//! (`smithy_query(query="operation",operation="CreateSite,CreateDevice,CreateLink,\
//! CreateConnection,AssociateLink,RegisterTransitGateway,AssociateCustomerGateway")`), so one
//! set of arms serves all eight types and WHICH one it is travels with the dispatch variant
//! ([`Resource`]). A type's properties ARE its create's own members, named identically on both
//! sides, so the evaluated property document is the request less the global network the URI
//! carries and less the tag list the create takes as a member of its own.
//!
//! The identities fall in three groups, each the type's published primary identifier:
//!
//! * a GLOBAL NETWORK is identified by the `Id` that service mints — `CreateGlobalNetwork`
//!   takes no identifier at all and answers the `GlobalNetworkId` it assigned — so that id is
//!   the resource's physical id and the handle every later call takes;
//! * a SITE, a DEVICE, a LINK and a CONNECTION are identified by the global network they live
//!   in TOGETHER WITH the id that service mints for them (`SiteId`, `DeviceId`, `LinkId`,
//!   `ConnectionId`), which is the pair every call about one addresses it by, so the physical
//!   id of one is that pair joined ([`template::composite_identity_pair`]) and the declaration
//!   itself carries only half of it;
//! * the three BINDINGS are no objects of that service's own — it mints no identifier for one,
//!   every call about one naming what it binds — so what identifies one is exactly what its
//!   declaration states ([`super::template::composite_identity_properties`]) and these arms
//!   answer no identity at all.
//!
//! Nothing is invented: what a resource publishes is read off that service's own answer, and
//! everything a declaration states is resolved by that service exactly as it is for a client's
//! own call — a global network it does not hold, a device and a link at different sites, and a
//! transit gateway ARN of another account are all its refusals, which fail the resource and
//! roll the stack back rather than publishing a handle nothing answers for.

use super::*;

/// AWS Network Manager's signing name, from its model (`sigv4Name: networkmanager`), which
/// speaks `restJson1` — so its calls ride on [`call_rest_json_named`], each on the URI its own
/// operation's `@http` binding declares, naming the operation so a refusal is reported the way
/// that service's own SDK raises it.
pub(super) const NETWORKMANAGER_SIGNING_NAME: &str = "networkmanager";

/// `AWS::NetworkManager::GlobalNetwork`: the private network every other object of that
/// service lives in. "Ref returns the global network id", which `CreateGlobalNetwork` mints.
pub(in crate::state) const NETWORKMANAGER_GLOBAL_NETWORK: &str =
    "AWS::NetworkManager::GlobalNetwork";
/// `AWS::NetworkManager::Site`: one physical location inside a global network.
pub(in crate::state) const NETWORKMANAGER_SITE: &str = "AWS::NetworkManager::Site";
/// `AWS::NetworkManager::Device`: one device at such a site.
pub(in crate::state) const NETWORKMANAGER_DEVICE: &str = "AWS::NetworkManager::Device";
/// `AWS::NetworkManager::Link`: one network link at such a site.
pub(in crate::state) const NETWORKMANAGER_LINK: &str = "AWS::NetworkManager::Link";
/// `AWS::NetworkManager::Connection`: the connection BETWEEN two devices of a global network.
pub(in crate::state) const NETWORKMANAGER_CONNECTION: &str = "AWS::NetworkManager::Connection";
/// `AWS::NetworkManager::LinkAssociation`: the association of one device with one link.
pub(in crate::state) const NETWORKMANAGER_LINK_ASSOCIATION: &str =
    "AWS::NetworkManager::LinkAssociation";
/// `AWS::NetworkManager::TransitGatewayRegistration`: the registration of one transit gateway
/// with a global network.
pub(in crate::state) const NETWORKMANAGER_TRANSIT_GATEWAY_REGISTRATION: &str =
    "AWS::NetworkManager::TransitGatewayRegistration";
/// `AWS::NetworkManager::CustomerGatewayAssociation`: the association of one customer gateway
/// with a device of a global network.
pub(in crate::state) const NETWORKMANAGER_CUSTOMER_GATEWAY_ASSOCIATION: &str =
    "AWS::NetworkManager::CustomerGatewayAssociation";

/// The property every one of these types names the global network it lives in by, which is
/// also the member every answer of that service reports it in.
pub(in crate::state) const GLOBAL_NETWORK_ID: &str = "GlobalNetworkId";
/// The property a device is named by, which `AssociateLink`, `CreateConnection` and
/// `AssociateCustomerGateway` each take under that same name.
pub(in crate::state) const DEVICE_ID: &str = "DeviceId";
/// The property a link is named by, taken under that same name by the calls that reference one.
pub(in crate::state) const LINK_ID: &str = "LinkId";
/// The property a site is named by.
pub(in crate::state) const SITE_ID: &str = "SiteId";
/// The property a connection's own minted id is reported in.
const CONNECTION_ID: &str = "ConnectionId";
/// The property a transit gateway registration names its gateway by, which
/// `RegisterTransitGateway` and `DeregisterTransitGateway` each take under that same name.
pub(in crate::state) const TRANSIT_GATEWAY_ARN: &str = "TransitGatewayArn";
/// The property a customer gateway association names its gateway by, the same way.
pub(in crate::state) const CUSTOMER_GATEWAY_ARN: &str = "CustomerGatewayArn";
/// The property every taggable one of these types states its tag set in, which each create
/// takes as the `TagList` member of its own (`smithy_query(query="shape",shape="Tag")` spells a
/// tag's `Key` and `Value`).
const TAGS: &str = "Tags";

/// `AWS::NetworkManager::Site`'s primary identifier: the global network and the `SiteId` that
/// service mints, which is the pair `GetSites`, `UpdateSite` and `DeleteSite` address one by.
pub(in crate::state) const SITE_IDENTITY: &[&str] = &[GLOBAL_NETWORK_ID, SITE_ID];
/// `AWS::NetworkManager::Device`'s, for the same reason.
pub(in crate::state) const DEVICE_IDENTITY: &[&str] = &[GLOBAL_NETWORK_ID, DEVICE_ID];
/// `AWS::NetworkManager::Link`'s, for the same reason.
pub(in crate::state) const LINK_IDENTITY: &[&str] = &[GLOBAL_NETWORK_ID, LINK_ID];
/// `AWS::NetworkManager::Connection`'s, for the same reason.
pub(in crate::state) const CONNECTION_IDENTITY: &[&str] = &[GLOBAL_NETWORK_ID, CONNECTION_ID];
/// `AWS::NetworkManager::LinkAssociation`'s: the three values `AssociateLink`,
/// `GetLinkAssociations` and `DisassociateLink` each name one association by.
pub(in crate::state) const LINK_ASSOCIATION_IDENTITY: &[&str] =
    &[GLOBAL_NETWORK_ID, DEVICE_ID, LINK_ID];
/// `AWS::NetworkManager::TransitGatewayRegistration`'s: the global network and the gateway's
/// ARN, the pair `RegisterTransitGateway` makes and `DeregisterTransitGateway` removes.
pub(in crate::state) const TRANSIT_GATEWAY_REGISTRATION_IDENTITY: &[&str] =
    &[GLOBAL_NETWORK_ID, TRANSIT_GATEWAY_ARN];
/// `AWS::NetworkManager::CustomerGatewayAssociation`'s, for the same reason.
pub(in crate::state) const CUSTOMER_GATEWAY_ASSOCIATION_IDENTITY: &[&str] =
    &[GLOBAL_NETWORK_ID, CUSTOMER_GATEWAY_ARN];

/// The collection every global network of the account is bound under, from
/// `CreateGlobalNetwork`'s own `@http` binding (`POST /global-networks`).
const GLOBAL_NETWORKS_URI: &str = "/global-networks";

/// The error code that service answers for an object it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of every delete and read here).
const RESOURCE_NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// WHICH of the eight types an arm is acting on, carried by the dispatch variant so one set of
/// arms serves every `AWS::NetworkManager::*` type this catalogue provisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Resource {
    /// `AWS::NetworkManager::GlobalNetwork`.
    GlobalNetwork,
    /// `AWS::NetworkManager::Site`.
    Site,
    /// `AWS::NetworkManager::Device`.
    Device,
    /// `AWS::NetworkManager::Link`.
    Link,
    /// `AWS::NetworkManager::Connection`.
    Connection,
    /// `AWS::NetworkManager::LinkAssociation`.
    LinkAssociation,
    /// `AWS::NetworkManager::TransitGatewayRegistration`.
    TransitGatewayRegistration,
    /// `AWS::NetworkManager::CustomerGatewayAssociation`.
    CustomerGatewayAssociation,
}

impl Resource {
    /// The operation that CREATES one, from that service's own model.
    fn create_operation(self) -> &'static str {
        match self {
            Self::GlobalNetwork => "CreateGlobalNetwork",
            Self::Site => "CreateSite",
            Self::Device => "CreateDevice",
            Self::Link => "CreateLink",
            Self::Connection => "CreateConnection",
            Self::LinkAssociation => "AssociateLink",
            Self::TransitGatewayRegistration => "RegisterTransitGateway",
            Self::CustomerGatewayAssociation => "AssociateCustomerGateway",
        }
    }

    /// The segment of `/global-networks/{GlobalNetworkId}/…` the type's collection is bound
    /// under, from its create's own `@http` URI. Empty for the global network itself, which is
    /// bound under no parent.
    fn collection_segment(self) -> &'static str {
        match self {
            Self::GlobalNetwork => "",
            Self::Site => "sites",
            Self::Device => "devices",
            Self::Link => "links",
            Self::Connection => "connections",
            Self::LinkAssociation => "link-associations",
            Self::TransitGatewayRegistration => "transit-gateway-registrations",
            Self::CustomerGatewayAssociation => "customer-gateway-associations",
        }
    }

    /// The members the create takes in its DOCUMENT — the type's own properties less the global
    /// network the URI carries and less the tag list, which travels separately
    /// ([`Self::takes_tags`]). Each is spelled identically on both sides.
    fn created_properties(self) -> &'static [&'static str] {
        match self {
            Self::GlobalNetwork => &["Description"],
            Self::Site => &["Description", "Location"],
            Self::Device => &[
                "AWSLocation",
                "Description",
                "Location",
                "Model",
                "SerialNumber",
                SITE_ID,
                "Type",
                "Vendor",
            ],
            Self::Link => &["Bandwidth", "Description", "Provider", SITE_ID, "Type"],
            Self::Connection => &[
                "ConnectedDeviceId",
                "ConnectedLinkId",
                "Description",
                DEVICE_ID,
                LINK_ID,
            ],
            Self::LinkAssociation => &[DEVICE_ID, LINK_ID],
            Self::TransitGatewayRegistration => &[TRANSIT_GATEWAY_ARN],
            Self::CustomerGatewayAssociation => &[CUSTOMER_GATEWAY_ARN, DEVICE_ID, LINK_ID],
        }
    }

    /// The members the type's own `Update…` takes beside the identity its URI carries, or the
    /// EMPTY list for a type that service publishes no update of — the three bindings, which it
    /// only makes and breaks.
    fn updated_properties(self) -> &'static [&'static str] {
        match self {
            Self::GlobalNetwork => &["Description"],
            Self::Site => &["Description", "Location"],
            Self::Device => &[
                "AWSLocation",
                "Description",
                "Location",
                "Model",
                "SerialNumber",
                SITE_ID,
                "Type",
                "Vendor",
            ],
            Self::Link => &["Bandwidth", "Description", "Provider", "Type"],
            Self::Connection => &["ConnectedLinkId", "Description", LINK_ID],
            Self::LinkAssociation
            | Self::TransitGatewayRegistration
            | Self::CustomerGatewayAssociation => &[],
        }
    }

    /// The operation that RECONFIGURES one that exists, for a type that service publishes one
    /// of.
    fn update_operation(self) -> Option<&'static str> {
        match self {
            Self::GlobalNetwork => Some("UpdateGlobalNetwork"),
            Self::Site => Some("UpdateSite"),
            Self::Device => Some("UpdateDevice"),
            Self::Link => Some("UpdateLink"),
            Self::Connection => Some("UpdateConnection"),
            Self::LinkAssociation
            | Self::TransitGatewayRegistration
            | Self::CustomerGatewayAssociation => None,
        }
    }

    /// The operation that takes one away.
    fn delete_operation(self) -> &'static str {
        match self {
            Self::GlobalNetwork => "DeleteGlobalNetwork",
            Self::Site => "DeleteSite",
            Self::Device => "DeleteDevice",
            Self::Link => "DeleteLink",
            Self::Connection => "DeleteConnection",
            Self::LinkAssociation => "DisassociateLink",
            Self::TransitGatewayRegistration => "DeregisterTransitGateway",
            Self::CustomerGatewayAssociation => "DisassociateCustomerGateway",
        }
    }

    /// The operation that READS one back, and the member of its answer carrying the LIST it
    /// reports: every read of this service is a paginated listing rather than a single get.
    fn read(self) -> (&'static str, &'static str) {
        match self {
            Self::GlobalNetwork => ("DescribeGlobalNetworks", "GlobalNetworks"),
            Self::Site => ("GetSites", "Sites"),
            Self::Device => ("GetDevices", "Devices"),
            Self::Link => ("GetLinks", "Links"),
            Self::Connection => ("GetConnections", "Connections"),
            Self::LinkAssociation => ("GetLinkAssociations", "LinkAssociations"),
            Self::TransitGatewayRegistration => (
                "GetTransitGatewayRegistrations",
                "TransitGatewayRegistrations",
            ),
            Self::CustomerGatewayAssociation => (
                "GetCustomerGatewayAssociations",
                "CustomerGatewayAssociations",
            ),
        }
    }

    /// The member of a create's answer that carries the object itself.
    fn answered_member(self) -> &'static str {
        match self {
            Self::GlobalNetwork => "GlobalNetwork",
            Self::Site => "Site",
            Self::Device => "Device",
            Self::Link => "Link",
            Self::Connection => "Connection",
            Self::LinkAssociation => "LinkAssociation",
            Self::TransitGatewayRegistration => "TransitGatewayRegistration",
            Self::CustomerGatewayAssociation => "CustomerGatewayAssociation",
        }
    }

    /// The member carrying the id that service MINTS for one, for a type it mints one for;
    /// `None` for a binding, which it mints nothing for.
    fn minted_id_member(self) -> Option<&'static str> {
        match self {
            Self::GlobalNetwork => Some(GLOBAL_NETWORK_ID),
            Self::Site => Some(SITE_ID),
            Self::Device => Some(DEVICE_ID),
            Self::Link => Some(LINK_ID),
            Self::Connection => Some(CONNECTION_ID),
            Self::LinkAssociation
            | Self::TransitGatewayRegistration
            | Self::CustomerGatewayAssociation => None,
        }
    }

    /// What `Fn::GetAtt` reads off one, as `(attribute, member)` pairs over that service's own
    /// answer: the id it minted, the ARN it built around that id, and the instant it recorded
    /// the object at — the three values of its shape that never change again
    /// (`smithy_query(query="shape",shape="GlobalNetwork,Site,Device,Link,Connection")`).
    ///
    /// The object's `State` is NOT among them: it is a status that service moves on its own
    /// clock, and an attribute set read once at create would report the status the object had
    /// then for the rest of the stack's life. A caller reads the state from that service's own
    /// read of the object, which is where it is current.
    fn published(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::GlobalNetwork => &[
                ("Arn", "GlobalNetworkArn"),
                ("CreatedAt", "CreatedAt"),
                ("Id", GLOBAL_NETWORK_ID),
            ],
            Self::Site => &[
                ("CreatedAt", "CreatedAt"),
                ("SiteArn", "SiteArn"),
                ("SiteId", SITE_ID),
            ],
            Self::Device => &[
                ("CreatedAt", "CreatedAt"),
                ("DeviceArn", "DeviceArn"),
                ("DeviceId", DEVICE_ID),
            ],
            Self::Link => &[
                ("CreatedAt", "CreatedAt"),
                ("LinkArn", "LinkArn"),
                ("LinkId", LINK_ID),
            ],
            Self::Connection => &[
                ("ConnectionArn", "ConnectionArn"),
                ("ConnectionId", CONNECTION_ID),
                ("CreatedAt", "CreatedAt"),
            ],
            // A binding publishes no attribute at all: its whole content is what its own
            // declaration states.
            Self::LinkAssociation
            | Self::TransitGatewayRegistration
            | Self::CustomerGatewayAssociation => &[],
        }
    }

    /// Whether the type publishes a `Tags` property its create takes as a `TagList` of its own.
    /// The three bindings are not taggable: that service holds no tags on one and none of those
    /// three calls takes any.
    fn takes_tags(self) -> bool {
        match self {
            Self::GlobalNetwork
            | Self::Site
            | Self::Device
            | Self::Link
            | Self::Connection => true,
            Self::LinkAssociation
            | Self::TransitGatewayRegistration
            | Self::CustomerGatewayAssociation => false,
        }
    }

    /// Every property an arm maps onto the owning API's request: the create's own members, the
    /// global network the URI carries, and the tag list where the type is taggable. A declared
    /// property outside this set is refused rather than silently dropped
    /// ([`refuse_unmapped_properties`]).
    fn mapped_properties(self) -> Vec<&'static str> {
        let mut mapped = vec![GLOBAL_NETWORK_ID];
        mapped.extend_from_slice(self.created_properties());
        if self.takes_tags() {
            mapped.push(TAGS);
        }
        mapped
    }

    /// The properties the read reports one under, for drift detection: the type's own declared
    /// members, read off that service's record of the object.
    fn reported_properties(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::GlobalNetwork => &[("Description", "Description")],
            Self::Site => &[("Description", "Description"), ("Location", "Location")],
            Self::Device => &[
                ("AWSLocation", "AWSLocation"),
                ("Description", "Description"),
                ("Location", "Location"),
                ("Model", "Model"),
                ("SerialNumber", "SerialNumber"),
                (SITE_ID, SITE_ID),
                ("Type", "Type"),
                ("Vendor", "Vendor"),
            ],
            Self::Link => &[
                ("Bandwidth", "Bandwidth"),
                ("Description", "Description"),
                ("Provider", "Provider"),
                (SITE_ID, SITE_ID),
                ("Type", "Type"),
            ],
            Self::Connection => &[
                ("ConnectedDeviceId", "ConnectedDeviceId"),
                ("ConnectedLinkId", "ConnectedLinkId"),
                ("Description", "Description"),
                (DEVICE_ID, DEVICE_ID),
                (LINK_ID, LINK_ID),
            ],
            Self::LinkAssociation => &[
                (DEVICE_ID, DEVICE_ID),
                (GLOBAL_NETWORK_ID, GLOBAL_NETWORK_ID),
                (LINK_ID, LINK_ID),
            ],
            Self::TransitGatewayRegistration => &[
                (GLOBAL_NETWORK_ID, GLOBAL_NETWORK_ID),
                (TRANSIT_GATEWAY_ARN, TRANSIT_GATEWAY_ARN),
            ],
            Self::CustomerGatewayAssociation => &[
                (CUSTOMER_GATEWAY_ARN, CUSTOMER_GATEWAY_ARN),
                (DEVICE_ID, DEVICE_ID),
                (GLOBAL_NETWORK_ID, GLOBAL_NETWORK_ID),
                (LINK_ID, LINK_ID),
            ],
        }
    }
}

/// Create the object an `AWS::NetworkManager::*` declaration states, so a client that deployed
/// the stack reads it back through that service's own read rather than finding nothing there.
///
/// The identity is the type's published primary identifier ([`Resource`]): the id that service
/// minted for a global network, that id paired with the global network for a site, device, link
/// or connection, and — for a binding, which it mints nothing for — the identity the
/// declaration itself already states, which this arm leaves in force.
pub(super) async fn create_network_manager_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, &kind.mapped_properties())?;
    let mut request = declared_request(&resource.properties, kind.created_properties());
    if kind.takes_tags() {
        let tags = tags_of(&resource.properties, propagated);
        if !tags.is_empty() {
            request.insert(TAGS.to_string(), tags_as_list(&tags, UPPER_CASED_TAG));
        }
    }
    let uri = match kind {
        Resource::GlobalNetwork => GLOBAL_NETWORKS_URI.to_string(),
        _ => collection_uri(&declared_global_network(resource)?, kind),
    };
    let answered = call_rest_json_named(
        ctx,
        NETWORKMANAGER_SIGNING_NAME,
        region,
        kind.create_operation(),
        "POST",
        &uri,
        Some(&Value::Object(request)),
    )
    .await?;
    let reported = answered
        .get(kind.answered_member())
        .ok_or_else(|| incomplete_answer(resource, kind.answered_member()))?;
    let attributes = reported_attributes(reported, kind.published());
    let Some(minted) = kind.minted_id_member() else {
        // A binding is identified by what it binds, which its own declaration states, so there
        // is no identity to replace — only the attributes above, of which it publishes none.
        return Ok(Created::attributes(attributes));
    };
    let own = reported_text(reported, minted)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| incomplete_answer(resource, minted))?;
    let physical_resource_id = match kind {
        // A global network is addressed by that id alone.
        Resource::GlobalNetwork => own,
        // Everything else inside one is addressed by the pair, so the pair is its identity —
        // read off the same answer, which reports the global network it was stored under.
        _ => {
            let global_network = reported_text(reported, GLOBAL_NETWORK_ID)
                .filter(|id| !id.is_empty())
                .ok_or_else(|| incomplete_answer(resource, GLOBAL_NETWORK_ID))?;
            template::composite_identity_pair(&global_network, &own)
        }
    };
    Ok(Created {
        physical_resource_id: Some(physical_resource_id),
        attributes,
    })
}

/// Apply a changed declaration to the object the stack created, through the type's own
/// `Update…` — the one call that reconfigures one that exists.
///
/// `None` for a BINDING: that service publishes no call that re-points one, so a changed
/// declaration of one asks for a different binding and the deployment replaces it
/// ([`super::template::replacement_properties`]), which is what a type with no update arm is
/// documented to do.
pub(super) async fn update_network_manager_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let Some(operation) = kind.update_operation() else {
        return Ok(None);
    };
    let request = declared_request(declared, kind.updated_properties());
    let answered = call_rest_json_named(
        ctx,
        NETWORKMANAGER_SIGNING_NAME,
        region,
        operation,
        "PATCH",
        &object_uri(kind, resource)?,
        Some(&Value::Object(request)),
    )
    .await?;
    let reported = answered
        .get(kind.answered_member())
        .ok_or_else(|| incomplete_answer(resource, kind.answered_member()))?;
    Ok(Some(Created::attributes(reported_attributes(
        reported,
        kind.published(),
    ))))
}

/// Delete the object a stack created, addressed by the identity that stack published for it.
///
/// An object that service no longer holds (`ResourceNotFoundException`, judged on the CODE and
/// never on a message that carries the request's own values) is already in the state the delete
/// asks for — as is one whose global network is already gone, which answers the same code. What
/// it does refuse is a delete of an object other objects still depend on, which fails the
/// resource rather than leaving the stack reporting a deletion that did not happen.
pub(super) async fn delete_network_manager_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Resource,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    match call_rest_json_named(
        ctx,
        NETWORKMANAGER_SIGNING_NAME,
        region,
        kind.delete_operation(),
        "DELETE",
        &object_uri(kind, resource)?,
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND_CODE => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The object's configuration as that service reports it, for drift detection: its own read's
/// answer, under the properties the type declares those members as
/// ([`Resource::reported_properties`]). An object it no longer holds — whether because the read
/// refuses the global network (`ResourceNotFoundException`) or because the listing reports no
/// such object — was deleted, which is what `None` reports.
pub(super) async fn describe_network_manager_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Resource,
    resource: &StoredResource,
) -> Result<Option<Value>, Refusal> {
    let (operation, listed) = kind.read();
    let answered = match call_rest_json_named(
        ctx,
        NETWORKMANAGER_SIGNING_NAME,
        region,
        operation,
        "GET",
        &read_uri(kind, resource)?,
        None,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND_CODE => return Ok(None),
        Err(refusal) => return Err(refusal),
    };
    let Some(reported) = answered
        .get(listed)
        .and_then(Value::as_array)
        .and_then(|held| held.first())
    else {
        return Ok(None);
    };
    Ok(Some(reported_as_properties(
        reported,
        kind.reported_properties(),
    )))
}

/// The members of `declared` a call takes under their own names, as that call's request: a
/// property the declaration leaves out is left out of the request too, so the omission is the
/// one that member's own documented default or that service's own validation judges.
fn declared_request(declared: &Value, members: &[&str]) -> Map<String, Value> {
    let mut request = Map::new();
    if let Some(properties) = declared.as_object() {
        for member in members {
            if let Some(value) = properties.get(*member) {
                request.insert((*member).to_string(), value.clone());
            }
        }
    }
    request
}

/// The global network a declaration states the object lives in, which every create but the
/// global network's own binds as its URI label. A declaration carrying none states no parent at
/// all, which is a refusal of this arm rather than a call to a URI with an empty segment.
fn declared_global_network(resource: &StoredResource) -> Result<String, Refusal> {
    declared_text(&resource.properties, GLOBAL_NETWORK_ID)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| Refusal {
            code: "InternalFailure".to_string(),
            message: format!(
                "a {} reached provisioning without the {GLOBAL_NETWORK_ID} its schema marks \
                 required",
                resource.resource_type
            ),
        })
}

/// The collection one of these types is bound under inside its global network.
fn collection_uri(global_network_id: &str, kind: Resource) -> String {
    format!(
        "{GLOBAL_NETWORKS_URI}/{}/{}",
        percent_encoded(global_network_id),
        kind.collection_segment()
    )
}

/// The URI that addresses ONE object, for the update and the delete: the identity the stack
/// published, taken apart into the values that service's own operation binds.
///
/// Each value is escaped as a single path segment ([`percent_encoded`]) so an ARN's own `:` and
/// `/` address one object rather than a different route, and the two bindings whose parts are
/// bound as QUERY parameters are addressed that way, which is what their own `@http` bindings
/// declare (`DisassociateLink` takes `deviceId` and `linkId` as `@httpQuery`).
fn object_uri(kind: Resource, resource: &StoredResource) -> Result<String, Refusal> {
    let identity = &resource.physical_resource_id;
    match kind {
        Resource::GlobalNetwork => Ok(format!(
            "{GLOBAL_NETWORKS_URI}/{}",
            percent_encoded(identity)
        )),
        Resource::Site | Resource::Device | Resource::Link | Resource::Connection => {
            let (global_network, own) = identity_pair(resource, identity)?;
            Ok(format!(
                "{}/{}",
                collection_uri(global_network, kind),
                percent_encoded(own)
            ))
        }
        Resource::LinkAssociation => {
            let (global_network, device, link) = identity_triple(resource, identity)?;
            Ok(format!(
                "{}?{DEVICE_ID_QUERY}={}&{LINK_ID_QUERY}={}",
                collection_uri(global_network, kind),
                percent_encoded(device),
                percent_encoded(link)
            ))
        }
        Resource::TransitGatewayRegistration | Resource::CustomerGatewayAssociation => {
            let (global_network, arn) = identity_pair(resource, identity)?;
            Ok(format!(
                "{}/{}",
                collection_uri(global_network, kind),
                percent_encoded(arn)
            ))
        }
    }
}

/// The URI that READS back ONE object: every read of this service is a listing of the
/// collection, narrowed to the object by the query parameter its own operation declares for it
/// (`GetSites$siteIds`, `GetLinkAssociations$deviceId`, and so on).
fn read_uri(kind: Resource, resource: &StoredResource) -> Result<String, Refusal> {
    let identity = &resource.physical_resource_id;
    match kind {
        Resource::GlobalNetwork => Ok(format!(
            "{GLOBAL_NETWORKS_URI}?globalNetworkIds={}",
            percent_encoded(identity)
        )),
        Resource::Site | Resource::Device | Resource::Link | Resource::Connection => {
            let (global_network, own) = identity_pair(resource, identity)?;
            let query = match kind {
                Resource::Site => "siteIds",
                Resource::Device => "deviceIds",
                Resource::Link => "linkIds",
                _ => "connectionIds",
            };
            Ok(format!(
                "{}?{query}={}",
                collection_uri(global_network, kind),
                percent_encoded(own)
            ))
        }
        Resource::LinkAssociation => object_uri(kind, resource),
        Resource::TransitGatewayRegistration => {
            let (global_network, arn) = identity_pair(resource, identity)?;
            Ok(format!(
                "{}?transitGatewayArns={}",
                collection_uri(global_network, kind),
                percent_encoded(arn)
            ))
        }
        Resource::CustomerGatewayAssociation => {
            let (global_network, arn) = identity_pair(resource, identity)?;
            Ok(format!(
                "{}?customerGatewayArns={}",
                collection_uri(global_network, kind),
                percent_encoded(arn)
            ))
        }
    }
}

/// The query parameters `DisassociateLink` and `GetLinkAssociations` name a link association's
/// two halves by, from their own `@httpQuery` bindings.
const DEVICE_ID_QUERY: &str = "deviceId";
const LINK_ID_QUERY: &str = "linkId";

/// The two halves of an identity that is a PAIR, or the refusal for a value that is not one —
/// which is no identity any call of that service could be addressed with.
fn identity_pair<'a>(
    resource: &StoredResource,
    identity: &'a str,
) -> Result<(&'a str, &'a str), Refusal> {
    template::composite_identity_pair_parts(identity)
        .ok_or_else(|| unaddressable(resource, identity))
}

/// The three parts of an identity that is a TRIPLE, the same way.
fn identity_triple<'a>(
    resource: &StoredResource,
    identity: &'a str,
) -> Result<(&'a str, &'a str, &'a str), Refusal> {
    template::composite_identity_triple_parts(identity)
        .ok_or_else(|| unaddressable(resource, identity))
}

/// The refusal for a recorded identity that is not of the form the type's own calls take, so
/// nothing is asked of that service with a value it could not resolve.
fn unaddressable(resource: &StoredResource, identity: &str) -> Refusal {
    Refusal {
        code: "InternalFailure".to_string(),
        message: format!(
            "the identity {identity:?} recorded for a {} names no object of the AWS Network \
             Manager global-network control plane",
            resource.resource_type
        ),
    }
}

/// The refusal for an answer that carries no `member`: there would be no handle a client could
/// call that service with, and nothing for the stack to publish, so this is a failed create
/// rather than a created resource.
fn incomplete_answer(resource: &StoredResource, member: &str) -> Refusal {
    Refusal {
        code: "InternalFailure".to_string(),
        message: format!(
            "the AWS Network Manager global-network control plane answered a created {} without \
             a {member}",
            resource.resource_type
        ),
    }
}
