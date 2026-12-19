// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the identifiers a retrieved log record names its log group and log
//! stream by — the `@logGroupId` and `@logStreamId` entries of `GetLogRecord`'s `logRecord`.
//!
//! RULE: each of those two fields carries the service's own IDENTIFIER for the resource, not its
//! ARN: the ARN of a log group and of a log stream is what the ARN-valued members of this API
//! carry, while these fields name the same resources by an opaque id a reader round-trips rather
//! than parses. So the value states nothing a caller could build an ARN from, and what it has to
//! be is stable (the same resource reads the same id on every retrieval, so records can be keyed
//! on it), unique (two resources never share one) and the same whichever record of that resource
//! is retrieved.
//!
//! The table spans what the rule generalises over: several log groups, several streams of one
//! group, a stream name reused under two groups, more than one record of one stream, and
//! retrievals repeated so a value that moved between reads cannot pass.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde_json::json;

use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::QUERY_STATUS_COMPLETE;

use crate::harness::{base_ms, batch, now_ms, Logs, REGION};

/// The operations under test.
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";
const RECORD: &str = "GetLogRecord";

/// The two fields the rule is about.
const LOG_GROUP_ID: &str = "@logGroupId";
const LOG_STREAM_ID: &str = "@logStreamId";

/// How often, and for how long, a case looks again for the status the clock carries a started
/// query to.
const POLL_INTERVAL: Duration = Duration::from_millis(25);
const POLL_ATTEMPTS: usize = 400;

/// The groups and the streams of each the records are retrieved from: two groups, one of them
/// holding two streams, and a stream name that stands under BOTH groups — so a pair of
/// resources differing in one part of their identity is a row of the table.
fn groups_and_streams() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        ("/records/ids-a", vec!["shared", "only-under-a"]),
        ("/records/ids-b", vec!["shared"]),
    ]
}

/// Every record of `group`/`stream`, retrieved through `GetLogRecord` from the `@ptr` an
/// Insights run reported for it.
async fn records(logs: &Logs, case: &str, group: &str) -> Vec<BTreeMap<String, String>> {
    let base = base_ms() / 1_000 * 1_000;
    let started = logs
        .ok(
            START,
            &json!({
                "logGroupName": group,
                "startTime": base / 1_000 - 60,
                "endTime": now_ms() / 1_000 + 60,
                "queryString": "fields @ptr, @logStream",
            }),
        )
        .await;
    let query_id = started["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: StartQuery answers a queryId, got {started}"))
        .to_string();
    let mut rows: Vec<BTreeMap<String, String>> = Vec::new();
    for _ in 0..POLL_ATTEMPTS {
        let answer = logs.ok(RESULTS, &json!({"queryId": &query_id})).await;
        if answer["status"].as_str() == Some(QUERY_STATUS_COMPLETE) {
            rows = answer["results"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case}: a result carries rows, got {answer}"))
                .iter()
                .map(|row| {
                    row.as_array()
                        .unwrap_or_else(|| panic!("case {case}: every row is a list, got {row}"))
                        .iter()
                        .map(|field| {
                            (
                                field["field"].as_str().unwrap_or_default().to_string(),
                                field["value"].as_str().unwrap_or_default().to_string(),
                            )
                        })
                        .collect()
                })
                .collect();
            break;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert!(
        !rows.is_empty(),
        "case {case}: the run over {group} must report the records it holds"
    );

    let mut retrieved: Vec<BTreeMap<String, String>> = Vec::new();
    for row in rows {
        let pointer = row.get("@ptr").cloned().unwrap_or_default();
        let answer = logs
            .ok(RECORD, &json!({"logRecordPointer": pointer}))
            .await;
        let record = answer["logRecord"]
            .as_object()
            .unwrap_or_else(|| panic!("case {case}: GetLogRecord answers a logRecord, got {answer}"))
            .iter()
            .map(|(field, value)| {
                (
                    field.clone(),
                    value.as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        retrieved.push(record);
    }
    retrieved
}

/// The value one record carries for `field`.
fn value(case: &str, record: &BTreeMap<String, String>, field: &str) -> String {
    record
        .get(field)
        .unwrap_or_else(|| panic!("case {case}: a retrieved record carries {field}, got {record:?}"))
        .clone()
}

/// RULE: the two ids are opaque identifiers of the group and the stream — never their ARNs —
/// stable across retrievals, one per resource, and shared by every record of that resource.
#[tokio::test]
async fn a_retrieved_record_names_its_group_and_stream_by_an_opaque_identifier() {
    let logs = Logs::new();
    let base = base_ms() / 1_000 * 1_000;
    for (group, streams) in groups_and_streams() {
        logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
            .await;
        for stream in streams {
            logs.ok(
                "CreateLogStream",
                &json!({"logGroupName": group, "logStreamName": stream}),
            )
            .await;
            // TWO records per stream, so a value that varied per record cannot pass.
            let events: Vec<(i64, String)> = (0..2)
                .map(|index| {
                    (
                        base + 1_000 * index,
                        format!("record {index} of {group}/{stream}"),
                    )
                })
                .collect();
            let events: Vec<(i64, &str)> = events
                .iter()
                .map(|(stamp, message)| (*stamp, message.as_str()))
                .collect();
            logs.ok(
                "PutLogEvents",
                &json!({
                    "logGroupName": group,
                    "logStreamName": stream,
                    "logEvents": batch(&events),
                }),
            )
            .await;
        }
    }

    // (group, stream) -> the id each record of it reported, so one resource's id is read off
    // every record it holds and compared across resources.
    let mut group_ids: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let mut stream_ids: BTreeMap<(&str, String), BTreeSet<String>> = BTreeMap::new();

    for (group, streams) in groups_and_streams() {
        let case = group;
        // Retrieved TWICE, so an id that moved between two reads of the same record fails.
        for pass in 0..2 {
            for record in records(&logs, case, group).await {
                let stream = value(case, &record, "@logStream");
                let group_id = value(case, &record, LOG_GROUP_ID);
                let stream_id = value(case, &record, LOG_STREAM_ID);
                assert!(
                    streams.contains(&stream.as_str()),
                    "case {case} pass {pass}: the record names a stream of its group, got \
                     {stream:?}"
                );
                // Opaque: neither id is an ARN, and neither spells the resource it names or
                // where it lives.
                for (field, id) in [(LOG_GROUP_ID, &group_id), (LOG_STREAM_ID, &stream_id)] {
                    assert!(
                        !id.starts_with("arn:") && !id.contains(':'),
                        "case {case} pass {pass}: {field} is an identifier rather than an ARN, \
                         got {id:?}"
                    );
                    for part in [group, stream.as_str(), REGION] {
                        assert!(
                            !id.contains(part),
                            "case {case} pass {pass}: {field} states no part of what it names, \
                             got {id:?} carrying {part:?}"
                        );
                    }
                    assert!(
                        !id.is_empty(),
                        "case {case} pass {pass}: {field} carries an identifier, got {id:?}"
                    );
                }
                group_ids.entry(group).or_default().insert(group_id);
                stream_ids
                    .entry((group, stream))
                    .or_default()
                    .insert(stream_id);
            }
        }
    }

    // STABLE: every record of one group reported one group id, and every record of one stream
    // one stream id — across both passes.
    for (group, ids) in &group_ids {
        assert_eq!(
            ids.len(),
            1,
            "case {group}: every record of one log group reports one id, got {ids:?}"
        );
    }
    for ((group, stream), ids) in &stream_ids {
        assert_eq!(
            ids.len(),
            1,
            "case {group}/{stream}: every record of one log stream reports one id, got {ids:?}"
        );
    }

    // UNIQUE: two log groups never share an id, two streams never share one — including the
    // stream name that stands under both groups — and a group's id is never a stream's.
    let distinct_groups: BTreeSet<&String> = group_ids.values().filter_map(|ids| ids.iter().next()).collect();
    assert_eq!(
        distinct_groups.len(),
        group_ids.len(),
        "case the account's groups: each log group has an id of its own, got {group_ids:?}"
    );
    let distinct_streams: BTreeSet<&String> =
        stream_ids.values().filter_map(|ids| ids.iter().next()).collect();
    assert_eq!(
        distinct_streams.len(),
        stream_ids.len(),
        "case the account's streams: each log stream has an id of its own, got {stream_ids:?}"
    );
    for stream_id in &distinct_streams {
        assert!(
            !distinct_groups.contains(stream_id),
            "case the two kinds: a stream's id is never a group's, got {stream_id:?}"
        );
    }
}

/// The record's ARN-free ids stand beside the fields that DO name the resources a caller can
/// address: the stream's own name and the account-qualified log group.
#[tokio::test]
async fn the_identifiers_stand_beside_the_fields_that_name_the_resources() {
    let logs = Logs::new();
    const GROUP: &str = "/records/ids-beside";
    const STREAM: &str = "beside";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": GROUP, "logStreamName": STREAM}),
    )
    .await;
    let base = base_ms() / 1_000 * 1_000;
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": GROUP,
            "logStreamName": STREAM,
            "logEvents": batch(&[(base, "one record")]),
        }),
    )
    .await;

    let case = "one record";
    let retrieved = records(&logs, case, GROUP).await;
    let record = retrieved
        .first()
        .unwrap_or_else(|| panic!("case {case}: the group holds a record"));
    assert_eq!(
        value(case, record, "@logStream"),
        STREAM,
        "case {case}: @logStream names the stream, got {record:?}"
    );
    assert_eq!(
        value(case, record, "@log"),
        format!("{}:{GROUP}", ::engine::emulator_account_id()),
        "case {case}: @log is the account-qualified log group, got {record:?}"
    );
    for field in [LOG_GROUP_ID, LOG_STREAM_ID] {
        let id = value(case, record, field);
        assert_ne!(
            id, STREAM,
            "case {case}: {field} is an identifier rather than the stream's name, got {id:?}"
        );
        assert_ne!(
            id, GROUP,
            "case {case}: {field} is an identifier rather than the group's name, got {id:?}"
        );
    }
}
