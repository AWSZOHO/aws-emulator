// SPDX-License-Identifier: CC0-1.0

//! Which alarms a read of an ALARM MUTE RULE reports the rule applies to.
//!
//! One rule, asserted over a table whose rows differ along how many alarms the write named and
//! along which spelling it named them with: a read of a mute rule reports the structure that
//! says which alarms it targets, its required list present — "Specifies which alarms an alarm
//! mute rule applies to" (`MuteTargets`), whose `AlarmNames` member is `@required` inside it
//! (`@length 0..100`) — so the list names the alarms the write named and is EMPTY where the
//! write named none, and a client reading the rule to show the alarms it covers never has to
//! tell "targets no alarm" from "member not served".
//!
//! The identity and the schedule halves of a mute rule's read are the sibling suites'
//! (`alarm_mute_rule_creation_identity.rs`, `alarm_mute_rule_window_rules.rs`); what is asserted
//! here is the target structure every read carries.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, ok};

/// A `PutAlarmMuteRule` request for `name` carrying only the members the model makes required,
/// with `targets` merged in when the row states one.
fn put_request(name: &str, targets: Option<Value>) -> Value {
    let mut request = json!({
        "Name": name,
        "Rule": {"Schedule": {"Expression": "cron(0 2 * * *)", "Duration": "PT4H"}},
    });
    if let (Some(targets), Some(members)) = (targets, request.as_object_mut()) {
        members.insert("MuteTargets".to_string(), targets);
    }
    request
}

/// The `MuteTargets` structure `GetAlarmMuteRule` reports for `name`, failing `case` unless the
/// member is present at all.
async fn reported_targets(router: &MultiServiceRouter, name: &str, case: &str) -> Value {
    let body = ok(router, "GetAlarmMuteRule", &json!({"AlarmMuteRuleName": name})).await;
    body.get("MuteTargets")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected MuteTargets on {body}"))
}

/// The alarm names that structure lists, failing `case` unless the required list is present.
fn targeted_names(targets: &Value, case: &str) -> Vec<String> {
    let names = targets
        .get("AlarmNames")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: MuteTargets carries its required AlarmNames list, got {targets}")
        });
    names
        .iter()
        .filter_map(|name| name.as_str().map(str::to_string))
        .collect()
}

#[tokio::test]
async fn every_mute_rule_read_reports_the_alarms_the_rule_targets() {
    // Rows differ along how the write named the rule's targets: not at all, as an empty list,
    // as one name and as several — the write that names none and the write that names an empty
    // list mean the same thing, and a read of either reports the list it means.
    let cases: Vec<(&str, Option<Value>, Vec<&str>)> = vec![
        ("a write that names no targets at all", None, Vec::new()),
        (
            "a write that names an empty target list",
            Some(json!({"AlarmNames": []})),
            Vec::new(),
        ),
        (
            "a write that names one alarm",
            Some(json!({"AlarmNames": ["WebServerCPUAlarm"]})),
            vec!["WebServerCPUAlarm"],
        ),
        (
            "a write that names three alarms",
            Some(json!({"AlarmNames": [
                "WebServerCPUAlarm",
                "DatabaseConnectionAlarm",
                "QueueDepthAlarm",
            ]})),
            vec![
                "WebServerCPUAlarm",
                "DatabaseConnectionAlarm",
                "QueueDepthAlarm",
            ],
        ),
    ];

    for (index, (case, targets, expected)) in cases.into_iter().enumerate() {
        let router = build_router();
        let name = format!("targets-{index}");
        ok(&router, "PutAlarmMuteRule", &put_request(&name, targets)).await;

        let reported = reported_targets(&router, &name, case).await;
        assert_eq!(
            targeted_names(&reported, case),
            expected,
            "case {case:?}: expected the alarms the write named, in the order it named them, \
             got {reported}"
        );
    }
}

#[tokio::test]
async fn a_write_that_drops_the_targets_leaves_the_rule_targeting_no_alarm_by_name() {
    // The REPLACE path: "the update completely overwrites the previous configuration", so a
    // write that names no targets leaves a rule that targets none — reported as the list of
    // none rather than as no structure.
    let router = build_router();
    let name = "targets-replaced";
    ok(
        &router,
        "PutAlarmMuteRule",
        &put_request(name, Some(json!({"AlarmNames": ["WebServerCPUAlarm"]}))),
    )
    .await;
    let case = "a rule written with one target";
    assert_eq!(
        targeted_names(&reported_targets(&router, name, case).await, case),
        vec!["WebServerCPUAlarm".to_string()],
        "case {case:?}: expected the alarm the write named"
    );

    ok(&router, "PutAlarmMuteRule", &put_request(name, None)).await;
    let case = "the same rule written again with no target";
    assert!(
        targeted_names(&reported_targets(&router, name, case).await, case).is_empty(),
        "case {case:?}: expected the structure with an empty list after the replacing write"
    );
}
