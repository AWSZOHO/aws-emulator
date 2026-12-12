// SPDX-License-Identifier: CC0-1.0

//! The NESTED configurations of an `AWS::EKS::Cluster` declaration, each mapped onto the
//! `CreateCluster` member Amazon EKS takes it under.
//!
//! One concern of [`super::compute_and_developer_tools`]'s Amazon EKS arms, split out because
//! these properties are structures whose own members are structures: the compute, block
//! storage and load balancing capabilities a cluster runs EKS Auto Mode with, the hybrid
//! remote node and pod networks, and the Outpost a local control plane is placed on. The flat
//! configurations of the type — the VPC configuration, the access configuration, the upgrade
//! policy and the zonal shift switch — are one `(property, member)` table each and stay
//! beside the create itself.
//!
//! Each function answers the value `CreateCluster` takes for ONE property, and `None` for a
//! declaration that does not state that property at all, so nothing is sent for a
//! configuration the template is silent about. Every value travels as the template wrote it:
//! which combinations of these capabilities a cluster may have is Amazon EKS's to decide, and
//! that service's own refusal is what a declaration it cannot satisfy earns.

use super::*;

/// The members of the type's `ComputeConfig` property as `CreateCluster`'s `computeConfig` (a
/// `ComputeConfigRequest`) takes them: the capability switch, the node pools the cluster's
/// compute comes from and the role the instances of those pools run as
/// (`smithy_query(query="shape",shape="ComputeConfigRequest")` on that service's model).
pub(crate) const EKS_COMPUTE_CONFIG_MEMBERS: &[(&str, &str)] = &[
    ("Enabled", "enabled"),
    ("NodePools", "nodePools"),
    ("NodeRoleArn", "nodeRoleArn"),
];

/// The property the type states the block storage capability under, inside its
/// `StorageConfig`, and the members `CreateCluster`'s `storageConfig.blockStorage` (a
/// `BlockStorage`) takes (`smithy_query(query="shape",shape="StorageConfigRequest,\
/// BlockStorage")`).
pub(crate) const EKS_BLOCK_STORAGE_PROPERTY: &str = "BlockStorage";
pub(crate) const EKS_BLOCK_STORAGE_MEMBERS: &[(&str, &str)] = &[("Enabled", "enabled")];

/// The property the type states the load balancing capability under, inside its
/// `KubernetesNetworkConfig`, and the members
/// `CreateCluster`'s `kubernetesNetworkConfig.elasticLoadBalancing` (an
/// `ElasticLoadBalancing`) takes
/// (`smithy_query(query="shape",shape="KubernetesNetworkConfigRequest,ElasticLoadBalancing")`).
pub(crate) const EKS_ELASTIC_LOAD_BALANCING_PROPERTY: &str = "ElasticLoadBalancing";
pub(crate) const EKS_ELASTIC_LOAD_BALANCING_MEMBERS: &[(&str, &str)] = &[("Enabled", "enabled")];

/// The two lists of the type's `RemoteNetworkConfig` property as `CreateCluster`'s
/// `remoteNetworkConfig` (a `RemoteNetworkConfigRequest`) takes them, each a list whose every
/// entry carries the CIDR blocks of one network
/// (`smithy_query(query="shape",shape="RemoteNetworkConfigRequest,RemoteNodeNetwork,\
/// RemotePodNetwork")`).
pub(crate) const EKS_REMOTE_NETWORK_LISTS: &[(&str, &str)] = &[
    ("RemoteNodeNetworks", "remoteNodeNetworks"),
    ("RemotePodNetworks", "remotePodNetworks"),
];

/// The members of one entry of either remote network list: the CIDR blocks that network
/// holds.
pub(crate) const EKS_REMOTE_NETWORK_ENTRY_MEMBERS: &[(&str, &str)] = &[("Cidrs", "cidrs")];

/// The scalar members of the type's `OutpostConfig` property as `CreateCluster`'s
/// `outpostConfig` (an `OutpostConfigRequest`) takes them: the Outpost the local cluster runs
/// on and the instance type its control plane instances are
/// (`smithy_query(query="shape",shape="OutpostConfigRequest")`).
pub(crate) const EKS_OUTPOST_CONFIG_MEMBERS: &[(&str, &str)] = &[
    ("ControlPlaneInstanceType", "controlPlaneInstanceType"),
    ("OutpostArns", "outpostArns"),
];

/// The property an `OutpostConfig` states the placement of its control plane instances under,
/// and the member that create takes it as (a `ControlPlanePlacementRequest`, whose one
/// property the type publishes is the placement group's name).
pub(crate) const EKS_CONTROL_PLANE_PLACEMENT_PROPERTY: &str = "ControlPlanePlacement";
pub(crate) const EKS_CONTROL_PLANE_PLACEMENT_MEMBERS: &[(&str, &str)] = &[("GroupName", "groupName")];

/// The `kubernetesNetworkConfig` `CreateCluster` takes for a declaration's own
/// `KubernetesNetworkConfig`, and `None` for a declaration that does not state it.
///
/// The address family and the service CIDR are scalars of the property
/// ([`EKS_NETWORK_CONFIG_MEMBERS`]); `ElasticLoadBalancing` is a structure of its own — "the
/// load balancing capability on your EKS Auto Mode cluster" — so it travels nested under the
/// member that request carries it in, beside them.
pub(crate) fn eks_kubernetes_network_config(properties: &Map<String, Value>) -> Option<Value> {
    let declared = properties.get("KubernetesNetworkConfig")?;
    let mut mapped = mapped_members(declared, EKS_NETWORK_CONFIG_MEMBERS);
    if let (Some(load_balancing), Value::Object(members)) = (
        declared.get(EKS_ELASTIC_LOAD_BALANCING_PROPERTY),
        &mut mapped,
    ) {
        members.insert(
            "elasticLoadBalancing".to_string(),
            mapped_members(load_balancing, EKS_ELASTIC_LOAD_BALANCING_MEMBERS),
        );
    }
    Some(mapped)
}

/// The `computeConfig` `CreateCluster` takes for a declaration's own `ComputeConfig`, and
/// `None` for a declaration that does not state it.
pub(crate) fn eks_compute_config(properties: &Map<String, Value>) -> Option<Value> {
    Some(mapped_members(
        properties.get("ComputeConfig")?,
        EKS_COMPUTE_CONFIG_MEMBERS,
    ))
}

/// The `storageConfig` `CreateCluster` takes for a declaration's own `StorageConfig`, and
/// `None` for a declaration that does not state it.
///
/// Its one property is the block storage capability, a structure of its own, so the mapping
/// is one member deep.
pub(crate) fn eks_storage_config(properties: &Map<String, Value>) -> Option<Value> {
    let declared = properties.get("StorageConfig")?;
    let mut mapped = Map::new();
    if let Some(block_storage) = declared.get(EKS_BLOCK_STORAGE_PROPERTY) {
        mapped.insert(
            "blockStorage".to_string(),
            mapped_members(block_storage, EKS_BLOCK_STORAGE_MEMBERS),
        );
    }
    Some(Value::Object(mapped))
}

/// The `remoteNetworkConfig` `CreateCluster` takes for a declaration's own
/// `RemoteNetworkConfig`, and `None` for a declaration that does not state it.
///
/// Both of its properties are LISTS of networks, each entry carrying the CIDR blocks of one,
/// so every entry is mapped the same way its own members are.
pub(crate) fn eks_remote_network_config(properties: &Map<String, Value>) -> Option<Value> {
    let declared = properties.get("RemoteNetworkConfig")?;
    let mut mapped = Map::new();
    for (property, member) in EKS_REMOTE_NETWORK_LISTS {
        let Some(entries) = declared.get(*property).and_then(Value::as_array) else {
            continue;
        };
        let networks: Vec<Value> = entries
            .iter()
            .map(|entry| mapped_members(entry, EKS_REMOTE_NETWORK_ENTRY_MEMBERS))
            .collect();
        mapped.insert((*member).to_string(), Value::Array(networks));
    }
    Some(Value::Object(mapped))
}

/// The `outpostConfig` `CreateCluster` takes for a declaration's own `OutpostConfig`, and
/// `None` for a declaration that does not state it.
pub(crate) fn eks_outpost_config(properties: &Map<String, Value>) -> Option<Value> {
    let declared = properties.get("OutpostConfig")?;
    let mut mapped = mapped_members(declared, EKS_OUTPOST_CONFIG_MEMBERS);
    if let (Some(placement), Value::Object(members)) = (
        declared.get(EKS_CONTROL_PLANE_PLACEMENT_PROPERTY),
        &mut mapped,
    ) {
        members.insert(
            "controlPlanePlacement".to_string(),
            mapped_members(placement, EKS_CONTROL_PLANE_PLACEMENT_MEMBERS),
        );
    }
    Some(mapped)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every property each table names is one the resource type publishes, spelled in upper
    /// camel case, and every member one the Amazon EKS model spells in lower camel case — so
    /// a declaration's value reaches the request under the name that service reads it from.
    #[test]
    fn every_mapped_pair_spells_a_property_and_a_member() {
        for (case, pairs) in [
            ("ComputeConfig", EKS_COMPUTE_CONFIG_MEMBERS),
            ("StorageConfig.BlockStorage", EKS_BLOCK_STORAGE_MEMBERS),
            (
                "KubernetesNetworkConfig.ElasticLoadBalancing",
                EKS_ELASTIC_LOAD_BALANCING_MEMBERS,
            ),
            ("RemoteNetworkConfig", EKS_REMOTE_NETWORK_LISTS),
            (
                "RemoteNetworkConfig entry",
                EKS_REMOTE_NETWORK_ENTRY_MEMBERS,
            ),
            ("OutpostConfig", EKS_OUTPOST_CONFIG_MEMBERS),
            (
                "OutpostConfig.ControlPlanePlacement",
                EKS_CONTROL_PLANE_PLACEMENT_MEMBERS,
            ),
        ] {
            for (property, member) in pairs {
                assert!(
                    property.starts_with(|first: char| first.is_ascii_uppercase()),
                    "case {case:?}: expected the property {property:?} in upper camel case, \
                     got {property:?}"
                );
                assert!(
                    member.starts_with(|first: char| first.is_ascii_lowercase()),
                    "case {case:?}: expected the member {member:?} in lower camel case, got \
                     {member:?}"
                );
                assert_eq!(
                    property.to_ascii_lowercase(),
                    member.to_ascii_lowercase(),
                    "case {case:?}: expected {property:?} and {member:?} to differ only in \
                     case, got {property:?} against {member:?}"
                );
            }
        }
    }

    /// A declaration that states none of these configurations sends none of them, so a
    /// cluster is created with exactly what its template asked for.
    #[test]
    fn a_declaration_that_states_nothing_maps_nothing() {
        let properties = Map::new();
        for (case, mapped) in [
            (
                "KubernetesNetworkConfig",
                eks_kubernetes_network_config(&properties),
            ),
            ("ComputeConfig", eks_compute_config(&properties)),
            ("StorageConfig", eks_storage_config(&properties)),
            ("RemoteNetworkConfig", eks_remote_network_config(&properties)),
            ("OutpostConfig", eks_outpost_config(&properties)),
        ] {
            assert!(
                mapped.is_none(),
                "case {case:?}: expected nothing sent for a property the template does not \
                 state, got {mapped:?}"
            );
        }
    }

    /// Each nested configuration reaches the request under the member Amazon EKS reads it
    /// from, with the values the declaration wrote — including an empty node pool list, which
    /// is a value the declaration STATED and not an absent member.
    #[test]
    fn each_nested_configuration_maps_onto_its_own_member() {
        let declared = serde_json::json!({
            "ComputeConfig": { "Enabled": true, "NodePools": [] },
            "StorageConfig": { "BlockStorage": { "Enabled": true } },
            "KubernetesNetworkConfig": {
                "ElasticLoadBalancing": { "Enabled": true },
                "IpFamily": "ipv4",
                "ServiceIpv4Cidr": "10.95.0.0/16",
            },
            "RemoteNetworkConfig": {
                "RemoteNodeNetworks": [{ "Cidrs": ["10.80.0.0/16"] }],
                "RemotePodNetworks": [{ "Cidrs": ["10.81.0.0/16", "10.82.0.0/16"] }],
            },
            "OutpostConfig": {
                "OutpostArns": ["arn:aws:outposts:us-east-1:000000000000:outpost/op-1"],
                "ControlPlaneInstanceType": "m5.large",
                "ControlPlanePlacement": { "GroupName": "cp-group" },
            },
        });
        let properties = declared
            .as_object()
            .cloned()
            .expect("the declaration is an object");

        for (case, mapped, expected) in [
            (
                "ComputeConfig",
                eks_compute_config(&properties),
                serde_json::json!({ "enabled": true, "nodePools": [] }),
            ),
            (
                "StorageConfig",
                eks_storage_config(&properties),
                serde_json::json!({ "blockStorage": { "enabled": true } }),
            ),
            (
                "KubernetesNetworkConfig",
                eks_kubernetes_network_config(&properties),
                serde_json::json!({
                    "ipFamily": "ipv4",
                    "serviceIpv4Cidr": "10.95.0.0/16",
                    "elasticLoadBalancing": { "enabled": true },
                }),
            ),
            (
                "RemoteNetworkConfig",
                eks_remote_network_config(&properties),
                serde_json::json!({
                    "remoteNodeNetworks": [{ "cidrs": ["10.80.0.0/16"] }],
                    "remotePodNetworks": [{ "cidrs": ["10.81.0.0/16", "10.82.0.0/16"] }],
                }),
            ),
            (
                "OutpostConfig",
                eks_outpost_config(&properties),
                serde_json::json!({
                    "outpostArns": ["arn:aws:outposts:us-east-1:000000000000:outpost/op-1"],
                    "controlPlaneInstanceType": "m5.large",
                    "controlPlanePlacement": { "groupName": "cp-group" },
                }),
            ),
        ] {
            assert_eq!(
                mapped,
                Some(expected.clone()),
                "case {case:?}: expected {expected} on the create, got {mapped:?}"
            );
        }
    }
}
