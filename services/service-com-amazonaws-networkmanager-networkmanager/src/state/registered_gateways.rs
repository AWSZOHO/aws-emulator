// SPDX-License-Identifier: CC0-1.0

//! The resources a global network reaches THROUGH a registered transit gateway, as the
//! service that owns them holds them.
//!
//! A transit gateway is not a resource of this service: it is Amazon EC2's. A client creates
//! it with `ec2:CreateTransitGateway` and then registers it with a global network
//! (`RegisterTransitGateway`), and from then on the gateway is part of that global
//! network's network-resource inventory — "Network Manager gets this information by
//! describing the resource using its Describe API call" (`smithy_query shape=NetworkResource`
//! member=Definition). So the record reported here is the one Amazon EC2 holds, read from
//! THAT service's own store ([`::service_com_amazonaws_ec2_amazonec2::state::service_state`])
//! rather than from a second copy kept beside the registration — the same way the services of
//! this tree that report another service's resource reach it.
//!
//! Nothing is cached and nothing is stored here: the registration this service holds is the
//! only record it keeps, and every read resolves it against Amazon EC2 again, so a gateway
//! that service no longer holds stops being reported at once and one whose tags changed
//! reports the tags it now carries. A registration no gateway of that store answers
//! contributes NOTHING, rather than a record this service made up for it.

use super::*;

/// One registration of this global network, as the inventory resolves it: the ARN it was
/// registered under, and the Region and gateway id that ARN names.
#[derive(Debug, Clone)]
pub struct RegisteredGateway {
    /// The ARN the registration carries, which is what the resource reports as its
    /// `RegisteredGatewayArn`.
    pub arn: String,
    /// The Region the ARN names, which is the Region the gateway sits in.
    pub region: String,
    /// The gateway id the ARN names.
    pub id: String,
}

impl ComAmazonawsNetworkmanagerNetworkmanagerState {
    /// The transit gateways registered with `global_network_id` whose registration has
    /// SETTLED as of `now`, each with the Region and id its ARN names.
    ///
    /// A registration still `PENDING` ([`TransitGatewayRegistrationRecord::state_at`]) has
    /// not taken effect yet, so the resources reached through it are not part of the
    /// inventory until it reads `AVAILABLE`: a client that polls the inventory after
    /// registering sees the gateway appear when the registration does.
    ///
    /// An ARN that names no Region, or no gateway, is left out: there is nothing to resolve
    /// it against (see [`registered_gateway_resources`]).
    pub fn registered_gateways_of(
        &self,
        global_network_id: &str,
        now: SystemTime,
    ) -> Vec<RegisteredGateway> {
        self.transit_gateway_registrations
            .values()
            .filter(|record| {
                record.global_network_id == global_network_id
                    && record.state_at(now) == STATE_AVAILABLE
            })
            .filter_map(|record| {
                let region =
                    ec2_resource_region(&record.transit_gateway_arn, TRANSIT_GATEWAY_TYPE)?;
                Some(RegisteredGateway {
                    arn: record.transit_gateway_arn.clone(),
                    region: region.to_string(),
                    id: arn_resource_id(&record.transit_gateway_arn).to_string(),
                })
            })
            .collect()
    }
}

/// The network resources the registrations `gateways` reach, as of `now`, keyed by
/// [`network_resource_key`] so they merge into the global network's inventory in the same
/// order every other resource of it is listed in.
///
/// One entry per registered gateway Amazon EC2 still holds a record for, typed
/// [`TRANSIT_GATEWAY_TYPE`]: its id and ARN as that service spells them, the account it says
/// owns it, the Region the registration's ARN names, the tags it holds for it, and
/// `Definition` the JSON of its own description of it ([`gateway_definition`]).
/// `RegisteredGatewayArn` is the ARN the registration was made under, which is what makes the
/// resource reachable through the `RegisteredGatewayArn` filter of a read.
///
/// FAIL-CLOSED: a gateway that store does not hold contributes nothing, so a gateway this
/// service cannot show to exist is never reported as a resource of the global network. This
/// writes nothing, to either store.
pub fn registered_gateway_resources<Eng: Send + Sync + 'static>(
    engine: &Eng,
    gateways: &[RegisteredGateway],
    now: SystemTime,
) -> Vec<(String, NetworkResource)> {
    if gateways.is_empty() {
        return Vec::new();
    }
    let Some(state) = ::service_com_amazonaws_ec2_amazonec2::state::service_state(engine) else {
        // At `warn`: the inventory of a global network that holds registrations cannot
        // report them when the store that owns transit gateways cannot be reached, and that
        // IS why a registered gateway is missing from the answer.
        ::tracing::warn!(
            "the store that owns transit gateways is unavailable, so the gateways registered \
             with a global network are not reported"
        );
        return Vec::new();
    };
    let held = state.lock();
    // The gateway's own clock: Amazon EC2 owes a gateway it answered `pending` the move to
    // `available`, and materialises it on its own next call, so a read taken before that call
    // reports the state that move is owed AT rather than the one the record still carries.
    let settled = ::std::time::Instant::now();
    gateways
        .iter()
        .filter_map(|registration| {
            let gateway = held.transit_gateways.get(&registration.id)?;
            let state_owed = held
                .transit_gateway_available_at
                .get(&registration.id)
                .is_some_and(|due| settled >= *due);
            Some((
                network_resource_key(TRANSIT_GATEWAY_TYPE, &registration.id),
                gateway_resource(gateway, state_owed, registration, now),
            ))
        })
        .collect()
}

/// The modelled `NetworkResource` for the registered gateway `gateway`, as of `now`.
///
/// Every member comes from the record Amazon EC2 holds or from the registration this service
/// holds: the id and ARN that service spells, the owning account it reports (a gateway may be
/// owned by another account of the organization, which is why it is not this emulator's own),
/// the Region the registration's ARN names, and the tags it holds. `CoreNetworkId` is absent:
/// a registered gateway hangs off the GLOBAL network, not off a core network.
fn gateway_resource(
    gateway: &::service_com_amazonaws_ec2_amazonec2::ops::types::TransitGateway,
    state_owed: bool,
    registration: &RegisteredGateway,
    now: SystemTime,
) -> NetworkResource {
    NetworkResource {
        registered_gateway_arn: Some(registration.arn.clone()),
        core_network_id: None,
        aws_region: Some(registration.region.clone()),
        account_id: Some(
            gateway
                .owner_id
                .clone()
                .unwrap_or_else(|| ::engine::emulator_account_id().to_string()),
        ),
        resource_type: Some(TRANSIT_GATEWAY_TYPE.to_string()),
        resource_id: Some(
            gateway
                .transit_gateway_id
                .clone()
                .unwrap_or_else(|| registration.id.clone()),
        ),
        resource_arn: Some(
            gateway
                .transit_gateway_arn
                .clone()
                .unwrap_or_else(|| registration.arn.clone()),
        ),
        definition: gateway_definition(gateway, state_owed),
        // "The time that the resource definition was retrieved"
        // (`smithy_query shape=NetworkResource`): the definition is that store's description
        // as this call read it, so the instant is this call's.
        definition_timestamp: Some(epoch_seconds(now)),
        tags: Some(gateway_tags(gateway)),
        metadata: None,
    }
}

/// The gateway's tags as the modelled `TagList` of this service carries them, in the order
/// Amazon EC2 holds them.
fn gateway_tags(
    gateway: &::service_com_amazonaws_ec2_amazonec2::ops::types::TransitGateway,
) -> Vec<Tag> {
    gateway
        .tags
        .iter()
        .flatten()
        .map(|tag| Tag {
            key: tag.key.clone(),
            value: tag.value.clone(),
        })
        .collect()
}

/// The JSON a `NetworkResource$Definition` carries for a registered transit gateway: Amazon
/// EC2's own description of it, member for member as that service names the members of a
/// transit gateway.
///
/// "Information about the resource, in JSON format. Network Manager gets this information by
/// describing the resource using its Describe API call" (`smithy_query shape=NetworkResource`
/// member=Definition), so the definition holds what that service holds about this gateway and
/// nothing this service decided: a member it leaves out is left out here too, and every key is
/// the OWNING service's member name in the lower-camel spelling that service's own wire
/// carries it under (`smithy_query shape=TransitGateway,TransitGatewayOptions`:
/// `TransitGatewayId` is `transitGatewayId`), NOT this service's PascalCase. A list member is
/// rendered as the list the gateway holds, the empty one included, because the description
/// states a gateway with no CIDR blocks as an empty set rather than as a missing member. The
/// gateway's creation time is NOT part of that description: the one instant this inventory
/// reports for a resource is `NetworkResource$DefinitionTimestamp`, the instant the definition
/// was retrieved. `state_owed` says whether the `available` move its clock owes the gateway has
/// fallen due, which is the state its own describe would report.
///
/// The members are rendered in the order Amazon EC2's model declares them, which is the order
/// its description lists them in.
fn gateway_definition(
    gateway: &::service_com_amazonaws_ec2_amazonec2::ops::types::TransitGateway,
    state_owed: bool,
) -> Option<String> {
    let mut described = ::serde_json::Map::new();
    let mut put = |key: &str, value: Option<::serde_json::Value>| {
        if let Some(value) = value {
            described.insert(key.to_string(), value);
        }
    };
    put(
        "transitGatewayId",
        gateway.transit_gateway_id.clone().map(::serde_json::Value::from),
    );
    put(
        "transitGatewayArn",
        gateway.transit_gateway_arn.clone().map(::serde_json::Value::from),
    );
    put(
        "state",
        gateway.state.clone().map(|state| {
            let reached = if state_owed
                && matches!(
                    state.as_str(),
                    ::service_com_amazonaws_ec2_amazonec2::state::TRANSIT_GATEWAY_STATE_PENDING
                        | ::service_com_amazonaws_ec2_amazonec2::state::TRANSIT_GATEWAY_STATE_MODIFYING
                ) {
                ::service_com_amazonaws_ec2_amazonec2::state::TRANSIT_GATEWAY_STATE_AVAILABLE
                    .to_string()
            } else {
                state
            };
            ::serde_json::Value::from(reached)
        }),
    );
    put("ownerId", gateway.owner_id.clone().map(::serde_json::Value::from));
    put(
        "description",
        gateway.description.clone().map(::serde_json::Value::from),
    );
    put(
        "options",
        gateway.options.as_ref().map(|options| {
            let mut stated = ::serde_json::Map::new();
            let mut state = |key: &str, value: Option<::serde_json::Value>| {
                if let Some(value) = value {
                    stated.insert(key.to_string(), value);
                }
            };
            state(
                "amazonSideAsn",
                options.amazon_side_asn.map(::serde_json::Value::from),
            );
            state(
                "transitGatewayCidrBlocks",
                Some(::serde_json::json!(
                    options.transit_gateway_cidr_blocks.clone().unwrap_or_default()
                )),
            );
            for (key, value) in [
                (
                    "autoAcceptSharedAttachments",
                    options.auto_accept_shared_attachments.clone(),
                ),
                (
                    "defaultRouteTableAssociation",
                    options.default_route_table_association.clone(),
                ),
                (
                    "associationDefaultRouteTableId",
                    options.association_default_route_table_id.clone(),
                ),
                (
                    "defaultRouteTablePropagation",
                    options.default_route_table_propagation.clone(),
                ),
                (
                    "propagationDefaultRouteTableId",
                    options.propagation_default_route_table_id.clone(),
                ),
                ("vpnEcmpSupport", options.vpn_ecmp_support.clone()),
                ("dnsSupport", options.dns_support.clone()),
                (
                    "securityGroupReferencingSupport",
                    options.security_group_referencing_support.clone(),
                ),
                ("multicastSupport", options.multicast_support.clone()),
            ] {
                state(key, value.map(::serde_json::Value::from));
            }
            state(
                "encryptionSupport",
                options.encryption_support.as_ref().map(|support| {
                    let mut reported = ::serde_json::Map::new();
                    for (key, value) in [
                        ("encryptionState", support.encryption_state.clone()),
                        ("stateMessage", support.state_message.clone()),
                    ] {
                        if let Some(value) = value {
                            reported.insert(key.to_string(), ::serde_json::Value::from(value));
                        }
                    }
                    ::serde_json::Value::Object(reported)
                }),
            );
            ::serde_json::Value::Object(stated)
        }),
    );
    let tags: Vec<::serde_json::Value> = gateway
        .tags
        .iter()
        .flatten()
        .map(|tag| {
            ::serde_json::json!({
                "key": tag.key.clone().unwrap_or_default(),
                "value": tag.value.clone().unwrap_or_default(),
            })
        })
        .collect();
    put("tags", Some(::serde_json::Value::Array(tags)));
    ::serde_json::to_string(&::serde_json::Value::Object(described)).ok()
}
