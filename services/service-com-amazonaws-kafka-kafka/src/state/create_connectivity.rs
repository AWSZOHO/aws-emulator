// SPDX-License-Identifier: CC0-1.0

//! What a CREATE admits as the NETWORK TYPE of the cluster it brings up.
//!
//! Amazon MSK brings every new cluster up on ONE of the network types its model's
//! `NetworkType` names — the default the member documents
//! ([`DEFAULT_NETWORK_TYPE`]: "By default, a cluster uses the IPv4 network type")
//! — and a cluster reaches the other by being UPDATED to it
//! (`UpdateConnectivity`), not by asking for it at create time. A create asking
//! for anything else therefore describes a cluster this service does not bring up,
//! and MSK answers it with one fixed sentence that NAMES the member and states the
//! value a create does support, rather than with the answer it gives a body it
//! could not read at all ([`INVALID_REQUEST_BODY_MESSAGE`]), which names no
//! member.
//!
//! The rule holds for every value a create can carry — one the model's enum names
//! and one it does not — so it is stated over the value as the REQUEST spelled it
//! ([`network_type_violation`]).
//!
//! One rule for both creates (`CreateCluster` and `CreateClusterV2`'s provisioned
//! body carry the same `BrokerNodeGroupInfo$ConnectivityInfo`), so the two cannot
//! disagree about what a new cluster's network type may be. A create that names NO
//! network type asks for that same default, so it is admitted.
//!
//! Decided from the request alone, which is why it sits beside the state module
//! rather than in it.

use super::*;

/// What Amazon MSK answers a create whose `ConnectivityInfo$NetworkType` is not
/// the one it brings a cluster up on: fixed text end to end, stating the member's
/// own structure and the value a create does bring one up on, and carrying nothing
/// of the request.
pub const CREATE_NETWORK_TYPE_MESSAGE: &str = "Invalid NetworkType value in ConnectivityInfo. \
     When creating a cluster, only IPV4 is supported.";

/// The member a create names the network type in, as the wire spells it
/// (`ConnectivityInfo$NetworkType`'s `jsonName`) — what a refusal of it reports
/// as the parameter at fault.
pub const NETWORK_TYPE_MEMBER: &str = "networkType";

/// Why the `connectivity_info` a create carries cannot bring a cluster up — the
/// member at fault and the sentence stating the rule — or `None` when it can.
pub fn create_connectivity_violation(
    connectivity_info: Option<&ConnectivityInfo>,
) -> Option<(&'static str, String)> {
    network_type_violation(
        connectivity_info
            .and_then(|info| info.network_type.as_deref())
            // A create that names none asks for the member's documented default.
            .unwrap_or(DEFAULT_NETWORK_TYPE),
    )
}

/// The same rule over the network type ALONE: the member at fault and the sentence
/// stating it, or `None` when `network_type` is the one a create brings a cluster
/// up on.
///
/// Named so the rule can be applied to the value as the request SPELLED it, which
/// is the reading both creates take ahead of the model's own
/// (`crate::service::ClusterCreateEndpoint`): the model's reading reports a value
/// outside its enum as a body it could not read, and this rule is what MSK answers
/// such a value with instead.
pub fn network_type_violation(network_type: &str) -> Option<(&'static str, String)> {
    (network_type != DEFAULT_NETWORK_TYPE)
        .then(|| (NETWORK_TYPE_MEMBER, CREATE_NETWORK_TYPE_MESSAGE.to_string()))
}
