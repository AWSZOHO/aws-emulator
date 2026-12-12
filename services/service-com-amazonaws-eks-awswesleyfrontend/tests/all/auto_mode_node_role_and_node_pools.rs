// SPDX-License-Identifier: CC0-1.0

//! The sentence a compute capability that names a node ROLE but no node POOL earns,
//! driven end to end through the same `MultiServiceRouter` the production binary
//! mounts.
//!
//! RULE: `ComputeConfigRequest`'s `nodePools` and `nodeRoleArn` are two members of ONE
//! relation — the role is what the instances of those pools run as ("The ARN of the IAM
//! Role EKS will assign to EC2 Managed Instances in your EKS Auto Mode cluster",
//! `ComputeConfigRequest$nodeRoleArn`) — so a compute capability that carries one
//! without the other is refused `InvalidParameterException` (HTTP 400, from the model)
//! with that side's own sentence, and writes no cluster.
//!
//! Why it matters: the message is the only machine-readable discriminator between the
//! several `InvalidParameterException` causes `CreateCluster` raises, so a client, a
//! runbook or a CloudFormation resource provider relaying the refusal has to read the
//! sentence the real service answers — and the other side of this relation was served,
//! which left a role nothing runs as on the cluster.
//!
//! The table spans what the rule generalises over: which side of the relation the
//! request leaves empty, and the several ways a pool list can be empty (absent, an
//! explicitly empty list) or populated (one pool, two pools, a pool other rows do not
//! name) — plus the mirror rows that carry both, or neither, which are served.
//!
//! The wire harness (`Answer`, `emulator`, `call`, `encode_label`) is the shared one in
//! `tests/all/wire.rs` and the `CreateCluster` body is `cluster_lifecycle`'s.

use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_lifecycle::{minimal_request, REGION};
use crate::wire::{call, emulator, encode_label, error_code, Answer};

/// The sentence a compute capability that names a node role but no node pool earns,
/// written out here rather than read from the crate's own constant so this suite pins
/// the WORDING a client sees. Entirely fixed text: it names the two members of the
/// relation the request broke and carries nothing from the request.
const NODE_ROLE_NEEDS_NODE_POOLS: &str =
    "When Compute Config nodeRoleArn is not null or empty, nodePool value(s) must be provided.";

/// The sentence the OTHER side of the same relation earns, for the rows that break it.
const NODE_POOLS_NEED_A_NODE_ROLE: &str =
    "When Compute Config nodeRoleArn is null or empty, nodePool list cannot be populated.";

/// A role of the account this emulator serves, so the request is judged on its compute
/// capability rather than on a role the caller cannot pass.
fn node_role() -> String {
    format!(
        "arn:aws:iam::{}:role/eksNodeRole",
        engine::emulator_account_id()
    )
}

/// The `CreateCluster` body that enables the three EKS Auto Mode capabilities together
/// — which is what Amazon EKS requires of them, so the request is judged on the compute
/// capability's own relation — with `compute` as the members of `computeConfig` beside
/// `enabled`.
fn request(name: &str, compute: &serde_json::Value) -> serde_json::Value {
    let mut body = minimal_request(name);
    let mut compute_config = serde_json::json!({ "enabled": true });
    for (member, value) in compute.as_object().expect("a row's members are an object") {
        compute_config[member.as_str()] = value.clone();
    }
    body["computeConfig"] = compute_config;
    body["storageConfig"] = serde_json::json!({ "blockStorage": { "enabled": true } });
    body["kubernetesNetworkConfig"] =
        serde_json::json!({ "elasticLoadBalancing": { "enabled": true } });
    body
}

async fn create_cluster(router: &MultiServiceRouter, body: &serde_json::Value) -> Answer {
    call(router, REGION, "POST", "/clusters", &body.to_string()).await
}

async fn describe_cluster(router: &MultiServiceRouter, name: &str) -> Answer {
    call(
        router,
        REGION,
        "GET",
        &format!("/clusters/{}", encode_label(name)),
        "",
    )
    .await
}

/// One row: the members of `computeConfig` beside `enabled`, and the sentence the
/// request earns — `None` for a request Amazon EKS serves.
struct Row {
    case: &'static str,
    compute: serde_json::Value,
    refused: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    let role = node_role();
    vec![
        Row {
            case: "a node role and no pool list at all",
            compute: serde_json::json!({ "nodeRoleArn": role }),
            refused: Some(NODE_ROLE_NEEDS_NODE_POOLS),
        },
        Row {
            case: "a node role and an explicitly empty pool list",
            compute: serde_json::json!({ "nodeRoleArn": role, "nodePools": [] }),
            refused: Some(NODE_ROLE_NEEDS_NODE_POOLS),
        },
        Row {
            case: "one pool and no role at all",
            compute: serde_json::json!({ "nodePools": ["general-purpose"] }),
            refused: Some(NODE_POOLS_NEED_A_NODE_ROLE),
        },
        Row {
            case: "two pools and no role at all",
            compute: serde_json::json!({ "nodePools": ["general-purpose", "system"] }),
            refused: Some(NODE_POOLS_NEED_A_NODE_ROLE),
        },
        Row {
            case: "a node role and one pool, the two sides of the relation together",
            compute: serde_json::json!({ "nodeRoleArn": role, "nodePools": ["general-purpose"] }),
            refused: None,
        },
        Row {
            case: "a node role and two pools, a pool count the refused rows do not carry",
            compute: serde_json::json!({
                "nodeRoleArn": role,
                "nodePools": ["general-purpose", "system"],
            }),
            refused: None,
        },
        Row {
            case: "a node role and a single pool no other served row names",
            compute: serde_json::json!({ "nodeRoleArn": role, "nodePools": ["system"] }),
            refused: None,
        },
        Row {
            case: "neither side of the relation, so there is nothing to run",
            compute: serde_json::json!({}),
            refused: None,
        },
    ]
}

#[tokio::test]
async fn a_node_role_without_node_pools_is_refused_with_that_relations_sentence() {
    let router = emulator();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let name = format!("node-role-pools-{index}");
        let answer = create_cluster(&router, &request(&name, &row.compute)).await;

        let Some(sentence) = row.refused else {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: a compute capability Amazon EKS serves is created, got \
                 {answer:?}"
            );
            let described = describe_cluster(&router, &name).await;
            assert_eq!(
                described.status, 200,
                "case {case:?}: the created cluster must read back, got {described:?}"
            );
            continue;
        };

        assert_eq!(
            (answer.status, error_code(&answer).as_str()),
            (400, "InvalidParameterException"),
            "case {case:?}: expected 400 InvalidParameterException, got {answer:?}"
        );
        assert_eq!(
            answer.message(),
            sentence,
            "case {case:?}: expected {sentence:?}, got {:?}",
            answer.message()
        );
        // A refused create writes nothing, so the name holds no cluster.
        let described = describe_cluster(&router, &name).await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: a refused create must write no cluster, got {described:?}"
        );
    }
}
