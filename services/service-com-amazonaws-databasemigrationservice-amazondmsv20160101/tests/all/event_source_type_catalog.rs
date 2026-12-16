// SPDX-License-Identifier: CC0-1.0

//! The catalog of event source types this service publishes, and the ONE refusal every
//! operation that reads it answers a value outside that catalog with, over the real wire path
//! (`POST /` with `X-Amz-Target: AmazonDMSv20160101.<Operation>`).
//!
//! The rule under test: a `SourceType` whose value names no entry of the event-source-type
//! catalog DMS publishes is a parameter value this service will not accept, so it is refused
//! with HTTP 400 under the error code DMS states for a value it will not accept
//! (`InvalidParameterValueException`) and the one sentence DMS words for that catalog —
//! whichever operation carried the value and whichever layer read it, and leaving the account
//! exactly as it stood.
//!
//! The code is what this suite is about. An SDK classifies a refusal by its error code and not
//! by its text, so a routine out-of-catalog rejection arriving under a code this service does
//! not use for a rejected value reaches a client as an unknown failure: code branching on the
//! parameter-value code — the code every other refused DMS argument carries, the request
//! boundary's own included
//! (`smithy_query(query="operation",operation="DescribeEventCategories")` declares no
//! operation-specific error, so the code is this service's and not the model's) — never fires.
//!
//! The rows span what the rule generalises over: WHICH operation carries the member (the
//! report that lists what a source type publishes, the create and the modify that subscribe to
//! one, and the report whose member the model types as an enum, so the value is read at the
//! request boundary rather than by a handler) and HOW the value falls outside the catalog
//! (text that names nothing, a resource type of this service that generates no subscribable
//! events, source types named by other parts of the event surface, a published value in the
//! wrong case, one with surrounding space, and a blank).

use serde_json::{json, Value};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::state::{
    EVENT_SOURCE_TYPES, EVENT_SUBSCRIPTION_ACTIVE, EVENT_SUBSCRIPTION_MODIFYING,
    INVALID_EVENT_SOURCE_TYPE_MESSAGE,
};

use crate::event_subscriptions::{described, poll_until_status, published_category, topic_arn};
use crate::migration_task_slice::{error_code, text, Emulator};

/// The error code DMS answers a parameter whose VALUE it will not accept with, which its model
/// declares for no operation at all.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// `(case, value)` for every way a `SourceType` falls outside the published catalog.
///
/// `replication-server` and `security-group` are source types the event surface names
/// elsewhere (`smithy_query(query="doc",shape="EventCategoryGroup",member="SourceType")`), so
/// they are the rows a caller is likeliest to have read somewhere and sent; the rest fall
/// outside by naming nothing, by case and by spacing.
const OUT_OF_CATALOG: &[(&str, &str)] = &[
    ("text that names no DMS resource type", "replication-cluster"),
    ("a resource type that generates no subscribable events", "endpoint"),
    ("a source type the event surface names elsewhere", "replication-server"),
    ("another source type named elsewhere", "security-group"),
    ("an announced type in the wrong case", "Replication-Instance"),
    ("an announced type with surrounding space", " replication-task"),
    ("a blank value", ""),
];

/// Assert that `operation` refused `body` as a value this service will not accept, in the one
/// sentence it words for the event-source-type catalog.
async fn assert_out_of_catalog(emulator: &Emulator, case: &str, operation: &str, body: &Value) {
    let (status, response) = emulator.call(operation, body).await;
    assert_eq!(
        (status, error_code(&response), text(&response, "/message")),
        (
            400,
            INVALID_PARAMETER_VALUE.to_string(),
            INVALID_EVENT_SOURCE_TYPE_MESSAGE.to_string()
        ),
        "case {case:?}: expected {operation} to refuse the source type as a value it will not \
         accept, got {status} {response}"
    );
}

#[tokio::test]
async fn every_operation_that_reads_the_catalog_refuses_a_value_outside_it_alike() {
    let emulator = Emulator::new();

    for (case, source_type) in OUT_OF_CATALOG {
        // The report that lists what a source type publishes: its handler reads the member,
        // which the model types as a plain string.
        assert_out_of_catalog(
            &emulator,
            &format!("{case} on the category report"),
            "DescribeEventCategories",
            &json!({ "SourceType": source_type }),
        )
        .await;

        // The create: the same catalog, read before anything is stored.
        assert_out_of_catalog(
            &emulator,
            &format!("{case} on the subscription create"),
            "CreateEventSubscription",
            &json!({
                "SubscriptionName": "es-source-type-catalog",
                "SnsTopicArn": topic_arn("es-topic"),
                "SourceType": source_type,
                "EventCategories": ["creation"],
            }),
        )
        .await;

        // The modify, which addresses a subscription that does not exist here: the value is
        // read before the subscription is looked up, so the refusal is the catalog's either
        // way.
        assert_out_of_catalog(
            &emulator,
            &format!("{case} on the subscription modify"),
            "ModifyEventSubscription",
            &json!({
                "SubscriptionName": "es-source-type-catalog",
                "SourceType": source_type,
            }),
        )
        .await;

        // The report whose `SourceType` the model types as an enum, so the request boundary
        // reads the value before any handler runs: one code and one sentence wherever the
        // value was read.
        assert_out_of_catalog(
            &emulator,
            &format!("{case} on the event report"),
            "DescribeEvents",
            &json!({ "SourceType": source_type }),
        )
        .await;
    }

    // Every refusal above left the account as it stood: nothing was subscribed by asking.
    let (status, response) = emulator.call("DescribeEventSubscriptions", &json!({})).await;
    assert_eq!(
        (status, response.pointer("/EventSubscriptionsList").cloned()),
        (200, Some(json!([]))),
        "case \"after the refusals\": expected the account to hold no subscription, got \
         {status} {response}"
    );
}

#[tokio::test]
async fn a_settled_subscription_is_left_as_it_stood_by_an_out_of_catalog_modify() {
    let emulator = Emulator::new();
    let name = "es-source-type-settled";
    let held = EVENT_SOURCE_TYPES[0];
    let category = published_category(held);

    emulator
        .ok(
            "the subscription under test",
            "CreateEventSubscription",
            &json!({
                "SubscriptionName": name,
                "SnsTopicArn": topic_arn("es-topic"),
                "SourceType": held,
                "EventCategories": [category.clone()],
            }),
        )
        .await;
    let settled = poll_until_status(
        &emulator,
        "the subscription under test",
        name,
        EVENT_SUBSCRIPTION_ACTIVE,
    )
    .await;

    for (case, source_type) in OUT_OF_CATALOG {
        assert_out_of_catalog(
            &emulator,
            &format!("{case} against a settled subscription"),
            "ModifyEventSubscription",
            &json!({ "SubscriptionName": name, "SourceType": source_type }),
        )
        .await;
        let after = described(&emulator, case, name).await;
        assert_eq!(
            after, settled,
            "case {case:?}: expected the refused modify to have changed nothing, got {after}"
        );
    }
}

#[tokio::test]
async fn every_announced_source_type_is_accepted_by_each_operation_that_reads_the_catalog() {
    let emulator = Emulator::new();

    for source_type in EVENT_SOURCE_TYPES {
        let category = published_category(source_type);

        // The report answers that one type's group rather than refusing it.
        let reported = emulator
            .ok(
                source_type,
                "DescribeEventCategories",
                &json!({ "SourceType": source_type }),
            )
            .await;
        assert_eq!(
            (
                text(&reported, "/EventCategoryGroupList/0/SourceType"),
                reported
                    .pointer("/EventCategoryGroupList")
                    .and_then(Value::as_array)
                    .map(Vec::len),
            ),
            ((*source_type).to_string(), Some(1)),
            "case {source_type:?}: expected the report to answer that type's group, got \
             {reported}"
        );

        // The create stores it, and the modify re-asks for it on the stored subscription.
        let name = format!("es-announced-{source_type}");
        let created = emulator
            .ok(
                source_type,
                "CreateEventSubscription",
                &json!({
                    "SubscriptionName": name,
                    "SnsTopicArn": topic_arn("es-topic"),
                    "SourceType": source_type,
                    "EventCategories": [category.clone()],
                }),
            )
            .await;
        assert_eq!(
            text(&created, "/EventSubscription/SourceType"),
            (*source_type).to_string(),
            "case {source_type:?}: expected the create to store the announced type, got \
             {created}"
        );

        let modified = emulator
            .ok(
                source_type,
                "ModifyEventSubscription",
                &json!({
                    "SubscriptionName": name,
                    "SourceType": source_type,
                    "EventCategories": [category.clone()],
                }),
            )
            .await;
        assert_eq!(
            (
                text(&modified, "/EventSubscription/SourceType"),
                text(&modified, "/EventSubscription/Status"),
            ),
            (
                (*source_type).to_string(),
                EVENT_SUBSCRIPTION_MODIFYING.to_string()
            ),
            "case {source_type:?}: expected the modify to accept the announced type, got \
             {modified}"
        );
    }
}
