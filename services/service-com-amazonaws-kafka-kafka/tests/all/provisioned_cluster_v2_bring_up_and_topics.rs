// SPDX-License-Identifier: CC0-1.0

//! What a client reads after `CreateClusterV2` brings a PROVISIONED cluster up, and
//! the topic contracts it goes on to drive — the sequence an MSK client runs, over
//! the same `MultiServiceRouter` the emulator serves from (the shared
//! `kafka_harness`).
//!
//! Three rules, each asserted over a table rather than one recorded request:
//!
//! 1. A cluster `CreateClusterV2` answers `CREATING` is owed its `ACTIVE` state ONE
//!    span later, whichever KIND it is: the same stored instant for a provisioned
//!    cluster as for a serverless one, so a client polling at an AWS-sized interval
//!    reads the terminal state on its next poll and neither kind is read through a
//!    span of its own. Nothing here waits the span out — the instant is a stored
//!    field, so a row writes it ahead to hold the cluster in `CREATING` and writes it
//!    to `now` to make the transition due.
//! 2. `CreateTopic` carries a FLOOR on both of its counts (`PartitionCount` and
//!    `ReplicationFactor` target `__integerMin1`, range min 1), and a count below it
//!    is refused with HTTP 400 `BadRequestException` and the service's generic
//!    parameter sentence naming that member — leaving no topic behind — while the
//!    floor itself is accepted and reads back as what it asked for.
//! 3. A `ListTopics` item and `DescribeTopic` describe ONE record: for every topic
//!    the two agree on `TopicArn`, `TopicName`, `PartitionCount` and
//!    `ReplicationFactor`, and each is what the topic was created with.
//!
//! The rows differ along what the rules generalise over: the cluster KIND and which
//! stored instant is in flight; WHICH count is under the floor and by how much; and
//! the shape of the topic (a wide one and a narrow one, each replicated over more
//! than one broker).

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_kafka_kafka::state::{
    BAD_REQUEST_MESSAGE, PARTITION_COUNT_MEMBER, REPLICATION_FACTOR_MEMBER,
};

use crate::kafka_harness::{
    hold_until, pct, v2_provisioned_body, Emulator, Owed, Reply, HELD_WINDOW,
};

/// The generic parameter sentence the service answers a count under the floor with,
/// written out here rather than read from the service so a drift in its own constant
/// fails this suite.
const PARAMETER_SENTENCE: &str = "One or more of the parameters are not valid.";

/// The broker count every provisioned cluster below is created with, which is also
/// the replication factor its topics are placed at.
const BROKERS: i64 = 2;

/// The Apache Kafka version every provisioned cluster below asks for — one this
/// service offers a new cluster of the standard broker category, which is what makes
/// each create one MSK would have served.
const KAFKA_VERSION: &str = "3.9.x";

/// `CreateClusterV2` with a provisioned body, asserted accepted, handing back the
/// minted ARN and the state the create answered.
async fn create_provisioned(
    emulator: &Emulator,
    name: &str,
    instance_type: &str,
) -> (String, String) {
    let reply = emulator
        .create_cluster_v2(v2_provisioned_body(name, KAFKA_VERSION, instance_type))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {name:?}: expected a provisioned CreateClusterV2 to return 200, got {} {}",
        reply.status, reply.body
    );
    (
        reply
            .at("/clusterArn")
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: the create returned no clusterArn"))
            .to_string(),
        reply
            .at("/state")
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: the create returned no state"))
            .to_string(),
    )
}

/// The state `DescribeClusterV2` reports for `arn`.
async fn reported_state(emulator: &Emulator, arn: &str) -> String {
    emulator
        .describe_v2(arn)
        .await
        .at("/clusterInfo/state")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// `POST /v1/clusters/{ClusterArn}/topics`.
async fn create_topic(emulator: &Emulator, cluster: &str, body: Value) -> Reply {
    emulator
        .call(
            "POST",
            &format!("/v1/clusters/{}/topics", pct(cluster)),
            Some(body),
        )
        .await
}

/// `GET /v1/clusters/{ClusterArn}/topics/{TopicName}`.
async fn describe_topic(emulator: &Emulator, cluster: &str, topic: &str) -> Reply {
    emulator
        .call(
            "GET",
            &format!("/v1/clusters/{}/topics/{}", pct(cluster), pct(topic)),
            None,
        )
        .await
}

/// Every topic `ListTopics` reports for `cluster`.
async fn listed_topics(emulator: &Emulator, cluster: &str) -> Vec<Value> {
    let reply = emulator
        .call("GET", &format!("/v1/clusters/{}/topics", pct(cluster)), None)
        .await;
    assert_eq!(
        reply.status, 200,
        "expected ListTopics to be served, got {} {}",
        reply.status, reply.body
    );
    reply
        .at("/topics")
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// RULE 1: a cluster the V2 create answers `CREATING` reports `CREATING` while its
/// stored activation instant is ahead and `ACTIVE` on the first read taken once that
/// instant is reached — the same one span for either kind of cluster.
#[tokio::test]
async fn either_kind_of_cluster_settles_on_the_first_read_past_its_one_activation_span() {
    let emulator = Emulator::new();
    let (provisioned, provisioned_state) =
        create_provisioned(&emulator, "bring-up-provisioned", "kafka.t3.small").await;
    let serverless = emulator
        .create_serverless_ok("bring-up-serverless", &[vec!["subnet-0a1b2c3d"]], None)
        .await;

    assert_eq!(
        provisioned_state, "CREATING",
        "case \"provisioned\": the create must answer the state it creates from, got \
         {provisioned_state:?}"
    );

    for (case, arn) in [("provisioned", &provisioned), ("serverless", &serverless)] {
        // Held in flight: the transient state is what a client reads while the span
        // the clock owes is still ahead.
        hold_until(&emulator, Owed::ClusterActivation(arn), HELD_WINDOW);
        assert_eq!(
            reported_state(&emulator, arn).await,
            "CREATING",
            "case {case:?}: a cluster whose activation is still ahead must report CREATING"
        );

        // And due: the very next read reports the terminal state, with no second
        // span behind it.
        hold_until(&emulator, Owed::ClusterActivation(arn), Duration::ZERO);
        assert_eq!(
            reported_state(&emulator, arn).await,
            "ACTIVE",
            "case {case:?}: the first read taken once the activation is due must report ACTIVE"
        );
    }
}

/// RULE 2: a count below the model's floor is refused about that member, in the
/// service's generic parameter sentence, and leaves no topic behind; the floor
/// itself is accepted and reads back.
#[tokio::test]
async fn a_topic_count_below_the_floor_is_refused_about_that_member() {
    assert_eq!(
        BAD_REQUEST_MESSAGE, PARAMETER_SENTENCE,
        "the generic parameter sentence must stay the one AWS answers, got \
         {BAD_REQUEST_MESSAGE:?}"
    );
    let emulator = Emulator::new();
    let (cluster, _) = create_provisioned(&emulator, "topic-count-floor", "kafka.t3.small").await;
    hold_until(&emulator, Owed::ClusterActivation(&cluster), Duration::ZERO);
    assert_eq!(
        reported_state(&emulator, &cluster).await,
        "ACTIVE",
        "the cluster must be ACTIVE before its topics are created"
    );

    // One row per count under the floor, and by how far under it: zero, negative,
    // and the other member carrying it.
    let rows: &[(&str, i64, i64, &str)] = &[
        ("no partitions", 0, BROKERS, PARTITION_COUNT_MEMBER),
        ("negative partitions", -1, BROKERS, PARTITION_COUNT_MEMBER),
        ("no replicas", 1, 0, REPLICATION_FACTOR_MEMBER),
        ("negative replicas", 1, -3, REPLICATION_FACTOR_MEMBER),
        ("neither", 0, 0, PARTITION_COUNT_MEMBER),
    ];
    for (case, partitions, replicas, member) in rows {
        let reply = create_topic(
            &emulator,
            &cluster,
            json!({
                "topicName": format!("floor-{case}").replace(' ', "-"),
                PARTITION_COUNT_MEMBER: partitions,
                REPLICATION_FACTOR_MEMBER: replicas,
            }),
        )
        .await;
        assert_eq!(
            (
                reply.status,
                reply.error_code(),
                reply.error_message(),
                reply.at("/invalidParameter").as_str(),
            ),
            (400, "BadRequestException", PARAMETER_SENTENCE, Some(*member)),
            "case {case:?}: expected the count refusal naming {member}, got {} {}",
            reply.status,
            reply.body
        );
    }
    assert!(
        listed_topics(&emulator, &cluster).await.is_empty(),
        "a refused create must leave no topic behind, got {:?}",
        listed_topics(&emulator, &cluster).await
    );

    // The FLOOR itself is admitted, and reads back as what it asked for.
    let accepted = create_topic(
        &emulator,
        &cluster,
        json!({
            "topicName": "floor",
            PARTITION_COUNT_MEMBER: 1,
            REPLICATION_FACTOR_MEMBER: 1,
        }),
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "case \"the floor\": expected CreateTopic to be accepted, got {} {}",
        accepted.status, accepted.body
    );
    hold_until(
        &emulator,
        Owed::TopicActivation(&cluster, "floor"),
        Duration::ZERO,
    );
    let described = describe_topic(&emulator, &cluster, "floor").await;
    assert_eq!(
        (
            described.status,
            described.at("/partitionCount").as_i64(),
            described.at("/replicationFactor").as_i64(),
        ),
        (200, Some(1), Some(1)),
        "case \"the floor\": expected the topic to read back as 1/1, got {} {}",
        described.status,
        described.body
    );
}

/// RULE 3: a `ListTopics` item and `DescribeTopic` describe one record, for every
/// shape of topic.
#[tokio::test]
async fn a_listed_topic_agrees_with_the_topic_read_by_name() {
    let emulator = Emulator::new();
    let (cluster, _) = create_provisioned(&emulator, "topic-agreement", "kafka.m5.large").await;
    hold_until(&emulator, Owed::ClusterActivation(&cluster), Duration::ZERO);
    assert_eq!(
        reported_state(&emulator, &cluster).await,
        "ACTIVE",
        "the cluster must be ACTIVE before its topics are created"
    );

    // A WIDE topic and a NARROW one, each replicated over more than one broker, so
    // the agreement is asserted over both counts rather than over one shape.
    let rows: &[(&str, i64, i64)] = &[("wide", 4, BROKERS), ("narrow", 1, BROKERS)];
    for (name, partitions, replicas) in rows {
        let created = create_topic(
            &emulator,
            &cluster,
            json!({
                "topicName": name,
                PARTITION_COUNT_MEMBER: partitions,
                REPLICATION_FACTOR_MEMBER: replicas,
            }),
        )
        .await;
        assert_eq!(
            created.status, 200,
            "case {name:?}: expected CreateTopic to be accepted, got {} {}",
            created.status, created.body
        );
        hold_until(
            &emulator,
            Owed::TopicActivation(&cluster, name),
            Duration::ZERO,
        );
    }

    let listed = listed_topics(&emulator, &cluster).await;
    assert_eq!(
        listed.len(),
        rows.len(),
        "expected every created topic to be listed, got {listed:?}"
    );
    for (name, partitions, replicas) in rows {
        let item = listed
            .iter()
            .find(|topic| topic["topicName"].as_str() == Some(*name))
            .unwrap_or_else(|| panic!("case {name:?}: the listing names no such topic: {listed:?}"));
        let described = describe_topic(&emulator, &cluster, name).await;
        assert_eq!(
            described.status, 200,
            "case {name:?}: expected DescribeTopic to be served, got {} {}",
            described.status, described.body
        );
        for member in ["topicArn", "topicName", "partitionCount", "replicationFactor"] {
            assert_eq!(
                item[member],
                described.at(&format!("/{member}")).clone(),
                "case {name:?}: the listed item and the topic read by name must agree on \
                 {member}, got {} and {}",
                item[member],
                described.at(&format!("/{member}"))
            );
        }
        assert_eq!(
            (
                described.at("/partitionCount").as_i64(),
                described.at("/replicationFactor").as_i64(),
            ),
            (Some(*partitions), Some(*replicas)),
            "case {name:?}: the topic must read back as it was created, got {}",
            described.body
        );
    }
}
