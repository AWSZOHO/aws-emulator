// SPDX-License-Identifier: CC0-1.0

//! The five AWS Network Manager OBJECT rows of [`super`]'s table: the global network an
//! `AWS::NetworkManager::GlobalNetwork` declares and the site, device, link and connection
//! declared inside one. Carried in a file of their own so that family's rows live together and
//! the table stays inside the line bound this project holds a file to.
//!
//! Each of the five is identified by an id that service MINTS — a declaration carries none, and
//! no naming rule could produce one — so the values here are STAND-INS of the forms its own
//! model fixes, which `super::super::provisioning` re-points at what the create really answered
//! ([`crate::state::provisioner::network_manager`]).
//!
//! What `Ref` returns differs between the global network and the four objects in it, because
//! their primary identifiers do: a global network is identified by its id alone, while every
//! object inside one is identified by that global network TOGETHER WITH its own minted id —
//! every operation of that service about one binds the `GlobalNetworkId` as its URI label — so
//! the identity of one is that pair joined ([`composite_identity_pair`]). The global network
//! half of that pair is the one the declaration itself states, resolved through the template's
//! intrinsics like any other declared value ([`declared_or`]).
//!
//! The three BINDINGS of that service have no row here: each is identified by exactly what its
//! own declaration states, which [`super::super::composite_identity`] already builds, and each
//! publishes no `Fn::GetAtt` attribute at all.

use super::*;

/// How many hexadecimal characters the id AWS Network Manager mints carries after its
/// `<kind>-` prefix, from the form that service's own published ids take
/// (`global-network-01231231231231231`, `device-07f6fd08867abc123`).
const ID_HEX_DIGITS: usize = 17;

/// That service's ARN namespace, and the EMPTY Region segment its ARNs carry: a global network
/// and the objects inside one are account-wide rather than regional, which is the form
/// `GlobalNetworkArn`, `SiteArn`, `DeviceArn`, `LinkArn` and `ConnectionArn` all take.
const ARN_NAMESPACE: &str = "networkmanager";
const ARN_REGION: &str = "";

/// The resource segment each kind's own id and ARN carry, which is the type's name in the
/// hyphenated lower case that service spells a resource path in.
const GLOBAL_NETWORK_SEGMENT: &str = "global-network";
const SITE_SEGMENT: &str = "site";
const DEVICE_SEGMENT: &str = "device";
const LINK_SEGMENT: &str = "link";
const CONNECTION_SEGMENT: &str = "connection";

/// What `Ref` returns for one of the five objects, and what `Fn::GetAtt` reads off it.
///
/// A global network publishes its `Id` and its `Arn`; each object inside one publishes the
/// `<Kind>Id` that service minted and the `<Kind>Arn` built around the global network and that
/// id. The instant that service recorded the object at is NOT stood in for: it is its own
/// clock's, so it is published only once that service has answered with it.
pub(super) fn row(
    resource_type: &str,
    name: &str,
    properties: &Value,
    scope: &Scope<'_>,
    budget: &mut Budget,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    if resource_type == networkmanager::NETWORKMANAGER_GLOBAL_NETWORK {
        let id = generated_service_id(GLOBAL_NETWORK_SEGMENT, name, ID_HEX_DIGITS);
        attributes.insert(
            "Arn".to_string(),
            ::emulator_server::emulator_arn(
                ARN_NAMESPACE,
                ARN_REGION,
                &format!("{GLOBAL_NETWORK_SEGMENT}/{id}"),
            ),
        );
        attributes.insert("Id".to_string(), id.clone());
        return (id, attributes);
    }
    let (segment, kind) = match resource_type {
        networkmanager::NETWORKMANAGER_SITE => (SITE_SEGMENT, "Site"),
        networkmanager::NETWORKMANAGER_DEVICE => (DEVICE_SEGMENT, "Device"),
        networkmanager::NETWORKMANAGER_LINK => (LINK_SEGMENT, "Link"),
        _ => (CONNECTION_SEGMENT, "Connection"),
    };
    let global_network = declared_or(
        properties,
        networkmanager::GLOBAL_NETWORK_ID,
        name,
        scope,
        budget,
    );
    let id = generated_service_id(segment, name, ID_HEX_DIGITS);
    attributes.insert(
        format!("{kind}Arn"),
        ::emulator_server::emulator_arn(
            ARN_NAMESPACE,
            ARN_REGION,
            &format!("{segment}/{global_network}/{id}"),
        ),
    );
    attributes.insert(format!("{kind}Id"), id.clone());
    (composite_identity_pair(&global_network, &id), attributes)
}
