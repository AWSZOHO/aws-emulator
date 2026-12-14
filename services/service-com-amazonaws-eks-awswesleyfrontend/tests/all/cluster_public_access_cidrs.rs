// SPDX-License-Identifier: CC0-1.0

//! `VpcConfigResponse$publicAccessCidrs`: the allow-list of a cluster's PUBLIC
//! Kubernetes API server endpoint.
//!
//! The RULE under test: the member is "The CIDR blocks that are allowed access to
//! your cluster's public Kubernetes API server endpoint", so it is the allow-list OF
//! that endpoint and every cluster with a VPC configuration reports one. A request
//! that names the blocks itself is reported back with exactly those blocks; a request
//! that names none gets the documented default ("The default value is `0.0.0.0/0` and
//! additionally `::/0` for dual-stack `IPv6` clusters") when its public endpoint is
//! enabled — which it is by default — and an allow-list with NO entries when that
//! endpoint is disabled, because a cluster reachable on no public endpoint is one
//! that lets no block through it.
//!
//! The table's rows differ along everything the rule generalises over: whether the
//! request names the blocks, how the two endpoint-access switches stand, and the IP
//! family the cluster runs (which decides how many blocks the default has). Each row
//! is read through all three operations that answer with the cluster — the create's
//! own answer, `DescribeCluster` while the cluster is still `CREATING`,
//! `DescribeCluster` once the clock owes it `ACTIVE`, and the answer `DeleteCluster`
//! gives — because the allow-list is a property of the stored cluster rather than of
//! the call that reports it.
//!
//! The wire harness is the crate's own (`wire.rs`) and the per-operation helpers are
//! the ones `cluster_lifecycle` owns; nothing is re-implemented here.

use crate::cluster_lifecycle::{create, delete, describe, describe_when_active};
use crate::wire::emulator;

/// A `CreateCluster` body for `name` whose `resourcesVpcConfig` is `vpc_config` with
/// the two subnets every suite in this crate creates clusters in.
fn request(name: &str, vpc_config: serde_json::Value, ip_family: Option<&str>) -> serde_json::Value {
    let mut vpc_config = vpc_config;
    vpc_config["subnetIds"] = serde_json::json!(["subnet-aaaa1111", "subnet-bbbb2222"]);
    let mut body = serde_json::json!({
        "name": name,
        "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
        "resourcesVpcConfig": vpc_config,
    });
    if let Some(ip_family) = ip_family {
        body["kubernetesNetworkConfig"] = serde_json::json!({ "ipFamily": ip_family });
    }
    body
}

/// The allow-list an answer's cluster reports, `None` when it reports no member at
/// all — which is not the same as the empty allow-list the rule asks for.
fn reported(cluster: &serde_json::Value) -> Option<&serde_json::Value> {
    cluster["resourcesVpcConfig"]
        .get("publicAccessCidrs")
        .filter(|value| !value.is_null())
}

#[tokio::test]
async fn the_public_access_allow_list_is_reported_only_for_a_public_endpoint() {
    let router = emulator();

    // (case, the create request, the allow-list every answer must report)
    let cases: Vec<(&str, serde_json::Value, serde_json::Value)> = vec![
        (
            "neither endpoint switch named, so public access is on by default",
            request("pac-default", serde_json::json!({}), None),
            serde_json::json!(["0.0.0.0/0"]),
        ),
        (
            "the public endpoint explicitly enabled, no blocks named",
            request(
                "pac-public-on",
                serde_json::json!({
                    "endpointPublicAccess": true,
                    "endpointPrivateAccess": true,
                }),
                None,
            ),
            serde_json::json!(["0.0.0.0/0"]),
        ),
        (
            "the public endpoint disabled, no blocks named",
            request(
                "pac-private-only",
                serde_json::json!({
                    "endpointPublicAccess": false,
                    "endpointPrivateAccess": true,
                }),
                None,
            ),
            serde_json::json!([]),
        ),
        (
            "the public endpoint disabled with blocks named anyway",
            request(
                "pac-private-with-blocks",
                serde_json::json!({
                    "endpointPublicAccess": false,
                    "endpointPrivateAccess": true,
                    "publicAccessCidrs": ["10.0.0.0/8", "192.168.0.0/16"],
                }),
                None,
            ),
            serde_json::json!(["10.0.0.0/8", "192.168.0.0/16"]),
        ),
        (
            "one block named on a public endpoint, which replaces the default",
            request(
                "pac-public-with-block",
                serde_json::json!({ "publicAccessCidrs": ["203.0.113.0/24"] }),
                None,
            ),
            serde_json::json!(["203.0.113.0/24"]),
        ),
        (
            "an ipv6 cluster on a public endpoint, whose default is dual-stack",
            request("pac-ipv6-public", serde_json::json!({}), Some("ipv6")),
            serde_json::json!(["0.0.0.0/0", "::/0"]),
        ),
        (
            "an ipv6 cluster whose public endpoint is disabled",
            request(
                "pac-ipv6-private",
                serde_json::json!({
                    "endpointPublicAccess": false,
                    "endpointPrivateAccess": true,
                }),
                Some("ipv6"),
            ),
            serde_json::json!([]),
        ),
    ];

    for (case, body, expected) in &cases {
        let name = body["name"].as_str().expect("the case names its cluster");

        let created = create(&router, body).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateCluster, got {created:?}"
        );

        // While the cluster is still CREATING, once the clock owes it ACTIVE, and in
        // the answer the deletion gives: the allow-list is the stored cluster's.
        let creating = describe(&router, name).await;
        assert_eq!(
            creating.status, 200,
            "case {case:?}: expected 200 from DescribeCluster, got {creating:?}"
        );
        let active = describe_when_active(&router, name).await;
        let deleted = delete(&router, name).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected 200 from DeleteCluster, got {deleted:?}"
        );

        for (answered_by, answer) in [
            ("CreateCluster", &created),
            ("DescribeCluster while CREATING", &creating),
            ("DescribeCluster once ACTIVE", &active),
            ("DeleteCluster", &deleted),
        ] {
            let actual = reported(answer.cluster());
            assert_eq!(
                actual,
                Some(expected),
                "case {case:?} answered by {answered_by}: expected publicAccessCidrs \
                 {expected:?}, got {actual:?} on {:?}",
                answer.cluster()["resourcesVpcConfig"]
            );
            // The member it sits beside is reported either way, so a missing
            // allow-list is not a missing VPC configuration.
            let public_access = &answer.cluster()["resourcesVpcConfig"]["endpointPublicAccess"];
            assert!(
                public_access.is_boolean(),
                "case {case:?} answered by {answered_by}: expected endpointPublicAccess \
                 beside the allow-list, got {public_access:?}"
            );
        }
    }
}
