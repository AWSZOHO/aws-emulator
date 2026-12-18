// SPDX-License-Identifier: CC0-1.0

//! How the TOPIC REASSIGNMENT surface words the two absences it can report.
//!
//! RULE under test: `StartTopicReassignment` and `StopTopicReassignment` both model
//! one `NotFoundException`, so the SENTENCE is the only thing that tells their two
//! absences apart — and each names what is missing:
//!
//! * a `ClusterArn` this endpoint holds no cluster under is answered `The cluster
//!   <that ARN> doesn't exist.`, the ARN copied from the request;
//! * a reassignment OPERATION the cluster does not hold is answered with the
//!   service's one fixed sentence for a resource it does not hold, which names
//!   nothing of the request.
//!
//! So a client or a runbook that distinguishes "the cluster is gone" from "that
//! reassignment id is unknown" by message text can.
//!
//! The rows differ along what the rule generalises over: which of the two calls is
//! made, and which well-formed own-account cluster reference it names — a cluster
//! name no create asked for, the serverless id segment this service also mints, a
//! name long enough to defeat any truncation, and the name of a cluster the registry
//! DOES hold under an id it does not carry.
//!
//! The router, the `Reply` wrapper and the percent-encoder come from
//! [`crate::kafka_harness`]; the fixed sentence and the message builder are this
//! crate's own, so no expected text is spelled twice.

use service_com_amazonaws_kafka_kafka::state::{
    cluster_not_found_message, RESOURCE_NOT_FOUND_MESSAGE,
};

use crate::kafka_harness::{pct, ClusterRequest, Emulator, Reply, ACCOUNT, REGION};

/// A cluster id of the form a provisioned create mints, for a reference well formed
/// in every part that names no cluster this endpoint holds.
const PROVISIONED_ID: &str = "11111111-2222-4333-8444-555555555555-1";

/// The id segment a SERVERLESS create mints instead.
const SERVERLESS_ID: &str = "11111111-2222-4333-8444-555555555555-s2";

fn cluster_arn(name: &str, id: &str) -> String {
    format!("arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/{name}/{id}")
}

/// A well-formed reassignment-operation ARN under `cluster_arn` that names no
/// operation: the shape `StartTopicReassignment` mints, with an id nothing filed.
fn reassignment_arn(cluster_arn: &str) -> String {
    let tail = cluster_arn
        .split_once(":cluster/")
        .map(|(_, tail)| tail.to_string())
        .unwrap_or_default();
    format!("arn:aws:kafka:{REGION}:{ACCOUNT}:topic-reassignment/{tail}/absent")
}

async fn start(emulator: &Emulator, cluster: &str) -> Reply {
    emulator
        .call(
            "POST",
            &format!("/v1/clusters/{}/topic-reassignments", pct(cluster)),
            Some(serde_json::json!({
                "targetInstanceType": "express.m7g.large",
                "topicsToInclude": [".*"],
            })),
        )
        .await
}

async fn stop(emulator: &Emulator, cluster: &str, operation: &str) -> Reply {
    emulator
        .call(
            "POST",
            &format!(
                "/v1/clusters/{}/topic-reassignments/{}/stop",
                pct(cluster),
                pct(operation)
            ),
            None,
        )
        .await
}

/// RULE: a cluster this endpoint does not hold is named in the refusal, and an
/// unknown reassignment operation of a cluster it DOES hold is not.
#[tokio::test]
async fn an_absent_cluster_is_named_and_an_absent_operation_is_not() {
    let emulator = Emulator::new();

    // One cluster this endpoint really holds, so the control below is about the
    // OPERATION being absent rather than about the cluster.
    let held = emulator
        .create_ok(&ClusterRequest::named("reassignment-held"))
        .await;
    let held_name = "reassignment-held";
    let long_name = "a-cluster-name-long-enough-to-exceed-any-alias-truncation-this-service-does";

    let absent = [
        ("a name no create asked for", cluster_arn("reassignment-absent", PROVISIONED_ID)),
        (
            "the same name under the serverless id segment",
            cluster_arn("reassignment-absent", SERVERLESS_ID),
        ),
        ("a long cluster name", cluster_arn(long_name, PROVISIONED_ID)),
        (
            "the held cluster's name under an id it does not carry",
            cluster_arn(held_name, PROVISIONED_ID),
        ),
    ];

    for (case, arn) in &absent {
        let operation = reassignment_arn(arn);
        for (call, reply) in [
            ("StartTopicReassignment", start(&emulator, arn).await),
            (
                "StopTopicReassignment",
                stop(&emulator, arn, &operation).await,
            ),
        ] {
            assert_eq!(
                (
                    reply.status,
                    reply.error_code(),
                    reply.error_message().to_string()
                ),
                (404, "NotFoundException", cluster_not_found_message(arn)),
                "case {case}/{call}: expected the refusal to name the cluster, got {} {}",
                reply.status,
                reply.body
            );
            assert_eq!(
                reply.at("/invalidParameter").as_str(),
                Some("clusterArn"),
                "case {case}/{call}: the refusal names the member that carried the reference, \
                 got {}",
                reply.body
            );
        }
    }

    // The CONTROL: on a cluster this endpoint holds, a reassignment operation it
    // never filed is the service's fixed sentence — naming nothing of the request,
    // which is what tells the two absences apart.
    let unknown = reassignment_arn(&held);
    let reply = stop(&emulator, &held, &unknown).await;
    assert_eq!(
        (
            reply.status,
            reply.error_code(),
            reply.error_message().to_string()
        ),
        (
            404,
            "NotFoundException",
            RESOURCE_NOT_FOUND_MESSAGE.to_string()
        ),
        "case an unknown operation of a held cluster: expected the fixed sentence, got {} {}",
        reply.status,
        reply.body
    );
    assert_eq!(
        reply.at("/invalidParameter").as_str(),
        Some("topicReassignmentOperationArn"),
        "case an unknown operation of a held cluster: the refusal names that member, got {}",
        reply.body
    );
    assert!(
        !reply.error_message().contains(&held),
        "case an unknown operation of a held cluster: that sentence names no ARN, got {:?}",
        reply.error_message()
    );
}
