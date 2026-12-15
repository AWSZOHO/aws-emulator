// SPDX-License-Identifier: CC0-1.0

//! The `Cluster` structure this crate declares BY HAND, pinned against the model it is
//! declared from.
//!
//! `Cluster` cannot be declared through `#[smithy_macros::smithy(shape = ...)]`, because
//! the derive admits EXACTLY the model's member list and a cluster answer carries one
//! member beyond it, so the structure, its schema and its codec are written out in
//! `src/ops/types/cluster_wire.rs`. A hand-written declaration can drift from the model,
//! and a model refresh is exactly when it does: a refreshed model that adds a member,
//! drops one or renames one leaves the hand-written schema speaking the old member set,
//! and no other suite would notice, because a member a schema does not carry reads on the
//! wire exactly like a member the record does not hold.
//!
//! A refresh breaks the ARRANGEMENT too. The model is also rendered into the generated
//! `shared_types.rs`, which is rewritten from it, and every module rendered from the model
//! resolves `Cluster` through `types/mod.rs` — so a second declaration standing there
//! would make the shapes the cluster operations answer with reach a type WITHOUT the extra
//! member, and the member would silently leave the wire.
//!
//! So the rules under test:
//!
//! * the hand-written schema carries exactly the members the model declares for the shape,
//!   plus the one member the model does not declare appended last — each at its own index,
//!   and each with its shape id in the namespace it belongs to: this service's own for a
//!   modelled member, a namespace of its own for the one the model does not declare, so it
//!   cannot claim to be modelled;
//! * the shape is ONE Rust type whichever module path reaches it — the module the one
//!   declaration lives in, and the generated namespace every module rendered from the
//!   model imports;
//! * every member a cluster answer reports over the wire is one of those, whichever
//!   operation answers it.
//!
//! The wire harness is the crate's own (`wire.rs`) and the per-operation helpers are the
//! ones `cluster_lifecycle` owns; nothing is re-implemented here.

use std::any::TypeId;
use std::collections::BTreeSet;

use service_com_amazonaws_eks_awswesleyfrontend::ops::types::cluster_wire::Cluster as ClusterAsDeclared;
use service_com_amazonaws_eks_awswesleyfrontend::ops::types::{
    Cluster as ClusterThroughTypes, DescribeClusterOutput, CLUSTER_SCHEMA,
};

use crate::cluster_lifecycle::{create, delete, describe, describe_when_active, minimal_request};
use crate::wire::emulator;

/// The upstream model this crate is generated from, embedded at compile time so the
/// hand-written declaration is checked against the model itself rather than a copy of it.
const MODEL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-eks-awswesleyfrontend.json"
));

/// The shape the declaration is of.
const SHAPE_ID: &str = "com.amazonaws.eks#Cluster";

/// This service's own namespace: where a member the model DOES declare has its shape id.
const MODELLED_NAMESPACE: &str = "com.amazonaws.eks";

/// The namespace the one unmodelled member's shape id sits in.
const RECORDED_NAMESPACE: &str = "com.amazonaws.eks.recorded";

/// The member a cluster answer carries that the model does not declare.
const RECORDED_MEMBER: &str = "vendedLogs";

/// The member names the model declares for [`SHAPE_ID`].
fn modelled_members() -> BTreeSet<String> {
    let model: serde_json::Value =
        serde_json::from_str(MODEL).expect("the model document must be JSON");
    let shape = &model["shapes"][SHAPE_ID];
    assert!(
        !shape.is_null(),
        "the model no longer declares {SHAPE_ID}, so nothing can be declared from it"
    );
    shape["members"]
        .as_object()
        .unwrap_or_else(|| panic!("the model must declare {SHAPE_ID} with members"))
        .keys()
        .cloned()
        .collect()
}

/// The keys of a reported JSON object.
fn reported_members(reported: &serde_json::Value) -> BTreeSet<String> {
    reported
        .as_object()
        .map(|members| members.keys().cloned().collect())
        .unwrap_or_default()
}

/// RULE: the hand-written schema carries exactly the model's member list, plus the one
/// unmodelled member appended last; every member sits at its own index, and its shape id
/// names the namespace it belongs to.
///
/// The cases are the schema's members themselves, which span what the rule generalises
/// over: every shape type the member list reaches (string, timestamp, boolean, map, list
/// and structure), the first and the last modelled member, and the unmodelled one.
#[test]
fn the_hand_written_cluster_schema_carries_the_models_member_list() {
    let declared = modelled_members();
    assert!(
        !declared.contains(RECORDED_MEMBER),
        "the model now declares {RECORDED_MEMBER}, so the hand-written declaration should \
         give way to the modelled member; declared {declared:?}"
    );
    let expected: BTreeSet<String> = declared
        .iter()
        .cloned()
        .chain(std::iter::once(RECORDED_MEMBER.to_string()))
        .collect();

    let members = CLUSTER_SCHEMA.members();
    let carried: BTreeSet<String> = members
        .iter()
        .map(|member| member.member_name().unwrap_or("<unnamed>").to_string())
        .collect();
    assert_eq!(
        carried, expected,
        "expected the schema to carry {expected:?}, got {carried:?}"
    );
    assert_eq!(
        members.len(),
        expected.len(),
        "expected {} members, got {} — a member is declared twice",
        expected.len(),
        members.len()
    );
    // The unmodelled member is appended LAST, so every modelled member keeps the index the
    // model's own position gives it and a member a refresh adds lands before it.
    assert_eq!(
        members
            .last()
            .and_then(|member| member.member_name())
            .unwrap_or("<unnamed>"),
        RECORDED_MEMBER,
        "expected {RECORDED_MEMBER} appended last, got {carried:?}"
    );

    for (position, member) in members.iter().enumerate() {
        let name = member.member_name().unwrap_or("<unnamed>");
        assert_eq!(
            member.member_index(),
            Some(position),
            "case {name}: expected member_index {position}, got {:?}",
            member.member_index()
        );
        let namespace = if name == RECORDED_MEMBER {
            RECORDED_NAMESPACE
        } else {
            MODELLED_NAMESPACE
        };
        let expected_id = format!("{namespace}#Cluster${name}");
        assert_eq!(
            member.shape_id().to_string(),
            expected_id,
            "case {name}: expected the shape id {expected_id}, got {}",
            member.shape_id()
        );
        assert_eq!(
            member.shape_id().namespace(),
            namespace,
            "case {name}: expected the namespace {namespace}, got {}",
            member.shape_id().namespace()
        );
    }
}

/// RULE: the shape is ONE Rust type whichever module path reaches it.
///
/// The cases are the two paths this crate resolves it by: the module the one declaration
/// lives in, and the generated namespace every module rendered from the model imports
/// (`use super::*` in `describe_cluster_types.rs` and the others). Were a second
/// declaration to stand in the generated module, the shapes the cluster operations answer
/// with would reach a type without the unmodelled member and every answer would lose it.
#[test]
fn the_cluster_shape_is_one_type_whichever_module_path_reaches_it() {
    assert_eq!(
        TypeId::of::<ClusterAsDeclared>(),
        TypeId::of::<ClusterThroughTypes>(),
        "the declared type and the one the generated namespace resolves must be one type"
    );

    // Reached through a FIELD of a rendered answer shape rather than only through a path
    // spelled out here: the member exists on it only if that field's type is the one
    // declaration.
    let answer = DescribeClusterOutput {
        cluster: Some(ClusterThroughTypes {
            vended_logs: Some(true),
            ..ClusterThroughTypes::default()
        }),
    };
    let reported = answer
        .cluster
        .as_ref()
        .expect("the answer was built with its cluster");
    assert_eq!(
        reported.vended_logs,
        Some(true),
        "the unmodelled member must be readable through the rendered answer shape, got {:?}",
        reported.vended_logs
    );
}

/// RULE: every member a cluster answer reports is a member the model declares, or the one
/// member the model does not declare — whichever operation answers it and whatever the
/// request asked for.
///
/// The rows differ along which optional members the request names, which is what decides
/// which members the record holds a value for: only the required members, the network and
/// capability members, and the members a cluster reports as collections.
#[tokio::test]
async fn a_cluster_answer_reports_only_members_the_declaration_carries() {
    let router = emulator();
    let declared = modelled_members();

    let rows: Vec<(&str, serde_json::Value)> = vec![
        ("only the required members", minimal_request("shape-minimal")),
        (
            "the network and capability members",
            serde_json::json!({
                "name": "shape-capabilities",
                "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
                "resourcesVpcConfig": {
                    "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"],
                    "endpointPublicAccess": false,
                    "endpointPrivateAccess": true,
                },
                "kubernetesNetworkConfig": { "ipFamily": "ipv6" },
                "computeConfig": { "enabled": false },
                "storageConfig": { "blockStorage": { "enabled": false } },
            }),
        ),
        (
            "the members reported as collections",
            serde_json::json!({
                "name": "shape-collections",
                "roleArn": "arn:aws:iam::000000000000:role/eksClusterRole",
                "resourcesVpcConfig": { "subnetIds": ["subnet-aaaa1111", "subnet-bbbb2222"] },
                "logging": { "clusterLogging": [{ "types": ["api"], "enabled": true }] },
                "tags": { "env": "dev" },
                "encryptionConfig": [{
                    "resources": ["secrets"],
                    "provider": { "keyArn": "arn:aws:kms:us-west-2:000000000000:key/abcd" },
                }],
            }),
        ),
    ];

    for (case, request) in &rows {
        let name = request["name"].as_str().expect("the case names its cluster");

        let created = create(&router, request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateCluster, got {created:?}"
        );
        let active = describe_when_active(&router, name).await;
        let deleted = delete(&router, name).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected 200 from DeleteCluster, got {deleted:?}"
        );

        for (answered_by, answer) in [
            ("CreateCluster", &created),
            ("DescribeCluster", &active),
            ("DeleteCluster", &deleted),
        ] {
            let cluster = answer.cluster();
            for member in reported_members(cluster) {
                assert!(
                    declared.contains(&member) || member == RECORDED_MEMBER,
                    "case {case:?} answered by {answered_by}: {member:?} is neither a member \
                     the model declares for the cluster shape nor the one it does not, got \
                     {cluster:?}"
                );
            }
        }
    }

    // And a cluster the store does not hold is not answered with one at all, so the rule is
    // about what a cluster answer carries rather than about an empty object.
    let absent = describe(&router, "shape-absent").await;
    assert_eq!(
        absent.status, 404,
        "a cluster the store does not hold is not found, got {absent:?}"
    );
}
