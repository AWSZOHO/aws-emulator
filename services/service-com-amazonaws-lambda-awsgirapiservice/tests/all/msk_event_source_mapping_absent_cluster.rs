// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for an event source mapping onto an Amazon MSK CLUSTER that does not
//! exist.
//!
//! RULE: a source Lambda has to read an address off before it can connect to it at all — an
//! Amazon MSK cluster, whose bootstrap brokers it reads off the cluster — has to EXIST, so
//! `CreateEventSourceMapping` naming a cluster the service that owns clusters does not hold is
//! refused with the modelled `ResourceNotFoundException` (HTTP 404), persisting no mapping,
//! and the refusal names the kind of resource that is missing and the ARN the request carried.
//! It is the same rule the sibling suite pins for an Amazon MQ broker
//! (`tests/all/event_source_mapping_request_rules.rs`), which words the sentence with the
//! request MEMBER instead, as that source was observed answering it.
//!
//! The cluster is resolved out of the store of the service that OWNS clusters, mounted beside
//! Lambda on ONE engine — every cluster here is created through Amazon MSK's own
//! `CreateCluster` — so what the gate reads is the record that service persisted and not a copy.
//!
//! The rows differ along what the rule generalises over: whether the ARN names a cluster that
//! service holds, the Region it carries, the id segment of its resource field, and the resource
//! type inside the same vendor (a VPC connection, the other form `EventSourceArn` admits for
//! Apache Kafka, which is not a cluster and is not held to one existing here).

use std::sync::Arc;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{
    create_function, create_mapping, create_request, get_mapping, list_mappings, router_on,
};
use crate::msk_event_source_mapping_delivery::given_cluster;

/// The wire code of the modelled 404 a source resource that does not exist is refused with.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The Region these suites address, which is the Region every cluster below is created in.
const REGION: &str = "us-east-1";

/// The account this emulator serves, which every ARN it mints carries.
const ACCOUNT: &str = "000000000000";

/// The function every mapping of this suite would invoke.
const FUNCTION: &str = "msk-absent-cluster-fn";

/// The topics a mapping onto a cluster states, "the name of the Kafka topic".
const TOPIC: &str = "order-events";

/// Lambda and Amazon MSK over ONE shared engine: the mapping's event source is a cluster, and
/// clusters live in that service's own store, so the gate resolves the cluster in the service
/// that owns it — the shape `core/router/src/lib.rs` mounts them in.
fn emulator(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = router_on(engine);
    router.register_service(
        service_com_amazonaws_kafka_kafka::EmulatedService::new(Arc::clone(engine)),
    );
    router
}

/// How Lambda words the refusal of a mapping onto a cluster that does not exist: the kind of
/// resource that is missing and the cluster ARN the request carried, which is the one variable
/// part of the sentence.
fn absent_cluster_refusal(cluster_arn: &str) -> String {
    format!("The cluster resource: {cluster_arn} you requested does not exist.")
}

/// A well-formed cluster ARN of this emulator's own spelling, for a cluster of `name` nothing
/// created: `arn:aws:kafka:<region>:<account>:cluster/<name>/<uuid>-<n>`, the shape "Amazon
/// Managed Streaming for Apache Kafka – The ARN of the cluster" is written in.
fn cluster_arn(region: &str, account: &str, name: &str) -> String {
    format!("arn:aws:kafka:{region}:{account}:cluster/{name}/11111111-2222-3333-4444-555555555555-1")
}

/// The message a refusal carries, under either spelling of the member.
fn refusal_message(answer: &crate::event_source_mappings::Answer) -> Option<String> {
    answer.string("message").or_else(|| answer.string("Message"))
}

/// RULE: a mapping is wired to an Amazon MSK cluster only when the service that owns clusters
/// holds the cluster the `EventSourceArn` names; one it does not hold is the modelled
/// not-found and leaves no mapping behind, and the cluster it does hold is mapped and reads
/// back.
///
/// One row per form of the value the rule generalises over.
#[tokio::test]
async fn a_mapping_onto_a_cluster_takes_a_cluster_that_exists() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = emulator(&engine);
    create_function(&router, FUNCTION).await;
    let held = given_cluster(&router, "the cluster Amazon MSK holds", "msk-absent-cluster").await;

    // (case, the `EventSourceArn`, the refusal expected — `None` for a value this gate admits)
    let rows: Vec<(&str, String, Option<String>)> = vec![
        (
            "a cluster no store holds",
            cluster_arn(REGION, ACCOUNT, "msk-ghost"),
            Some(absent_cluster_refusal(&cluster_arn(
                REGION, ACCOUNT, "msk-ghost",
            ))),
        ),
        (
            "the held cluster's name in another Region",
            cluster_arn("eu-west-1", ACCOUNT, "msk-absent-cluster"),
            Some(absent_cluster_refusal(&cluster_arn(
                "eu-west-1",
                ACCOUNT,
                "msk-absent-cluster",
            ))),
        ),
        (
            // The id segment is part of the cluster's identity, so the same name under
            // another id is a cluster of its own, which nothing created.
            "the held cluster's name under another id",
            format!(
                "arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/msk-absent-cluster/\
                 99999999-8888-7777-6666-555555555555-4"
            ),
            Some(absent_cluster_refusal(&format!(
                "arn:aws:kafka:{REGION}:{ACCOUNT}:cluster/msk-absent-cluster/\
                 99999999-8888-7777-6666-555555555555-4"
            ))),
        ),
        (
            // A VPC connection is the other form the member admits for this vendor, and it is
            // not a cluster: this gate states nothing about it.
            "a kafka vpc connection rather than a cluster",
            format!(
                "arn:aws:kafka:{REGION}:{ACCOUNT}:vpc-connection/msk-absent-cluster/\
                 11111111-2222-3333-4444-555555555555-1"
            ),
            None,
        ),
        ("the cluster Amazon MSK holds", held.clone(), None),
    ];

    let mut accepted: usize = 0;
    for (case, event_source, expected) in rows {
        let created = create_mapping(
            &router,
            &create_request(
                FUNCTION,
                Some(&event_source),
                &json!({ "Topics": [TOPIC], "StartingPosition": "LATEST" }),
            ),
        )
        .await;
        match expected {
            Some(expected) => {
                assert_eq!(
                    (created.status, created.error_code().contains(NOT_FOUND)),
                    (404, true),
                    "case {case:?}: expected the modelled 404 {NOT_FOUND}, got {} {}",
                    created.status,
                    created.text()
                );
                assert_eq!(
                    refusal_message(&created).as_deref(),
                    Some(expected.as_str()),
                    "case {case:?}: expected the message {expected:?}, got {}",
                    created.text()
                );
            }
            None => {
                assert_eq!(
                    created.status,
                    202,
                    "case {case:?}: expected the mapping to be created, got {} {}",
                    created.status,
                    created.text()
                );
                accepted += 1;
                let uuid = created
                    .string("UUID")
                    .unwrap_or_else(|| panic!("case {case:?}: the create answers a UUID"));
                let fetched = get_mapping(&router, &uuid).await;
                assert_eq!(
                    (fetched.status, fetched.string("EventSourceArn")),
                    (200, Some(event_source.clone())),
                    "case {case:?}: the stored mapping reports the source it was created \
                     against, got {} {}",
                    fetched.status,
                    fetched.text()
                );
            }
        }
        // A refused create persists nothing, so the mappings this function holds are exactly
        // the ones the accepted rows made.
        let listed = list_mappings(&router, &format!("FunctionName={FUNCTION}")).await;
        assert_eq!(
            (listed.status, listed.listed_uuids().len()),
            (200, accepted),
            "case {case:?}: expected {accepted} stored mapping(s), got {} {}",
            listed.status,
            listed.text()
        );
    }
}
