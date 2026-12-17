// SPDX-License-Identifier: CC0-1.0

//! What CloudWatch Logs' own reader reports for a log group Cloud Control API provisioned
//! or configured.
//!
//! The rule every case here holds the emulator to: **an `AWS::Logs::LogGroup` Cloud Control
//! API writes is a log group of the CloudWatch Logs service itself — one store, not two —
//! so `logs:DescribeLogGroups` reports it with every member that reader materialises for a
//! group of its own (`logGroupName`, the two ARN spellings, `logGroupClass`,
//! `metricFilterCount`, `storedBytes`, `deletionProtectionEnabled`,
//! `bearerTokenAuthenticationEnabled` and a creation instant), and carries
//! `retentionInDays` exactly when a retention is configured — whichever of the two
//! surfaces configured it.**
//!
//! The rows differ along what the rule generalises over: which properties the desired state
//! carries, which class the group is of, which shape the group's name has, and — for the
//! retention — which patch operation sets it, at each end of the published catalogue and at
//! a value in the middle of it, plus the operation that takes it away again.
//!
//! `native_resource_resolution` holds the neighbouring rule — WHERE a resource of such a
//! type lives — so what is asserted here is what the owning service's own reader REPORTS
//! for one it holds.

use serde_json::{json, Map, Value};

use super::emulator::{text, Emulator, SIGNING_REGION};

/// The type whose resources live in the CloudWatch Logs service's own store.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The retentions a log group may be set to, at the two ends of the catalogue the owning
/// service publishes and one entry inside it that no fixture of this issue cited.
///
/// Catalog source: that service's own published set, read from it rather than restated
/// here, so this suite cannot disagree with the API about what a retention may be.
fn published_retentions() -> (i64, i64, i64) {
    let published =
        ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state::RETENTION_IN_DAYS_VALUES;
    let lowest = i64::from(published[0]);
    let highest = i64::from(published[published.len() - 1]);
    // An entry from the middle of the catalogue, so a case is not only about its bounds.
    let middle = i64::from(published[published.len() / 2]);
    (lowest, middle, highest)
}

/// The entry `logs:DescribeLogGroups` must report for the group called `name`, of `class`
/// and under `retention`.
///
/// Both ARNs are built by the OWNING service's own builder, so a case pins the group the
/// reader reported to the one CloudWatch Logs holds rather than to a string this suite
/// spells.
fn expected_entry(name: &str, class: &str, retention: Option<i64>) -> Value {
    let arn = |wildcard| {
        ::service_com_amazonaws_cloudwatchlogs_logs_20140328::state::log_group_arn(
            SIGNING_REGION,
            name,
            wildcard,
        )
    };
    let mut entry = json!({
        "logGroupName": name,
        "arn": arn(true),
        "logGroupArn": arn(false),
        "logGroupClass": class,
        "metricFilterCount": 0,
        "storedBytes": 0,
        "deletionProtectionEnabled": false,
        "bearerTokenAuthenticationEnabled": false,
    });
    if let Some(days) = retention {
        entry["retentionInDays"] = json!(days);
    }
    entry
}

/// The one entry `logs:DescribeLogGroups` reports under `prefix`, with the creation instant
/// taken off it: a generated instant is the service's own to choose, so what a case asserts
/// about it is that it IS one.
async fn described(emulator: &Emulator, case: &str, prefix: &str) -> Value {
    let described = emulator
        .logs_ok("DescribeLogGroups", json!({ "logGroupNamePrefix": prefix }))
        .await;
    let groups = described["logGroups"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        groups.len(),
        1,
        "case {case:?}: the owning service's reader must report the one group under \
         {prefix:?}, it reported {described:?}"
    );
    let mut entry = groups[0].clone();
    let created = entry["creationTime"].as_i64();
    assert!(
        created.is_some_and(|instant| instant > 0),
        "case {case:?}: expected a generated creation instant, got {:?}",
        entry["creationTime"]
    );
    entry
        .as_object_mut()
        .expect("a log group is reported as an object")
        .remove("creationTime");
    entry
}

/// The desired state `properties` with the group's name added, as a Cloud Control create
/// carries it.
fn desired_state(name: &str, properties: &[(&str, Value)]) -> Value {
    let mut model = Map::new();
    model.insert("LogGroupName".to_string(), json!(name));
    for (property, value) in properties {
        model.insert((*property).to_string(), value.clone());
    }
    Value::Object(model)
}

/// One case of the create table: what the desired state carries and what the owning
/// service's reader must then report for the group it made.
struct Provisioned {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The name the desired state asks for, which is the type's primary identifier.
    name: &'static str,
    /// The properties the desired state carries beyond that name.
    properties: Vec<(&'static str, Value)>,
    /// The class the group is then of.
    class: &'static str,
    /// The retention the group is then under, or `None` for one under none.
    retention: Option<i64>,
}

#[tokio::test]
async fn a_group_cloud_control_provisions_is_reported_by_the_owning_services_reader() {
    let emulator = Emulator::with_cloudwatch_logs();
    let (lowest, middle, highest) = published_retentions();
    // The rows differ along what the desired state carries, the class the group is of and
    // the shape of its name — the reader's projection is of the group's own record, so
    // every row must come back whole.
    let rows = [
        Provisioned {
            case: "no property beyond the identity",
            name: "cc-plain",
            properties: vec![],
            class: "STANDARD",
            retention: None,
        },
        Provisioned {
            case: "a retention at the bottom of the published catalogue",
            name: "cc-retained-low",
            properties: vec![("RetentionInDays", json!(lowest))],
            class: "STANDARD",
            retention: Some(lowest),
        },
        Provisioned {
            case: "a retention at the top of the published catalogue",
            name: "cc-retained-high",
            properties: vec![("RetentionInDays", json!(highest))],
            class: "STANDARD",
            retention: Some(highest),
        },
        Provisioned {
            case: "a class other than the default one",
            name: "cc-infrequent",
            properties: vec![("LogGroupClass", json!("INFREQUENT_ACCESS"))],
            class: "INFREQUENT_ACCESS",
            retention: None,
        },
        Provisioned {
            case: "a tag set, which the reader's projection does not carry",
            name: "cc-tagged",
            properties: vec![("Tags", json!([{ "Key": "team", "Value": "platform" }]))],
            class: "STANDARD",
            retention: None,
        },
        Provisioned {
            case: "a name carrying the path separators a group name may carry",
            name: "/aws-emulator/cc/nested",
            properties: vec![("RetentionInDays", json!(middle))],
            class: "STANDARD",
            retention: Some(middle),
        },
    ];

    for row in &rows {
        let case = row.case;
        // Provisioned through Cloud Control API alone: nothing of this group is ever named
        // to the owning service's own write API.
        let identifier = emulator
            .provision(LOG_GROUP, &desired_state(row.name, &row.properties))
            .await;
        assert_eq!(
            identifier, row.name,
            "case {case:?}: expected the group's own identifier, got {identifier:?}"
        );

        let reported = described(&emulator, case, row.name).await;
        assert_eq!(
            reported,
            expected_entry(row.name, row.class, row.retention),
            "case {case:?}: expected the projection the owning service materialises, got \
             {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_retention_a_cloud_control_patch_sets_is_the_one_the_owning_reader_reports() {
    let emulator = Emulator::with_cloudwatch_logs();
    let (lowest, middle, highest) = published_retentions();
    let name = "cc-patched-retention";
    // Provisioned naming the identity alone, so the first patch below writes a retention
    // onto a model that carries none at that pointer.
    emulator
        .provision(LOG_GROUP, &desired_state(name, &[]))
        .await;

    // The rows differ along the patch operation and the value it sets: an `add` onto a
    // pointer the stored model does not carry, a `replace` of the value that left behind,
    // another `add` at the other end of the published catalogue, and the `remove` that
    // takes the retention away again — a group under no retention omits the member
    // entirely, so its presence and value are the signal.
    let rows: [(&str, Value, Option<i64>); 5] = [
        (
            "add onto a pointer the stored model does not carry",
            json!([{ "op": "add", "path": "/RetentionInDays", "value": middle }]),
            Some(middle),
        ),
        (
            "replace the value that left behind",
            json!([{ "op": "replace", "path": "/RetentionInDays", "value": lowest }]),
            Some(lowest),
        ),
        (
            "add at the top of the published catalogue",
            json!([{ "op": "add", "path": "/RetentionInDays", "value": highest }]),
            Some(highest),
        ),
        (
            "remove the retention again",
            json!([{ "op": "remove", "path": "/RetentionInDays" }]),
            None,
        ),
        (
            "add it back after it was removed",
            json!([{ "op": "add", "path": "/RetentionInDays", "value": middle }]),
            Some(middle),
        ),
    ];

    for (case, patch, expected) in &rows {
        emulator.update_and_settle(LOG_GROUP, name, patch).await;
        let reported = described(&emulator, case, name).await;
        assert_eq!(
            reported,
            expected_entry(name, "STANDARD", *expected),
            "case {case:?}: expected the retention the patch left behind, got {reported:?}"
        );
    }

    // And the reverse direction, so the rule is about ONE store rather than about one
    // writer: a retention the owning service's own API sets is the one Cloud Control API
    // reports back.
    emulator
        .logs_ok(
            "PutRetentionPolicy",
            json!({ "logGroupName": name, "retentionInDays": highest }),
        )
        .await;
    let model = emulator.properties(LOG_GROUP, name).await;
    assert_eq!(
        model["RetentionInDays"],
        json!(highest),
        "the Cloud Control read must report the retention the owning API set, got {model:?}"
    );
    assert_eq!(
        text(&model, "LogGroupName"),
        name,
        "the Cloud Control read must report the group the owning API holds, got {model:?}"
    );
}
