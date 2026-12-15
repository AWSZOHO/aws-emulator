// SPDX-License-Identifier: CC0-1.0

//! Which API VERSION of a cluster read serves which KIND of cluster, driven end to
//! end over the same `MultiServiceRouter` the emulator serves from (the shared
//! `kafka_harness`).
//!
//! RULE under test: the V1 cluster reads report the broker nodes, the ZooKeeper
//! ensemble and the Apache Kafka version a cluster with no customer broker nodes
//! has none of, so each refuses a `ClusterArn` of the SERVERLESS form on the ARN's
//! own FORM — HTTP 400 `BadRequestException` with the service's fixed sentence for
//! an operation a serverless cluster is not served by, naming the member that
//! carried the reference — and takes that decision BEFORE resolving the reference,
//! so the answer is the same whether or not a cluster exists under it. The decision
//! is about the API version rather than about the resource: the V2 reads go on
//! serving the very same ARN, and a PROVISIONED-form ARN keeps each reader's own
//! answers (the not-found refusal for one that resolves to nothing, the cluster for
//! one that resolves).
//!
//! The rows differ along what the rule generalises over: WHICH V1 read answers
//! (`DescribeCluster` and `ListClusterOperations` — the two whose V2 counterparts
//! serve both kinds), whether a cluster EXISTS under the ARN, which generation the
//! serverless marker carries (the letter is what says the kind, the digits say which
//! generation), and the case of the identifier's hexadecimal — crossed with the
//! provisioned-form controls that must not move.

use std::time::Duration;

use service_com_amazonaws_kafka_kafka::state::{
    CLUSTER_ARN_MEMBER, PROVISIONED_ONLY_MESSAGE, RESOURCE_NOT_FOUND_MESSAGE,
};

use crate::kafka_harness::{
    hold_until, pct, poll_until_active, ClusterRequest, Emulator, Owed, Reply, ACCOUNT, REGION,
};

/// The status, wire code and whole sentence a V1 read answers a serverless
/// reference with, written out here rather than read from the service so a drift in
/// its own constants fails this suite.
const NOT_FOR_SERVERLESS: (u16, &str, &str, Option<&str>) = (
    400,
    "BadRequestException",
    "This operation cannot be performed on serverless clusters.",
    Some(CLUSTER_ARN_MEMBER),
);

/// The same facets for a reference this endpoint resolves no cluster under (the
/// apostrophe is U+2019, as the service writes it).
const REPORTED_ABSENT: (u16, &str, &str, Option<&str>) = (
    404,
    "NotFoundException",
    "The requested resource doesn\u{2019}t exist.",
    Some(CLUSTER_ARN_MEMBER),
);

/// Those facets of `reply`.
fn facets(reply: &Reply) -> (u16, &str, &str, Option<&str>) {
    (
        reply.status,
        reply.error_code(),
        reply.error_message(),
        reply.at("/invalidParameter").as_str(),
    )
}

/// A well-formed cluster ARN of this account and region carrying `identifier`.
fn cluster_arn(name: &str, identifier: &str) -> String {
    format!("arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/{name}/{identifier}")
}

/// `GET /v1/clusters/{ClusterArn}/operations`, the V1 listing of a cluster's
/// operation history.
async fn list_operations(emulator: &Emulator, arn: &str) -> Reply {
    emulator
        .call("GET", &format!("/v1/clusters/{}/operations", pct(arn)), None)
        .await
}

/// `GET /api/v2/clusters/{ClusterArn}/operations`, its V2 counterpart — the listing
/// that serves both cluster kinds.
async fn list_operations_v2(emulator: &Emulator, arn: &str) -> Reply {
    emulator
        .call(
            "GET",
            &format!("/api/v2/clusters/{}/operations", pct(arn)),
            None,
        )
        .await
}

/// RULE: every V1 cluster read answers a serverless-form `ClusterArn` with the
/// serverless refusal, whether or not a cluster exists under it, while the V2 reads
/// of the same ARN are unmoved.
#[tokio::test]
async fn the_v1_cluster_reads_refuse_every_serverless_form_cluster_arn() {
    // The sentence is a requirement of this refusal, so the rows assert it as
    // written out above and this ONE assertion holds the service's constants to it.
    assert_eq!(
        PROVISIONED_ONLY_MESSAGE, NOT_FOR_SERVERLESS.2,
        "the serverless sentence must stay the one AWS answers, got \
         {PROVISIONED_ONLY_MESSAGE:?}"
    );
    assert_eq!(
        RESOURCE_NOT_FOUND_MESSAGE, REPORTED_ABSENT.2,
        "the not-found sentence must stay the one AWS answers, got \
         {RESOURCE_NOT_FOUND_MESSAGE:?}"
    );

    let emulator = Emulator::new();
    // A serverless cluster this endpoint really holds, settled, so one row carries
    // the ARN of a LIVE serverless cluster. Nothing waits out the activation span:
    // the instant it comes due is a stored field, so the suite writes it to `now`
    // and the next read materialises the transition.
    let live_serverless = emulator
        .create_serverless_ok(
            "api-version-serverless",
            &[vec!["subnet-0a1b2c3d", "subnet-1a2b3c4d"]],
            None,
        )
        .await;
    hold_until(
        &emulator,
        Owed::ClusterActivation(&live_serverless),
        Duration::ZERO,
    );
    let settled = emulator.describe_v2(&live_serverless).await;
    assert_eq!(
        (settled.status, settled.at("/clusterInfo/state").as_str()),
        (200, Some("ACTIVE")),
        "case \"a live serverless cluster\": expected DescribeClusterV2 to serve it, got {} {}",
        settled.status,
        settled.body
    );

    // Each row is a serverless-form ARN: the live cluster's own, and forms nothing
    // was ever created under — the marker's generation and the identifier's case
    // being what the rows vary, since the LETTER is what says the cluster kind.
    let rows: Vec<(String, String)> = vec![
        ("the live serverless cluster's own ARN".to_string(), live_serverless.clone()),
        (
            "a serverless-form ARN never created".to_string(),
            cluster_arn("never-created", "11111111-2222-4333-8444-555555555555-s2"),
        ),
        (
            "the first serverless generation, never created".to_string(),
            cluster_arn("never-created", "11111111-2222-4333-8444-555555555555-s1"),
        ),
        (
            "a later serverless generation, never created".to_string(),
            cluster_arn("never-created", "99999999-8888-4777-8666-555555555555-s7"),
        ),
        (
            "an upper-case identifier, never created".to_string(),
            cluster_arn("never-created", "AAAAAAAA-BBBB-4CCC-8DDD-EEEEEEEEEEEE-s2"),
        ),
        (
            "a name of digits and hyphens, never created".to_string(),
            cluster_arn("0-1-2-3", "11111111-2222-4333-8444-555555555555-s3"),
        ),
    ];

    for (case, arn) in &rows {
        for (reader, reply) in [
            ("DescribeCluster", emulator.describe(arn).await),
            ("ListClusterOperations", list_operations(&emulator, arn).await),
        ] {
            assert_eq!(
                facets(&reply),
                NOT_FOR_SERVERLESS,
                "case {case:?}/{reader}: expected {NOT_FOR_SERVERLESS:?}, got {} {}",
                reply.status,
                reply.body
            );
        }
    }

    // The decision is the API VERSION's: the V2 reads of the SAME ARNs answer about
    // the resource instead — the live cluster is served as the serverless cluster it
    // is, and an ARN nothing was created under is reported absent.
    let v2 = emulator.describe_v2(&live_serverless).await;
    assert_eq!(
        (
            v2.status,
            v2.at("/clusterInfo/state").as_str(),
            v2.at("/clusterInfo/clusterType").as_str(),
        ),
        (200, Some("ACTIVE"), Some("SERVERLESS")),
        "case \"the live serverless cluster's own ARN\"/DescribeClusterV2: expected the \
         serverless cluster to be served, got {} {}",
        v2.status,
        v2.body
    );
    assert_eq!(
        v2.at("/clusterInfo/currentVersion").clone(),
        settled.at("/clusterInfo/currentVersion").clone(),
        "case \"the live serverless cluster's own ARN\": the refused V1 reads must have left \
         its version where it was, got {}",
        v2.body
    );
    let v2_operations = list_operations_v2(&emulator, &live_serverless).await;
    assert_eq!(
        v2_operations.status, 200,
        "case \"the live serverless cluster's own ARN\"/ListClusterOperationsV2: expected the \
         listing to be served, got {} {}",
        v2_operations.status, v2_operations.body
    );
    let absent_v2 = emulator
        .describe_v2(&cluster_arn(
            "never-created",
            "11111111-2222-4333-8444-555555555555-s2",
        ))
        .await;
    assert_eq!(
        facets(&absent_v2),
        REPORTED_ABSENT,
        "case \"a serverless-form ARN never created\"/DescribeClusterV2: expected \
         {REPORTED_ABSENT:?}, got {} {}",
        absent_v2.status,
        absent_v2.body
    );

    // CONTROL, the other side of the rule: a PROVISIONED-form ARN keeps each V1
    // reader's own answers — the not-found refusal for one that resolves to nothing,
    // and the cluster itself for one that does.
    let ghost = cluster_arn("never-created", "11111111-2222-4333-8444-555555555555-1");
    for (reader, reply) in [
        ("DescribeCluster", emulator.describe(&ghost).await),
        ("ListClusterOperations", list_operations(&emulator, &ghost).await),
    ] {
        assert_eq!(
            facets(&reply),
            REPORTED_ABSENT,
            "case \"a provisioned-form ARN never created\"/{reader}: expected \
             {REPORTED_ABSENT:?}, got {} {}",
            reply.status,
            reply.body
        );
    }
    let provisioned = emulator
        .create_ok(&ClusterRequest::named("api-version-provisioned"))
        .await;
    poll_until_active(&emulator, &provisioned, "the provisioned cluster").await;
    let described = emulator.describe(&provisioned).await;
    assert_eq!(
        (described.status, described.at("/clusterInfo/state").as_str()),
        (200, Some("ACTIVE")),
        "case \"a live provisioned cluster\"/DescribeCluster: expected the cluster to be \
         served, got {} {}",
        described.status,
        described.body
    );
    let listed = list_operations(&emulator, &provisioned).await;
    assert_eq!(
        listed.status, 200,
        "case \"a live provisioned cluster\"/ListClusterOperations: expected the listing to be \
         served, got {} {}",
        listed.status, listed.body
    );
}
