// SPDX-License-Identifier: CC0-1.0

//! `GetAlarms` addressing ONE alarm by name, driven over the wire.
//!
//! Every case here goes through the same front door a client uses: `POST /` with
//! `X-Amz-Target: Lightsail_20161128.<Operation>` and an `awsJson1_1` body,
//! dispatched by the multi-service router, so the modelled-constraint walk, the
//! handlers and the awsJson error envelope are all exercised rather than
//! bypassed.
//!
//! The rule under test: `GetAlarms`'s two optional members are not the same kind
//! of member — "specify an alarm NAME in your request to return information about
//! a specific alarm, or specify a MONITORED RESOURCE name to return information
//! about all alarms for a specific resource". The alarm name ADDRESSES one record
//! of the account, so a name the account holds no alarm under is refused with the
//! not-found envelope the alarm operations answer — the same one `DeleteAlarm` and
//! `TestAlarm` answer for the same name — rather than reported as an empty
//! listing a caller cannot tell from "this alarm has nothing to report". The
//! monitored resource is the FILTER half: it selects among the alarms the account
//! holds, so a resource with no alarm on it reports none.
//!
//! The rows differ along what the rule generalises over: how the name comes to
//! address nothing (never created, deleted, a difference in case only, the name
//! of a resource of another kind), and the form of the name.

use serde_json::{json, Value};

use crate::instance_lifecycle::{does_not_exist_within_message, error_code, Emulator};

/// The blueprint and bundle the monitored instance is created from: nothing a
/// case here is about.
const BLUEPRINT: &str = "amazon_linux_2023";
/// See [`BLUEPRINT`].
const BUNDLE: &str = "micro_3_0";

/// The instance every alarm of this suite watches.
const MONITORED: &str = "alarm-name-host";

/// The modelled `ResourceType` an alarm carries, and the one type a request
/// naming an alarm is looked for among.
const ALARM: &str = "Alarm";

/// The body `code` the alarm operations report for a name they cannot resolve:
/// the modelled exception's own name.
const NOT_FOUND_EXCEPTION: &str = "NotFoundException";

/// A `PutAlarm` body watching [`MONITORED`] under the alarm name `alarm`, valid
/// in every other respect.
fn put_alarm_body(alarm: &str, metric: &str) -> Value {
    json!({
        "alarmName": alarm,
        "monitoredResourceName": MONITORED,
        "metricName": metric,
        "comparisonOperator": "GreaterThanThreshold",
        "threshold": 80.0,
        "evaluationPeriods": 1,
    })
}

/// Stand up an account holding one instance and two alarms on it.
async fn emulator_with_two_alarms() -> Emulator {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateInstances",
            json!({
                "instanceNames": [MONITORED],
                "availabilityZone": "us-east-1a",
                "blueprintId": BLUEPRINT,
                "bundleId": BUNDLE,
            }),
        )
        .await;
    emulator
        .ok("PutAlarm", put_alarm_body("cpu", "CPUUtilization"))
        .await;
    emulator
        .ok("PutAlarm", put_alarm_body("net", "NetworkOut"))
        .await;
    emulator
}

/// RULE: an `alarmName` the account holds no alarm under is refused with the
/// alarm operations' not-found envelope, naming the identifier the request
/// carried and the one type it was looked for among.
#[tokio::test]
async fn an_alarm_name_the_account_does_not_hold_is_refused() {
    let emulator = emulator_with_two_alarms().await;

    // The alarm one case addresses is deleted first, so the row that asks for it
    // asks for a name a delete has already removed.
    emulator
        .ok("DeleteAlarm", json!({"alarmName": "net"}))
        .await;

    // The rows differ along what makes the name address nothing.
    let rows: &[(&str, &str)] = &[
        ("a name nothing ever created", "no-such-alarm"),
        ("a name a delete has removed", "net"),
        ("a name differing only in case", "CPU"),
        ("the name of the instance the alarms watch", MONITORED),
        ("the shortest well-formed name", "zz"),
        (
            "a long well-formed name",
            "a-name-with-many-hyphen-separated-words-and-digits-0123456789",
        ),
    ];

    for (case, name) in rows {
        let (status, body) = emulator.call("GetAlarms", json!({"alarmName": name})).await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                body["code"].as_str(),
                body["message"].as_str(),
            ),
            (
                400,
                "NotFoundException",
                Some(NOT_FOUND_EXCEPTION),
                Some(does_not_exist_within_message(&[ALARM], name).as_str()),
            ),
            "case {case} ({name:?}): expected the alarm not-found refusal, got {status} {body:?}"
        );

        // The same name is refused the same way by the other doors onto one
        // alarm, so the envelope belongs to the name and not to the reader.
        let (delete_status, delete_body) =
            emulator.call("DeleteAlarm", json!({"alarmName": name})).await;
        assert_eq!(
            (delete_status, delete_body["code"].as_str()),
            (400, Some(NOT_FOUND_EXCEPTION)),
            "case {case} ({name:?}): expected DeleteAlarm to refuse the same name, got \
             {delete_body:?}"
        );
    }

    // And the alarm that IS held is still reported, so the refusals above are
    // about the name rather than about the operation.
    let held = emulator.ok("GetAlarms", json!({"alarmName": "cpu"})).await;
    assert_eq!(
        held["alarms"]
            .as_array()
            .map(|alarms| alarms
                .iter()
                .filter_map(|alarm| alarm["name"].as_str())
                .collect::<Vec<_>>()),
        Some(vec!["cpu"]),
        "case the held alarm: expected the one alarm of that name, got {held:?}"
    );
}

/// RULE: the monitored resource is the FILTER half of the sentence, so it selects
/// among the alarms the account holds instead of addressing one — a listing
/// filtered by a resource with no alarm on it reports an empty list, and an
/// unfiltered listing reports every alarm.
#[tokio::test]
async fn the_monitored_resource_filters_instead_of_addressing() {
    let emulator = emulator_with_two_alarms().await;

    let all = emulator.ok("GetAlarms", json!({})).await;
    let mut names: Vec<&str> = all["alarms"]
        .as_array()
        .map(|alarms| alarms.iter().filter_map(|a| a["name"].as_str()).collect())
        .unwrap_or_default();
    names.sort_unstable();
    assert_eq!(
        names,
        vec!["cpu", "net"],
        "case the unfiltered listing: expected both alarms, got {all:?}"
    );

    // A resource that holds no alarm, and one the account does not hold at all:
    // both report nothing rather than refusing, because the member selects.
    for (case, resource) in [
        ("a resource with no alarm", "alarm-name-other-host"),
        ("a resource the account does not hold", "no-such-resource"),
    ] {
        let filtered = emulator
            .ok("GetAlarms", json!({"monitoredResourceName": resource}))
            .await;
        assert_eq!(
            filtered["alarms"].as_array().map(Vec::len),
            Some(0),
            "case {case}: expected an empty listing, got {filtered:?}"
        );
    }

    // Both members together narrow to the alarms satisfying both: the alarm is
    // addressed, the resource filters, so a mismatch reports nothing and a match
    // reports the one alarm.
    let mismatched = emulator
        .ok(
            "GetAlarms",
            json!({"alarmName": "cpu", "monitoredResourceName": "no-such-resource"}),
        )
        .await;
    assert_eq!(
        mismatched["alarms"].as_array().map(Vec::len),
        Some(0),
        "case the held alarm under another resource: expected an empty listing, got \
         {mismatched:?}"
    );
    let matched = emulator
        .ok(
            "GetAlarms",
            json!({"alarmName": "cpu", "monitoredResourceName": MONITORED}),
        )
        .await;
    assert_eq!(
        matched["alarms"].as_array().map(Vec::len),
        Some(1),
        "case the held alarm under its own resource: expected the one alarm, got {matched:?}"
    );
}
