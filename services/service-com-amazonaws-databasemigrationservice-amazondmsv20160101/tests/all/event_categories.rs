// SPDX-License-Identifier: CC0-1.0

//! `DescribeEventCategories` over the real wire path (`POST /` with
//! `X-Amz-Target: AmazonDMSv20160101.DescribeEventCategories`).
//!
//! The rules under test:
//!
//! 1. The report lists one group per DMS source type that generates events — "lists categories
//!    for all event source types, or, if specified, for a specified source type" — and a
//!    request that names a `SourceType` is answered with that one type's group, identical to
//!    the group the unnarrowed report listed it as.
//! 2. What the report lists for a source type is a fact about that type: every category it
//!    lists under a type is one `CreateEventSubscription` accepts for a subscription of that
//!    type, and the subscription stores exactly the categories it was given.
//! 3. A `SourceType` outside the pair DMS announces is refused as a value the service will
//!    not accept — DMS's own sentence under its parameter-value code — not answered with an
//!    empty list.
//! 4. The report publishes no filter name, so any `Filters` entry is refused as an
//!    unrecognized filter name.
//! 5. The report is a read: two calls in a row answer the same thing, and asking for the
//!    categories leaves no subscription on the account.
//!
//! The rows span what the rules generalise over: which source type the request names (each
//! published one, none, and values outside the pair — unknown text, a type another member's doc
//! names, a differently cased spelling and a blank), which category of which type's catalog a
//! create asks for, and which filter name a request carries.

use serde_json::{json, Value};
use service_com_amazonaws_databasemigrationservice_amazondmsv20160101::state::{
    EVENT_CATEGORY_GROUPS, INVALID_EVENT_SOURCE_TYPE_MESSAGE,
};

use crate::migration_task_slice::{error_code, text, Emulator, ACCOUNT, REGION};

/// The error code a value this service will not accept is refused with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The groups `DescribeEventCategories` reports for `body`, asserting a 200.
async fn groups(emulator: &Emulator, case: &str, body: &Value) -> Vec<Value> {
    emulator
        .ok(case, "DescribeEventCategories", body)
        .await
        .pointer("/EventCategoryGroupList")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `SourceType` of every group in `reported`, in the order the report listed them.
fn source_types(reported: &[Value]) -> Vec<String> {
    reported
        .iter()
        .map(|group| text(group, "/SourceType"))
        .collect()
}

/// The `EventCategories` the group of `source_type` carries in `reported`.
fn categories_of(reported: &[Value], source_type: &str) -> Vec<String> {
    reported
        .iter()
        .find(|group| text(group, "/SourceType") == source_type)
        .and_then(|group| group.pointer("/EventCategories"))
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| entry.as_str().unwrap_or("<not a string>").to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// An Amazon SNS topic ARN in the Region every case signs for, which is what a subscription's
/// delivery target has to be written as.
fn topic_arn(topic: &str) -> String {
    format!("arn:aws:sns:{REGION}:{ACCOUNT}:{topic}")
}

#[tokio::test]
async fn the_report_lists_one_group_per_source_type_and_narrows_to_the_one_asked_for() {
    let emulator = Emulator::new();

    let all = groups(&emulator, "every source type", &json!({})).await;

    // The two types the member doc publishes, in the order it announces them:
    // "Valid values: replication-instance | replication-task"
    // (`DescribeEventCategoriesMessage$SourceType`).
    assert_eq!(
        source_types(&all),
        vec!["replication-instance", "replication-task"],
        "case \"every source type\": expected a group per published source type, got {all:?}"
    );

    // A few entries of the published tables, to pin which type each category belongs to rather
    // than only that the report echoes some catalog: a replication instance's storage and
    // failover events are its own, and a replication task's state change is the task's.
    for (source_type, expected, absent) in [
        ("replication-instance", "low storage", "state change"),
        ("replication-instance", "failover", "state change"),
        ("replication-task", "state change", "low storage"),
        ("replication-task", "configuration change", "failover"),
    ] {
        let listed = categories_of(&all, source_type);
        assert!(
            listed.iter().any(|category| category.as_str() == expected),
            "case {source_type:?}: expected {expected:?} among the categories of \
             {source_type:?}, got {listed:?}"
        );
        assert!(
            !listed.iter().any(|category| category.as_str() == absent),
            "case {source_type:?}: expected {absent:?} to belong to the other source type, \
             got {listed:?}"
        );
    }

    // Narrowed to one type, the report answers with that type's group and nothing else — the
    // very group the unnarrowed report listed it as.
    for (source_type, _) in EVENT_CATEGORY_GROUPS {
        let narrowed = groups(
            &emulator,
            source_type,
            &json!({ "SourceType": source_type }),
        )
        .await;
        let expected: Vec<Value> = all
            .iter()
            .filter(|group| text(group, "/SourceType") == *source_type)
            .cloned()
            .collect();
        assert_eq!(
            narrowed, expected,
            "case {source_type:?}: expected the narrowed report to carry only that type's \
             group, got {narrowed:?}"
        );
    }

    // Reporting only: a second call answers the same thing, and nothing on the account was
    // created by asking.
    let again = groups(&emulator, "a second reading", &json!({})).await;
    assert_eq!(
        again, all,
        "case \"a second reading\": expected the catalog to read the same twice, got {again:?}"
    );
    let (status, response) = emulator
        .call("DescribeEventSubscriptions", &json!({}))
        .await;
    assert_eq!(
        (status, response.pointer("/EventSubscriptionsList").cloned()),
        (200, Some(json!([]))),
        "case \"a second reading\": expected the account to hold no subscription, got {status} \
         {response}"
    );
}

#[tokio::test]
async fn each_source_type_publishes_exactly_the_categories_dms_announces_in_its_order() {
    let emulator = Emulator::new();
    let all = groups(&emulator, "the published catalog", &json!({})).await;

    // The categories DMS publishes per resource type, in the order it publishes them, from
    // the DMS event-category tables. The rows span both published source types.
    for (source_type, published) in [
        (
            "replication-instance",
            vec![
                "deletion",
                "low storage",
                "failure",
                "configuration change",
                "creation",
                "maintenance",
                "failover",
            ],
        ),
        (
            "replication-task",
            vec![
                "configuration change",
                "creation",
                "deletion",
                "failure",
                "state change",
            ],
        ),
    ] {
        let listed = categories_of(&all, source_type);
        assert_eq!(
            listed, published,
            "case {source_type:?}: expected exactly the categories DMS publishes for the \
             type, in its order, got {listed:?}"
        );
    }

    // The same catalog is what a subscription is read against, so a category the type does
    // not publish cannot be subscribed to. The rows span the categories a sorted superset
    // would have added for a replication instance and one that belongs to the other type.
    for (case, source_type, category) in [
        (
            "a category of no DMS resource type",
            "replication-instance",
            "availability",
        ),
        (
            "a second category of no DMS resource type",
            "replication-instance",
            "security patch",
        ),
        (
            "a category of the other source type",
            "replication-instance",
            "state change",
        ),
        (
            "an instance category asked for a task",
            "replication-task",
            "low storage",
        ),
    ] {
        assert!(
            !categories_of(&all, source_type).contains(&category.to_string()),
            "case {case:?}: expected {category:?} not to be published for {source_type:?}"
        );
        let (status, response) = emulator
            .call(
                "CreateEventSubscription",
                &json!({
                    "SubscriptionName": format!("es-{}", category.replace(' ', "-")),
                    "SnsTopicArn": topic_arn("es-topic"),
                    "SourceType": source_type,
                    "EventCategories": [category],
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (
                400,
                "ResourceNotFoundFault".to_string(),
                format!("Category : {category} not found for source type {source_type}")
            ),
            "case {case:?}: expected the unpublished category to be refused, got {status} \
             {response}"
        );
    }
}

#[tokio::test]
async fn every_category_the_report_lists_is_one_the_create_accepts_for_that_type() {
    let emulator = Emulator::new();
    let all = groups(&emulator, "the catalog under test", &json!({})).await;

    for (source_type, _) in EVENT_CATEGORY_GROUPS {
        let listed = categories_of(&all, source_type);
        assert!(
            !listed.is_empty(),
            "case {source_type:?}: expected the report to list categories for the type, got \
             {all:?}"
        );

        // Every category the report listed for the type, in one subscription: the create
        // accepts them all and stores exactly what it was given.
        let name = format!("es-{source_type}");
        let created = emulator
            .ok(
                source_type,
                "CreateEventSubscription",
                &json!({
                    "SubscriptionName": name,
                    "SnsTopicArn": topic_arn("es-topic"),
                    "SourceType": source_type,
                    "EventCategories": listed,
                }),
            )
            .await;
        assert_eq!(
            created.pointer("/EventSubscription/EventCategoriesList"),
            Some(&json!(listed)),
            "case {source_type:?}: expected the subscription to store every category the \
             report listed, got {created}"
        );
    }
}

#[tokio::test]
async fn a_source_type_outside_the_published_pair_is_refused() {
    let emulator = Emulator::new();

    // The rows span how a value falls outside the pair: text that names nothing, a type the
    // OUTPUT shape's own doc mentions but that this report's input doc does not publish, a
    // differently cased spelling of a published one, and a blank.
    for (case, source_type) in [
        ("text that names no DMS resource type", "replication-cluster"),
        ("a type the input doc does not publish", "replication-server"),
        ("a differently cased spelling", "Replication-Instance"),
        ("a blank value", ""),
    ] {
        let (status, response) = emulator
            .call(
                "DescribeEventCategories",
                &json!({ "SourceType": source_type }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (
                400,
                INVALID_PARAMETER_VALUE.to_string(),
                INVALID_EVENT_SOURCE_TYPE_MESSAGE.to_string()
            ),
            "case {case:?}: expected {source_type:?} to be refused, got {status} {response}"
        );
    }
}

#[tokio::test]
async fn any_filter_name_is_refused_because_the_report_publishes_none() {
    let emulator = Emulator::new();

    // The rows span where a caller could have got the name from: a filter name another DMS
    // report publishes, one that reads like the member this report narrows by, and text that
    // names nothing at all.
    for (case, name) in [
        ("a name another report publishes", "event-subscription-id"),
        ("a name shaped like this report's member", "source-type"),
        ("text that names nothing", "not-a-filter"),
    ] {
        let (status, response) = emulator
            .call(
                "DescribeEventCategories",
                &json!({
                    "Filters": [{ "Name": name, "Values": ["replication-instance"] }],
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response), text(&response, "/message")),
            (
                400,
                INVALID_PARAMETER_VALUE.to_string(),
                format!("Unrecognized filter name: {name}")
            ),
            "case {case:?}: expected the filter to be refused, got {status} {response}"
        );
    }
}
