// SPDX-License-Identifier: CC0-1.0

//! The broker-group configuration a created cluster REPORTS, driven end to end over
//! the same `MultiServiceRouter` the emulator serves from, through the shared
//! harness in `tests/all/kafka_harness.rs`.
//!
//! RULE under test: a create submits a partial broker group and Amazon MSK completes
//! it, so every reader of the cluster reports the members the service decides for
//! itself rather than leaving them absent — `BrokerAZDistribution` at the one value
//! its enum admits ("This is an optional parameter. If you don't specify it, Amazon
//! MSK gives it the value DEFAULT"), and `ConnectivityInfo` with public access off
//! ("The value DISABLED indicates that public access is turned off",
//! `PublicAccess$Type`), every multi-VPC client-authentication scheme off, and the
//! network type the member documents as the default ("By default, a cluster uses the
//! IPv4 network type", `ConnectivityInfo$NetworkType`). A member the request DOES
//! state is reported as submitted.
//!
//! The rows differ along what the rule generalises over: which of those members the
//! create states (none, the AZ distribution, public access, one multi-VPC scheme,
//! every multi-VPC scheme, the network type) and which reader answers — the
//! `ClusterInfo` view (`DescribeCluster`) and the `Cluster` view
//! (`DescribeClusterV2`), which must agree.
//!
//! The expected values are written out here rather than read from the service's own
//! constants, so an assertion cannot agree with a constant that is wrong.

use serde_json::{json, Value};

use crate::kafka_harness::{ClusterRequest, Emulator};

/// The distribution of broker nodes across Availability Zones a cluster reports when
/// the create names none — the one value `BrokerAZDistribution` admits.
const DEFAULT_AZ_DISTRIBUTION: &str = "DEFAULT";

/// The broker access configuration a cluster reports when the create states none of
/// it: public access off, each multi-VPC client-authentication scheme off, and the
/// documented default network type.
fn default_connectivity() -> Value {
    json!({
        "publicAccess": { "type": "DISABLED" },
        "vpcConnectivity": {
            "clientAuthentication": {
                "tls": { "enabled": false },
                "sasl": {
                    "scram": { "enabled": false },
                    "iam": { "enabled": false },
                },
            },
        },
        "networkType": "IPV4",
    })
}

/// The same block with the public access a row asks for.
fn connectivity_with_public_access(access: &str) -> Value {
    let mut expected = default_connectivity();
    expected["publicAccess"] = json!({ "type": access });
    expected
}

/// The same block with the multi-VPC schemes a row turns on.
fn connectivity_with_vpc_schemes(tls: bool, scram: bool, iam: bool) -> Value {
    let mut expected = default_connectivity();
    expected["vpcConnectivity"] = json!({
        "clientAuthentication": {
            "tls": { "enabled": tls },
            "sasl": {
                "scram": { "enabled": scram },
                "iam": { "enabled": iam },
            },
        },
    });
    expected
}

/// One row: the create to submit and the broker access configuration both readers
/// must report for the cluster it brings up.
struct GroupRow {
    case: &'static str,
    request: ClusterRequest,
    expected_connectivity: Value,
}

/// RULE: both cluster readers report the resolved broker group.
#[tokio::test]
async fn a_created_cluster_reports_its_resolved_broker_group() {
    let emulator = Emulator::new();
    let rows = vec![
        GroupRow {
            case: "a create that states none of them",
            request: ClusterRequest::named("bng-minimal"),
            expected_connectivity: default_connectivity(),
        },
        GroupRow {
            case: "a create that turns public access on",
            request: ClusterRequest {
                public_access: Some("SERVICE_PROVIDED_EIPS"),
                ..ClusterRequest::named("bng-public")
            },
            expected_connectivity: connectivity_with_public_access("SERVICE_PROVIDED_EIPS"),
        },
        GroupRow {
            case: "a create that turns public access off itself",
            request: ClusterRequest {
                public_access: Some("DISABLED"),
                ..ClusterRequest::named("bng-private")
            },
            expected_connectivity: default_connectivity(),
        },
        GroupRow {
            case: "a create that turns ONE multi-VPC scheme on",
            request: ClusterRequest {
                sasl_iam: Some(true),
                vpc_iam: Some(true),
                ..ClusterRequest::named("bng-vpc-iam")
            },
            expected_connectivity: connectivity_with_vpc_schemes(false, false, true),
        },
        GroupRow {
            case: "a create that turns every multi-VPC scheme on",
            request: ClusterRequest::vpc_connection_target("bng-vpc-all"),
            expected_connectivity: connectivity_with_vpc_schemes(true, true, true),
        },
        GroupRow {
            case: "a create that states the default network type itself",
            request: ClusterRequest {
                network_type: Some("IPV4"),
                ..ClusterRequest::named("bng-ipv4")
            },
            expected_connectivity: default_connectivity(),
        },
    ];

    for row in &rows {
        let arn = emulator.create_ok(&row.request).await;

        // The `ClusterInfo` view, which carries the broker group inline.
        let v1 = emulator.describe(&arn).await;
        assert_eq!(
            v1.status, 200,
            "case {}: expected DescribeCluster to return 200, got {} {}",
            row.case, v1.status, v1.body
        );
        let v1_group = v1.at("/clusterInfo/brokerNodeGroupInfo").clone();

        // The `Cluster` view, which carries it under the provisioned detail.
        let v2 = emulator.describe_v2(&arn).await;
        assert_eq!(
            v2.status, 200,
            "case {}: expected DescribeClusterV2 to return 200, got {} {}",
            row.case, v2.status, v2.body
        );
        let v2_group = v2
            .at("/clusterInfo/provisioned/brokerNodeGroupInfo")
            .clone();

        assert_eq!(
            v1_group, v2_group,
            "case {}: the two readers disagree about the broker group: {v1_group} vs {v2_group}",
            row.case
        );
        for (reader, group) in [("DescribeCluster", &v1_group), ("DescribeClusterV2", &v2_group)] {
            assert_eq!(
                group.get("brokerAZDistribution").and_then(Value::as_str),
                Some(DEFAULT_AZ_DISTRIBUTION),
                "case {}: expected {reader} to report brokerAZDistribution \
                 {DEFAULT_AZ_DISTRIBUTION:?}, got {group}",
                row.case
            );
            assert_eq!(
                group.get("connectivityInfo"),
                Some(&row.expected_connectivity),
                "case {}: expected {reader} to report connectivityInfo {}, got {group}",
                row.case,
                row.expected_connectivity
            );
            // What the request DID state is still reported as submitted.
            assert_eq!(
                group.get("instanceType").and_then(Value::as_str),
                Some(row.request.instance_type),
                "case {}: expected {reader} to report the submitted instanceType, got {group}",
                row.case
            );
        }

        // And the listing reports the same cluster the readers do.
        let listed = emulator.list_v2("").await;
        assert_eq!(
            listed.status, 200,
            "case {}: expected ListClustersV2 to return 200, got {} {}",
            row.case, listed.status, listed.body
        );
        let listed_group = listed
            .at("/clusterInfoList")
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .find(|cluster| cluster.pointer("/clusterArn").and_then(Value::as_str) == Some(&arn))
            .and_then(|cluster| cluster.pointer("/provisioned/brokerNodeGroupInfo"))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            listed_group, v2_group,
            "case {}: the listing and the reader disagree about the broker group: {listed_group} \
             vs {v2_group}",
            row.case
        );
    }
}

/// RULE: a create that states the AZ distribution itself is reported with exactly
/// that value — the resolution fills a member in, it does not overwrite one.
#[tokio::test]
async fn a_stated_az_distribution_is_reported_as_submitted() {
    let emulator = Emulator::new();
    let case = "a create that states brokerAZDistribution itself";
    let mut body = ClusterRequest::named("bng-stated-az").to_json();
    body["brokerNodeGroupInfo"]["brokerAZDistribution"] = json!(DEFAULT_AZ_DISTRIBUTION);

    let created = emulator.call("POST", "/v1/clusters", Some(body)).await;
    assert_eq!(
        created.status, 200,
        "case {case}: expected CreateCluster to return 200, got {} {}",
        created.status, created.body
    );
    let arn = created
        .at("/clusterArn")
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: CreateCluster returned no clusterArn"))
        .to_string();

    let described = emulator.describe(&arn).await;
    assert_eq!(
        described
            .at("/clusterInfo/brokerNodeGroupInfo/brokerAZDistribution")
            .as_str(),
        Some(DEFAULT_AZ_DISTRIBUTION),
        "case {case}: expected the submitted brokerAZDistribution back, got {}",
        described.body
    );
    assert_eq!(
        described
            .at("/clusterInfo/brokerNodeGroupInfo/connectivityInfo")
            .clone(),
        default_connectivity(),
        "case {case}: expected the resolved connectivityInfo beside it, got {}",
        described.body
    );
}
