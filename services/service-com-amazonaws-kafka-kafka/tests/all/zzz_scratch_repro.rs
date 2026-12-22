// SPDX-License-Identifier: CC0-1.0

//! The whole MIGRATION RUNBOOK a client follows against a cluster that was created
//! through `CreateClusterV2`, driven end to end over the same `MultiServiceRouter`
//! the emulator serves from (the shared harness in `tests/all/kafka_harness.rs`).
//!
//! RULE under test: the topic-reassignment surface of a cluster running ONE broker
//! category serves no reassignment at all — `StartTopicReassignment` is refused `400
//! BadRequestException` in the sentence that states the mixed-broker-mode
//! precondition whatever target it names, `StopTopicReassignment` on an operation
//! nothing filed is refused `404 NotFoundException` in the service's one sentence for
//! a resource it does not hold, `ListTopicReassignments` stays empty throughout, and
//! the cluster keeps serving.
//!
//! What this adds to `topic_reassignment_requires_mixed_broker_mode`, which tables the
//! precondition itself: this drives the sequence a client really makes — the V2
//! create, the positive control on the empty listing, both refusals and the state
//! afterwards — over the OTHER create of this service, so the cluster a V2 body
//! provisions is refused and left exactly as a V1 one is.

use serde_json::json;
use service_com_amazonaws_kafka_kafka::state::{
    RESOURCE_NOT_FOUND_MESSAGE, TOPIC_REASSIGNMENT_MIXED_MODE_ONLY_MESSAGE,
};

use crate::kafka_harness::{
    pct, v2_provisioned_body, Emulator, Reply, ACCOUNT, CLUSTER_ACTIVE_DEADLINE,
    CLUSTER_POLL_INTERVAL, REGION,
};

/// The cluster this suite provisions, and the broker type it runs: a Standard type,
/// so the cluster runs ONE broker category and no migration is in progress.
const CLUSTER: &str = "v2-reassign-single-type";
const KAFKA_VERSION: &str = "3.9.x";
const INSTANCE_TYPE: &str = "kafka.t3.small";

/// An Express type the cluster runs no brokers of: the other half of the pair the
/// rule generalises over, since the refusal depends on the cluster and not on the
/// target.
const EXPRESS_TYPE: &str = "express.m7g.large";

/// The reassignment operations the cluster holds, as the listing pages them.
async fn listed_reassignments(emulator: &Emulator, cluster_arn: &str) -> Vec<serde_json::Value> {
    let listed = emulator
        .call(
            "GET",
            &format!("/v1/clusters/{}/topic-reassignments", pct(cluster_arn)),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "expected ListTopicReassignments to answer 200, got {} {}",
        listed.status, listed.body
    );
    listed
        .at("/reassignments")
        .as_array()
        .cloned()
        .unwrap_or_default()
}

async fn start_reassignment(emulator: &Emulator, cluster_arn: &str, target: &str) -> Reply {
    emulator
        .call(
            "POST",
            &format!("/v1/clusters/{}/topic-reassignments", pct(cluster_arn)),
            Some(json!({
                "targetInstanceType": target,
                "topicsToInclude": [".*"],
                "clientToken": target,
            })),
        )
        .await
}

/// RULE: see the module docs.
#[tokio::test(flavor = "current_thread")]
async fn the_reassignment_surface_of_a_single_category_cluster_files_nothing() {
    let emulator = Emulator::new();
    let created = emulator
        .call(
            "POST",
            "/api/v2/clusters",
            Some(v2_provisioned_body(CLUSTER, KAFKA_VERSION, INSTANCE_TYPE)),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: expected CreateClusterV2 to answer 200, got {} {}",
        created.status, created.body
    );
    let cluster_arn = created
        .at("/clusterArn")
        .as_str()
        .unwrap_or_else(|| panic!("setup: the create must report a clusterArn, got {}", created.body))
        .to_string();

    // The move out of `CREATING` is one the CLOCK owes the cluster, so this looks
    // again until it is reported rather than waiting out a span.
    let deadline = std::time::Instant::now() + CLUSTER_ACTIVE_DEADLINE;
    loop {
        let described = emulator.describe_v2(&cluster_arn).await;
        if described.at("/clusterInfo/state").as_str() == Some("ACTIVE") {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "setup: the cluster never reported ACTIVE, last read {}",
            described.body
        );
        std::thread::sleep(CLUSTER_POLL_INTERVAL);
    }

    // The positive control: the surface answers, and the cluster holds nothing.
    assert!(
        listed_reassignments(&emulator, &cluster_arn).await.is_empty(),
        "a cluster nothing has reassigned holds no operation"
    );

    // Both targets — the cluster's OWN broker type and an Express type it runs no
    // brokers of — are refused alike, because what is missing is the migration.
    for target in [INSTANCE_TYPE, EXPRESS_TYPE] {
        let refused = start_reassignment(&emulator, &cluster_arn, target).await;
        assert_eq!(
            (
                refused.status,
                refused.error_code(),
                refused.error_message()
            ),
            (
                400,
                "BadRequestException",
                TOPIC_REASSIGNMENT_MIXED_MODE_ONLY_MESSAGE
            ),
            "target {target}: expected the mixed-broker-mode refusal, got {} {}",
            refused.status,
            refused.body
        );
    }

    // And an operation nothing filed cannot be stopped: the service's one sentence
    // for a resource it does not hold, naming the member that failed to resolve.
    let never_started = format!(
        "arn:aws:kafka:{REGION}:{ACCOUNT}:topic-reassignment/{CLUSTER}/\
         11111111-2222-4333-8444-555555555555-1/11111111-2222-4333-8444-555555555555"
    );
    let stopped = emulator
        .call(
            "POST",
            &format!(
                "/v1/clusters/{}/topic-reassignments/{}/stop",
                pct(&cluster_arn),
                pct(&never_started)
            ),
            None,
        )
        .await;
    assert_eq!(
        (
            stopped.status,
            stopped.error_code(),
            stopped.error_message()
        ),
        (404, "NotFoundException", RESOURCE_NOT_FOUND_MESSAGE),
        "expected a stop of an operation nothing filed to be a 404, got {} {}",
        stopped.status,
        stopped.body
    );

    // Nothing was filed by any of it, and the cluster is still serving.
    assert!(
        listed_reassignments(&emulator, &cluster_arn).await.is_empty(),
        "the refusals must leave the cluster's reassignment listing empty"
    );
    assert_eq!(
        emulator
            .describe_v2(&cluster_arn)
            .await
            .at("/clusterInfo/state")
            .as_str(),
        Some("ACTIVE"),
        "the refusals must leave the cluster serving"
    );
}
