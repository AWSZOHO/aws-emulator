// SPDX-License-Identifier: CC0-1.0

//! The members this service ALWAYS materialises, on every answer that carries the
//! record — not only on a list page.
//!
//! THE RULE UNDER TEST: a record this service reports carries its aggregated health, its
//! tag container and (for a connector) its effective SSM command configuration on EVERY
//! answer that carries that record — whichever operation answers it (a create, an
//! update, an archival, a page of a listing), whatever the record's position on a page,
//! and whether the value is a default, an unset health or an empty container.
//!
//! Grounded in the model: an aggregated status's `healthStatus` targets
//! `ApplicationHealthStatus` / `WaveHealthStatus`
//! (`smithy_query(query="shape",shape="com.amazonaws.mgn#ApplicationAggregatedStatus")`,
//! `…#WaveAggregatedStatus`), a record's `tags` targets `TagsMap`, a map of `@length`
//! 0..50 — so no entries is a legal container rather than no container
//! (`…shape="com.amazonaws.mgn#TagsMap"`) — and a connector's `ssmCommandConfig` targets
//! `ConnectorSsmCommandConfig`, whose `s3OutputEnabled` and `cloudWatchOutputEnabled`
//! are both `@required` while the two destinations are optional
//! (`…shape="com.amazonaws.mgn#ConnectorSsmCommandConfig"`).
//!
//! `list_page_materialised_members.rs` pins the rule over the shape of a PAGE, and
//! `filter_selected_page_members.rs` over the SELECTION a filter makes; this suite pins
//! it over the set of OPERATIONS that answer a record, and over a tag container a caller
//! empties again through the tag API. The assertions the three share are the ones below.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same
//! restJson1 deserialize → handle → serialize path a client drives. The harness (`Mgn`)
//! is the one `application_lifecycle.rs` defines, and the tag calls are the ones
//! `resource_tags.rs` defines.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::application_lifecycle::Mgn;
use crate::resource_tags::{tag_resource, tags, untag_resource};

/// Every value the model's `ApplicationHealthStatus` and `WaveHealthStatus` declare
/// (`smithy_query(query="shape",shape="com.amazonaws.mgn#ApplicationHealthStatus")` and
/// `…#WaveHealthStatus`): both declare the same three.
const HEALTH_VALUES: [&str; 3] = ["HEALTHY", "LAGGING", "ERROR"];

/// The health of a resource none of whose source servers reports a replication problem.
const HEALTHY: &str = "HEALTHY";

/// The command configuration of a connector whose create named none: both `@required`
/// booleans off, neither optional destination named.
pub(crate) fn defaulted_ssm_command_config() -> Value {
    json!({"s3OutputEnabled": false, "cloudWatchOutputEnabled": false})
}

/// The tag container a create request asks for: the map it named, or the empty one.
pub(crate) fn requested_tags(request: &Value) -> Value {
    request.get("tags").cloned().unwrap_or_else(|| json!({}))
}

/// The record carries an aggregated status under `member`, and that status reports a
/// `healthStatus` the model declares — `HEALTHY` for a record aggregating nothing
/// unhealthy.
pub(crate) fn assert_aggregated_health(case: &str, answered_by: &str, member: &str, record: &Value) {
    let status = &record[member];
    assert!(
        status.is_object(),
        "case {case:?}: {answered_by} must report {member} as a structure, got {record:?}"
    );
    let health = status["healthStatus"].as_str();
    assert!(
        health.is_some_and(|health| HEALTH_VALUES.contains(&health)),
        "case {case:?}: {answered_by} must report a {member}.healthStatus the model \
         declares ({HEALTH_VALUES:?}), got {:?}",
        status["healthStatus"]
    );
    assert_eq!(
        health,
        Some(HEALTHY),
        "case {case:?}: {answered_by} aggregates nothing unhealthy, so it must report \
         {HEALTHY}, got {status:?}"
    );
}

/// The record carries its tag container, and it holds exactly `owed`.
pub(crate) fn assert_tag_container(case: &str, answered_by: &str, owed: &Value, record: &Value) {
    assert!(
        record.get("tags").is_some_and(Value::is_object),
        "case {case:?}: {answered_by} must report the tags container (the empty map when \
         the record carries none), got {record:?}"
    );
    assert_eq!(
        record.get("tags"),
        Some(owed),
        "case {case:?}: {answered_by} must report the tag container {owed:?}, got {:?}",
        record.get("tags")
    );
}

/// The record carries exactly the tags `owed`, and NO `tags` member at all when `owed` holds
/// none — the reporting of a kind whose `tags` is one more optional member rather than a
/// container always materialised (see `RemoteSourceActionRecord::tags_shape`).
pub(crate) fn assert_tags_only_when_held(
    case: &str,
    answered_by: &str,
    owed: &Value,
    record: &Value,
) {
    let expected = owed
        .as_object()
        .filter(|pairs| !pairs.is_empty())
        .map(|pairs| Value::Object(pairs.clone()));
    assert_eq!(
        record.get("tags").cloned(),
        expected,
        "case {case:?}: {answered_by} must report the tags {expected:?}, got {:?}",
        record.get("tags")
    );
}

/// The connector carries its effective command configuration, both `@required` booleans
/// included, and it is `owed`.
pub(crate) fn assert_ssm_command_config(
    case: &str,
    answered_by: &str,
    owed: &Value,
    record: &Value,
) {
    let config = &record["ssmCommandConfig"];
    assert!(
        config.is_object(),
        "case {case:?}: {answered_by} must report ssmCommandConfig as a structure, got \
         {record:?}"
    );
    for required in ["s3OutputEnabled", "cloudWatchOutputEnabled"] {
        assert!(
            config[required].is_boolean(),
            "case {case:?}: {answered_by} must report the required {required} as a \
             boolean, got {config:?}"
        );
    }
    assert_eq!(
        config, owed,
        "case {case:?}: {answered_by} must report the effective command configuration \
         {owed:?}, got {config:?}"
    );
}

/// One answer, asserting its status and handing back the parsed body.
pub(crate) async fn answer(
    mgn: &Mgn,
    case: &str,
    operation: &str,
    request: &Value,
    expected: u16,
) -> Value {
    let (status, body) = mgn.call(operation, request).await;
    assert_eq!(
        status, expected,
        "case {case:?}: {operation} expected {expected}, got {status} with {body:?}"
    );
    body
}

/// The items of a 200 list answer.
pub(crate) async fn page(mgn: &Mgn, case: &str, operation: &str, request: &Value) -> Vec<Value> {
    let body = answer(mgn, case, operation, request, 200).await;
    body["items"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: {operation} answered no items: {body:?}"))
}

/// Every page of `operation` at page size `max_results`, following the `nextToken` it
/// issues, with `request` carrying everything else.
pub(crate) async fn every_page(
    mgn: &Mgn,
    case: &str,
    operation: &str,
    request: &Value,
    max_results: usize,
) -> Vec<Value> {
    let mut seen = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut next = request.clone();
        next["maxResults"] = json!(max_results);
        if let Some(token) = token.as_deref() {
            next["nextToken"] = json!(token);
        }
        let body = answer(mgn, case, operation, &next, 200).await;
        let items = body["items"].as_array().cloned().unwrap_or_default();
        assert!(
            items.len() <= max_results,
            "case {case:?}: a page of {max_results} carries at most that many items, got {}",
            items.len()
        );
        seen.extend(items);
        token = body["nextToken"].as_str().map(ToString::to_string);
        if token.is_none() {
            return seen;
        }
    }
}

/// The element of `items` the ARN `arn` addresses — a page's items are addressed by the
/// ARN the record was created with, not by their position.
pub(crate) fn element_by_arn(case: &str, answered_by: &str, items: &[Value], arn: &str) -> Value {
    items
        .iter()
        .find(|item| item["arn"].as_str() == Some(arn))
        .unwrap_or_else(|| {
            panic!("case {case:?}: {answered_by} reported no element for {arn:?}: {items:?}")
        })
        .clone()
}

/// The `arn` of an answered record.
pub(crate) fn arn_of(case: &str, record: &Value) -> String {
    record["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no arn in {record:?}"))
        .to_string()
}

/// The class the tag container spans on a create: no member at all, an explicitly empty
/// map, one pair, several pairs.
fn application_rows() -> Vec<(&'static str, Value)> {
    vec![
        ("no tags member at all", json!({"name": "billing-app"})),
        (
            "an explicitly empty tag map",
            json!({"name": "payments-app", "tags": {}}),
        ),
        (
            "one pair",
            json!({"name": "ledger-app", "description": "one tag", "tags": {"env": "dev"}}),
        ),
        (
            "several pairs",
            json!({
                "name": "reporting-app",
                "tags": {"env": "prod", "team": "migration", "cost-center": "4711"},
            }),
        ),
    ]
}

/// Every operation that answers an application — `CreateApplication`,
/// `UpdateApplication`, `ArchiveApplication` and every way of reaching a
/// `ListApplications` page — reports `applicationAggregatedStatus.healthStatus` and the
/// tag container, for every one of the account's applications.
#[tokio::test]
async fn every_operation_answering_an_application_materialises_health_and_tags() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    // One emulator holding an application of every row, so each listing below is a
    // multi-item page whose elements are addressed by ARN.
    let mut owed: Map<String, Value> = Map::new();
    let mut identifiers: Vec<(&str, String, String)> = Vec::new();
    for (case, request) in application_rows() {
        let created = answer(&mgn, case, "CreateApplication", &request, 201).await;
        let arn = arn_of(case, &created);
        let id = created["applicationID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no applicationID in {created:?}"))
            .to_string();
        assert_aggregated_health(case, "CreateApplication", "applicationAggregatedStatus", &created);
        assert_tag_container(case, "CreateApplication", &requested_tags(&request), &created);
        owed.insert(arn.clone(), requested_tags(&request));
        identifiers.push((case, id, arn));
    }

    // An update answers the record too: the member it did not name must not vanish from
    // the answer.
    for (case, id, arn) in &identifiers {
        let updated = answer(
            &mgn,
            case,
            "UpdateApplication",
            &json!({"applicationID": id, "description": "updated by the rule's test"}),
            200,
        )
        .await;
        assert_aggregated_health(case, "UpdateApplication", "applicationAggregatedStatus", &updated);
        assert_tag_container(case, "UpdateApplication", &owed[arn], &updated);
    }

    // Every way of reaching a page: the whole inventory, the archival filter a
    // console-style enumeration uses, a filter naming the ids, and one page per size
    // from one item up to more than the inventory holds.
    let ids: Vec<String> = identifiers.iter().map(|(_, id, _)| id.clone()).collect();
    let selections = vec![
        ("unfiltered", json!({})),
        ("isArchived=false", json!({"filters": {"isArchived": false}})),
        (
            "filtered by applicationIDs",
            json!({"filters": {"applicationIDs": ids}}),
        ),
    ];
    for (how, request) in selections {
        let mut pages = vec![(how.to_string(), page(&mgn, how, "ListApplications", &request).await)];
        for size in [1usize, 2, identifiers.len(), identifiers.len() + 1] {
            pages.push((
                format!("{how}, pages of {size}"),
                every_page(&mgn, how, "ListApplications", &request, size).await,
            ));
        }
        for (reached, items) in pages {
            assert_eq!(
                items.len(),
                identifiers.len(),
                "case {reached:?}: the listing must carry every application, got {items:?}"
            );
            for (case, _, arn) in &identifiers {
                let item = element_by_arn(case, &reached, &items, arn);
                assert_aggregated_health(
                    case,
                    &format!("ListApplications ({reached})"),
                    "applicationAggregatedStatus",
                    &item,
                );
                assert_tag_container(
                    case,
                    &format!("ListApplications ({reached})"),
                    &owed[arn],
                    &item,
                );
            }
        }
    }

    // An archived application is answered by the archive itself and by the page the
    // archival filter selects.
    for (case, id, arn) in &identifiers {
        let archived = answer(
            &mgn,
            case,
            "ArchiveApplication",
            &json!({"applicationID": id}),
            200,
        )
        .await;
        assert_aggregated_health(
            case,
            "ArchiveApplication",
            "applicationAggregatedStatus",
            &archived,
        );
        assert_tag_container(case, "ArchiveApplication", &owed[arn], &archived);
    }
    let items = page(
        &mgn,
        "isArchived=true",
        "ListApplications",
        &json!({"filters": {"isArchived": true}}),
    )
    .await;
    for (case, _, arn) in &identifiers {
        let item = element_by_arn(case, "ListApplications (isArchived=true)", &items, arn);
        assert_aggregated_health(
            case,
            "ListApplications (isArchived=true)",
            "applicationAggregatedStatus",
            &item,
        );
        assert_tag_container(case, "ListApplications (isArchived=true)", &owed[arn], &item);
    }
}

/// A tag container a caller fills and then empties again through the tag API is still a
/// container: the record's own reader reports the pairs it holds, and the EMPTY map once
/// the last pair is removed.
#[tokio::test]
async fn a_tag_container_emptied_through_the_tag_api_is_still_reported() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    let rows: Vec<(&str, Value, BTreeMap<String, String>)> = vec![
        (
            "created with no tags, then one pair written",
            json!({"name": "first-app"}),
            tags(&[("env", "dev")]),
        ),
        (
            "created with one pair, then several written",
            json!({"name": "second-app", "tags": {"env": "dev"}}),
            tags(&[("team", "migration"), ("cost-center", "4711")]),
        ),
        (
            "created with several pairs, then one more written",
            json!({"name": "third-app", "tags": {"env": "prod", "team": "network"}}),
            tags(&[("stage", "pilot")]),
        ),
    ];

    for (case, request, written) in rows {
        let created = answer(&mgn, case, "CreateApplication", &request, 201).await;
        let arn = arn_of(case, &created);

        let (status, body) = tag_resource(&mgn, &arn, &written).await;
        assert_eq!(
            status, 204,
            "case {case:?}: TagResource expected 204, got {status} with {body:?}"
        );

        // What the record carries now: the pairs the create named, plus the written ones.
        let mut held: BTreeMap<String, String> = requested_tags(&request)
            .as_object()
            .expect("the create's tags are a map")
            .iter()
            .map(|(key, value)| {
                (
                    key.clone(),
                    value
                        .as_str()
                        .unwrap_or_else(|| panic!("case {case:?}: tag {key:?} is not a string"))
                        .to_string(),
                )
            })
            .collect();
        held.extend(written.clone());

        let items = page(&mgn, case, "ListApplications", &json!({})).await;
        let item = element_by_arn(case, "ListApplications after the tag write", &items, &arn);
        assert_tag_container(
            case,
            "ListApplications after the tag write",
            &json!(held),
            &item,
        );

        // Remove every key: the container stays, now empty.
        let keys: Vec<String> = held.keys().cloned().collect();
        let (status, body) = untag_resource(&mgn, &arn, &keys).await;
        assert_eq!(
            status, 204,
            "case {case:?}: UntagResource expected 204, got {status} with {body:?}"
        );
        let items = page(&mgn, case, "ListApplications", &json!({})).await;
        let item = element_by_arn(case, "ListApplications after the removal", &items, &arn);
        assert_tag_container(
            case,
            "ListApplications after the removal",
            &json!({}),
            &item,
        );
        assert_aggregated_health(
            case,
            "ListApplications after the removal",
            "applicationAggregatedStatus",
            &item,
        );
    }
}

/// Every operation that answers a wave — `CreateWave`, `ArchiveWave`, `UnarchiveWave`
/// and a `ListWaves` page — reports `waveAggregatedStatus.healthStatus` and the tag
/// container, under the same rule the application answers follow.
#[tokio::test]
async fn every_operation_answering_a_wave_materialises_health_and_tags() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    let rows = vec![
        ("no tags member at all", json!({"name": "first-wave"})),
        (
            "an explicitly empty tag map",
            json!({"name": "second-wave", "tags": {}}),
        ),
        (
            "several pairs",
            json!({"name": "third-wave", "tags": {"env": "dev", "team": "migration"}}),
        ),
    ];

    let mut owed: Map<String, Value> = Map::new();
    let mut identifiers: Vec<(&str, String, String)> = Vec::new();
    for (case, request) in rows {
        let created = answer(&mgn, case, "CreateWave", &request, 201).await;
        let arn = arn_of(case, &created);
        let id = created["waveID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no waveID in {created:?}"))
            .to_string();
        assert_aggregated_health(case, "CreateWave", "waveAggregatedStatus", &created);
        assert_tag_container(case, "CreateWave", &requested_tags(&request), &created);
        owed.insert(arn.clone(), requested_tags(&request));
        identifiers.push((case, id, arn));
    }

    for (case, id, arn) in &identifiers {
        for (operation, expected_archived) in [("ArchiveWave", true), ("UnarchiveWave", false)] {
            let answered = answer(&mgn, case, operation, &json!({"waveID": id}), 200).await;
            assert_eq!(
                answered["isArchived"].as_bool(),
                Some(expected_archived),
                "case {case:?}: {operation} must report isArchived {expected_archived}, got \
                 {answered:?}"
            );
            assert_aggregated_health(case, operation, "waveAggregatedStatus", &answered);
            assert_tag_container(case, operation, &owed[arn], &answered);
        }
    }

    for size in [1usize, 2, identifiers.len(), identifiers.len() + 1] {
        let reached = format!("pages of {size}");
        let items = every_page(&mgn, &reached, "ListWaves", &json!({}), size).await;
        assert_eq!(
            items.len(),
            identifiers.len(),
            "case {reached:?}: the listing must carry every wave, got {items:?}"
        );
        for (case, _, arn) in &identifiers {
            let item = element_by_arn(case, &reached, &items, arn);
            assert_aggregated_health(
                case,
                &format!("ListWaves ({reached})"),
                "waveAggregatedStatus",
                &item,
            );
            assert_tag_container(case, &format!("ListWaves ({reached})"), &owed[arn], &item);
        }
    }
}

/// The command configurations a `CreateConnector` request can ask for: none at all, both
/// flags off explicitly, one destination, both destinations. The effective configuration
/// of a create that named none is the defaulted one.
fn connector_rows() -> Vec<(&'static str, Value)> {
    vec![
        (
            "no ssmCommandConfig member at all",
            json!({"name": "implicit", "ssmInstanceID": "mi-00000000000000001"}),
        ),
        (
            "both flags off explicitly",
            json!({
                "name": "explicit-off",
                "ssmInstanceID": "mi-00000000000000002",
                "ssmCommandConfig": {"s3OutputEnabled": false, "cloudWatchOutputEnabled": false},
            }),
        ),
        (
            "the S3 destination only",
            json!({
                "name": "s3-only",
                "ssmInstanceID": "i-0123456789abcdefg",
                "ssmCommandConfig": {
                    "s3OutputEnabled": true,
                    "outputS3BucketName": "migration-logs",
                    "cloudWatchOutputEnabled": false,
                },
                "tags": {"env": "dev"},
            }),
        ),
        (
            "both destinations named",
            json!({
                "name": "both-on",
                "ssmInstanceID": "i-A1b2C3d4E5f6G7h8I",
                "ssmCommandConfig": {
                    "s3OutputEnabled": true,
                    "outputS3BucketName": "migration-logs",
                    "cloudWatchOutputEnabled": true,
                    "cloudWatchLogGroupName": "/mgn/connector",
                },
            }),
        ),
    ]
}

/// `CreateConnector` and every way of reaching a `ListConnectors` page report the
/// connector's effective `ssmCommandConfig` — the defaulted structure when the create
/// named none — and its tag container.
#[tokio::test]
async fn every_operation_answering_a_connector_materialises_its_command_config() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    let mut owed: Map<String, Value> = Map::new();
    let mut identifiers: Vec<(&str, String, String)> = Vec::new();
    for (case, request) in connector_rows() {
        let created = answer(&mgn, case, "CreateConnector", &request, 201).await;
        let arn = arn_of(case, &created);
        let id = created["connectorID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no connectorID in {created:?}"))
            .to_string();
        let config = request
            .get("ssmCommandConfig")
            .cloned()
            .unwrap_or_else(defaulted_ssm_command_config);
        assert_ssm_command_config(case, "CreateConnector", &config, &created);
        assert_tag_container(case, "CreateConnector", &requested_tags(&request), &created);
        owed.insert(
            arn.clone(),
            json!({"ssmCommandConfig": config, "tags": requested_tags(&request)}),
        );
        identifiers.push((case, id, arn));
    }

    let ids: Vec<String> = identifiers.iter().map(|(_, id, _)| id.clone()).collect();
    let selections = vec![
        ("unfiltered", json!({})),
        (
            "filtered by connectorIDs",
            json!({"filters": {"connectorIDs": ids}}),
        ),
    ];
    for (how, request) in selections {
        let mut pages = vec![(how.to_string(), page(&mgn, how, "ListConnectors", &request).await)];
        for size in [1usize, 2, identifiers.len(), identifiers.len() + 1] {
            pages.push((
                format!("{how}, pages of {size}"),
                every_page(&mgn, how, "ListConnectors", &request, size).await,
            ));
        }
        for (reached, items) in pages {
            assert_eq!(
                items.len(),
                identifiers.len(),
                "case {reached:?}: the listing must carry every connector, got {items:?}"
            );
            for (case, _, arn) in &identifiers {
                let item = element_by_arn(case, &reached, &items, arn);
                assert_ssm_command_config(
                    case,
                    &format!("ListConnectors ({reached})"),
                    &owed[arn]["ssmCommandConfig"],
                    &item,
                );
                assert_tag_container(
                    case,
                    &format!("ListConnectors ({reached})"),
                    &owed[arn]["tags"],
                    &item,
                );
            }
        }
    }
}
