// SPDX-License-Identifier: CC0-1.0

//! How a COMPOSITE alarm explains the state its creation established, in text and in JSON.
//!
//! Two rules, each asserted over a table whose rows differ along the rule the alarm was written
//! with, along whether the alarms that rule references exist, and along the state value the rule
//! yields:
//!
//! * the state a composite alarm is in because it was CREATED — the first evaluation of a new
//!   alarm applies the rule to the children it already had, and nothing they did since explains
//!   it — is explained by the alarm's own ARN, the fixed text " was created and its alarm rule
//!   evaluates to " and that state value ("An explanation for the alarm state, in text format.",
//!   `CompositeAlarm$StateReason`, `@length 0..1023`);
//! * the JSON explanation beside it is the account of the alarms the rule read a state for —
//!   `triggeringAlarms` and no other key ("An explanation for the alarm state, in JSON format.",
//!   `CompositeAlarm$StateReasonData`, `@length 0..4000`), so a consumer deserializing it by a
//!   fixed key set meets the keys the document declares and no others.
//!
//! What the `triggeringAlarms` entries CARRY is `composite_rule_over_published_children.rs`'s
//! half, and the explanation a later evaluation attributes to a child transition is
//! `composite_alarms.rs`'s; what is asserted here is the explanation of the state the CREATE
//! established and the document's own key set.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, described_alarm, ok, LOOK_INTERVAL, WORK_WAIT};

/// The reason this service seeds a new alarm with, which stands until the alarm's own first
/// evaluation explains its state (`crate::state::INITIAL_STATE_REASON`).
const SEED_REASON: &str = "Unchecked: Initial alarm creation";

/// The only key a composite alarm's JSON explanation declares.
const TRIGGERING_ALARMS: &str = "triggeringAlarms";

/// A metric alarm the rows' rules reference, written so a row can name an alarm that EXISTS.
async fn given_child(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "PutMetricAlarm",
        &json!({
            "AlarmName": name,
            "Namespace": "MyApp/CompositeExplanation",
            "MetricName": name,
            "Statistic": "Sum",
            "Period": 60,
            "EvaluationPeriods": 1,
            "Threshold": 1.0,
            "ComparisonOperator": "GreaterThanThreshold",
            "ActionsEnabled": false,
        }),
    )
    .await;
}

/// The composite alarm `name` once its own first evaluation has explained its state: look again
/// until the alarm reports a reason other than the seed, or until a generous deadline has passed
/// — the wait is for the CONDITION, so it does not depend on how fast the host runs.
async fn until_explained(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let deadline = Instant::now() + WORK_WAIT;
    loop {
        let alarm = described_alarm(router, crate::harness::AlarmKind::Composite, name)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: DescribeAlarms reports no alarm {name:?}"));
        let reason = alarm.get("StateReason").and_then(Value::as_str);
        if reason.is_some_and(|reason| reason != SEED_REASON) {
            return alarm;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the alarm's first evaluation to explain its state, got \
             {alarm}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The rows: the case, the alarm's name, the alarms its rule references and have to exist, and
/// the rule itself.
fn rows() -> Vec<(&'static str, &'static str, Vec<&'static str>, String)> {
    vec![
        (
            "a rule over one child that is in no alarm state",
            "created-false",
            vec!["explanation-child"],
            "ALARM(\"explanation-child\")".to_string(),
        ),
        (
            "a rule that is TRUE of the state the child starts in",
            "created-true",
            vec!["explanation-insufficient"],
            "INSUFFICIENT_DATA(\"explanation-insufficient\")".to_string(),
        ),
        (
            "a negated rule, so the rule yields the other state value",
            "created-negated",
            vec!["explanation-negated"],
            "NOT(ALARM(\"explanation-negated\"))".to_string(),
        ),
        (
            "a rule over two children",
            "created-two-children",
            vec!["explanation-left", "explanation-right"],
            "(ALARM(\"explanation-left\") OR ALARM(\"explanation-right\"))".to_string(),
        ),
        (
            "a rule referencing no alarm at all",
            "created-literal-false",
            Vec::new(),
            "FALSE".to_string(),
        ),
        (
            "a rule referencing no alarm that yields the other state value",
            "created-literal-true",
            Vec::new(),
            "TRUE".to_string(),
        ),
    ]
}

#[tokio::test]
async fn the_state_a_composite_alarm_was_created_in_is_explained_by_the_create() {
    for (case, name, children, rule) in rows() {
        let router = build_router();
        for child in &children {
            given_child(&router, child).await;
        }
        ok(
            &router,
            "PutCompositeAlarm",
            &json!({"AlarmName": name, "AlarmRule": rule, "ActionsEnabled": false}),
        )
        .await;

        let alarm = until_explained(&router, case, name).await;
        let arn = alarm.get("AlarmArn").and_then(Value::as_str).unwrap_or("");
        let state = alarm.get("StateValue").and_then(Value::as_str).unwrap_or("");
        let expected = format!("{arn} was created and its alarm rule evaluates to {state}");
        let reported = alarm.get("StateReason").and_then(Value::as_str);
        assert_eq!(
            reported,
            Some(expected.as_str()),
            "case {case:?}: expected the explanation of the state the create established, got \
             {alarm}"
        );
        assert!(
            !arn.is_empty() && !state.is_empty(),
            "case {case:?}: the explanation's variable parts are the alarm's own ARN and its \
             state value, got {alarm}"
        );
    }
}

#[tokio::test]
async fn a_composite_alarms_json_explanation_declares_the_triggering_alarms_and_nothing_else() {
    for (case, name, children, rule) in rows() {
        let router = build_router();
        for child in &children {
            given_child(&router, child).await;
        }
        ok(
            &router,
            "PutCompositeAlarm",
            &json!({"AlarmName": name, "AlarmRule": rule, "ActionsEnabled": false}),
        )
        .await;

        let alarm = until_explained(&router, case, name).await;
        let raw = alarm
            .get("StateReasonData")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected a JSON explanation on {alarm}"));
        let document = serde_json::from_str::<Value>(raw).unwrap_or_else(|error| {
            panic!("case {case:?}: the explanation is not JSON: {error} in {raw}")
        });
        let members = document
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: the explanation is an object, got {raw}"));
        let keys: Vec<&str> = members.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            vec![TRIGGERING_ALARMS],
            "case {case:?}: the explanation declares the triggering alarms and no other key, \
             got {raw}"
        );
        let triggering = members
            .get(TRIGGERING_ALARMS)
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: the triggering alarms are a list in {raw}"));
        assert_eq!(
            triggering.len(),
            children.len(),
            "case {case:?}: the explanation names every alarm the rule read a state for, got \
             {raw}"
        );
        assert!(
            raw.len() <= 4_000,
            "case {case:?}: the explanation stays inside the modelled length 0..4000, got {} \
             characters",
            raw.len()
        );
    }
}
