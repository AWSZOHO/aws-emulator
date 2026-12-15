// SPDX-License-Identifier: CC0-1.0

//! The broker-group configuration a CREATE registers: the submitted
//! `BrokerNodeGroupInfo` with every member the service decides for itself filled in.
//!
//! A create submits a partial description of the broker group and the service
//! completes it: `BrokerNodeGroupInfo$BrokerAZDistribution` is "an optional
//! parameter. If you don't specify it, Amazon MSK gives it the value DEFAULT"
//! (`smithy_query(query="shape", shape="com.amazonaws.kafka#BrokerAZDistribution")`,
//! whose enum names that one value), and the broker ACCESS configuration
//! (`BrokerNodeGroupInfo$ConnectivityInfo`) is brought up with public access off,
//! every multi-VPC client-authentication scheme off and the network type the member
//! documents as the default ("By default, a cluster uses the IPv4 network type",
//! `ConnectivityInfo$NetworkType`). So a cluster created without those members runs
//! with those settings, and every reader of the record reports them rather than
//! leaving a client to guess which defaults the service applied.
//!
//! Resolved ONCE, at the create, into the stored record — the rule
//! [`super::resolve_encryption_info`] follows for the encryption a create does not
//! fully state — so the `ClusterInfo` view (`DescribeCluster`, `ListClusters`), the
//! `Cluster` view (`DescribeClusterV2`, `ListClustersV2`) and every behaviour derived
//! from the broker group read one resolved configuration and cannot disagree about
//! what the cluster runs.
//!
//! Its own file because this is the create's RESOLUTION of a submitted shape, a
//! function of that shape alone, rather than part of the cluster registry.

use super::*;
use crate::ops::types::{
    PublicAccess, VpcConnectivity, VpcConnectivityClientAuthentication, VpcConnectivityIam,
    VpcConnectivitySasl, VpcConnectivityScram, VpcConnectivityTls,
};

/// The distribution of broker nodes across Availability Zones Amazon MSK gives a
/// create that names none — the one value `BrokerAZDistribution` admits.
pub const DEFAULT_BROKER_AZ_DISTRIBUTION: &str = "DEFAULT";

/// The `PublicAccess$Type` a cluster is brought up with: "The value DISABLED
/// indicates that public access is turned off" (`PublicAccess$Type`), which is the
/// access a create that asks for none gets.
pub const PUBLIC_ACCESS_DISABLED: &str = "DISABLED";

/// The submitted broker-group configuration with every default resolved, so the
/// stored record describes the broker group the cluster actually runs.
pub fn resolve_broker_node_group_info(submitted: BrokerNodeGroupInfo) -> BrokerNodeGroupInfo {
    let BrokerNodeGroupInfo {
        broker_az_distribution,
        client_subnets,
        instance_type,
        security_groups,
        storage_info,
        connectivity_info,
        zone_ids,
    } = submitted;
    BrokerNodeGroupInfo {
        broker_az_distribution: Some(
            broker_az_distribution.unwrap_or_else(|| DEFAULT_BROKER_AZ_DISTRIBUTION.to_string()),
        ),
        client_subnets,
        instance_type,
        security_groups,
        storage_info,
        connectivity_info: Some(resolve_connectivity_info(connectivity_info)),
        zone_ids,
    }
}

/// The submitted broker ACCESS configuration with every default resolved: public
/// access off, each multi-VPC client-authentication scheme off, and the documented
/// default network type.
///
/// Each member the request states is kept as submitted; only the ones it leaves out
/// are filled in, which is what makes a read of the cluster report the access
/// configuration it was created with ON TOP of the service's own defaults.
pub fn resolve_connectivity_info(submitted: Option<ConnectivityInfo>) -> ConnectivityInfo {
    let submitted = submitted.unwrap_or_default();
    let authentication = submitted
        .vpc_connectivity
        .unwrap_or_default()
        .client_authentication
        .unwrap_or_default();
    let sasl = authentication.sasl.unwrap_or_default();
    ConnectivityInfo {
        public_access: Some(PublicAccess {
            r#type: Some(
                submitted
                    .public_access
                    .and_then(|access| access.r#type)
                    .unwrap_or_else(|| PUBLIC_ACCESS_DISABLED.to_string()),
            ),
        }),
        vpc_connectivity: Some(VpcConnectivity {
            client_authentication: Some(VpcConnectivityClientAuthentication {
                sasl: Some(VpcConnectivitySasl {
                    scram: Some(VpcConnectivityScram {
                        enabled: Some(
                            sasl.scram
                                .and_then(|scram| scram.enabled)
                                .unwrap_or_default(),
                        ),
                    }),
                    iam: Some(VpcConnectivityIam {
                        enabled: Some(sasl.iam.and_then(|iam| iam.enabled).unwrap_or_default()),
                    }),
                }),
                tls: Some(VpcConnectivityTls {
                    enabled: Some(
                        authentication
                            .tls
                            .and_then(|tls| tls.enabled)
                            .unwrap_or_default(),
                    ),
                }),
            }),
        }),
        network_type: Some(
            submitted
                .network_type
                .unwrap_or_else(|| DEFAULT_NETWORK_TYPE.to_string()),
        ),
    }
}
