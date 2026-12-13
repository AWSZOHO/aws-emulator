// SPDX-License-Identifier: CC0-1.0

//! What a state transition FORCED with `SetAlarmState` delivers, and what the `ActionsEnabled`
//! switch does to it — driven end to end over the wire with CloudWatch, Amazon SNS and Amazon SQS
//! on one engine, so the notification is asserted where a client reads it: on the queue
//! subscribed to the alarm's topic.
//!
//! THE RULE: a transition INTO a state executes the actions that state's own list names, however
//! the transition came about — "When the updated state differs from the previous value, the
//! action configured for the appropriate state is invoked. For example, if your alarm is
//! configured to send an Amazon SNS message when an alarm is triggered, temporarily changing the
//! alarm state to ALARM sends an SNS message" (`SetAlarmState`) — so a forced transition publishes
//! the alarm's notification to each topic its `AlarmActions` names, and the subscriber of that
//! topic receives exactly one message per transition, whose payload carries the alarm's name, the
//! state it moved to and the reason the call that moved it supplied. `ActionsEnabled` is the one
//! switch over that delivery: "Indicates whether actions should be executed during any changes to
//! the alarm state" (`MetricAlarm$ActionsEnabled`) — while it is false the transition still
//! happens and nothing is delivered, and turning it back on restores delivery for the NEXT
//! transition without replaying the one it withheld. A write that moves the alarm nowhere is no
//! transition and fires nothing.
//!
//! The rows span what the rule generalises over: the state the force moves the alarm INTO (ALARM
//! and OK, each with its own action list), the setting of the switch when it does (on, off, and
//! on again), and a force into the state the alarm is already in. The sibling suite
//! `crate::alarm_action_dispatch` asserts the same switch over a transition an EVALUATION made;
//! this one is about a transition a CLIENT forced, the positive control first.

use serde_json::{json, Value};

use crate::harness::{
    emulator, given_topic_with_subscriber, notifications, rpc, until_notified, Emulator,
    TARGET_PREFIX,
};

/// The alarm this suite forces.
const ALARM: &str = "forced-delivery";

/// Call one CloudWatch operation, requiring a 200.
async fn cw(emulator: &Emulator, operation: &str, body: &Value) -> Value {
    rpc(emulator, "monitoring", TARGET_PREFIX, operation, body).await
}

/// Force the alarm into `state` with `reason` as the reason the transition reports.
async fn force(emulator: &Emulator, state: &str, reason: &str) {
    cw(
        emulator,
        "SetAlarmState",
        &json!({"AlarmName": ALARM, "StateValue": state, "StateReason": reason}),
    )
    .await;
}

/// Turn the alarm's actions on or off, and answer the `ActionsEnabled` it then reports.
async fn switch(emulator: &Emulator, enabled: bool) -> Option<bool> {
    let operation = if enabled {
        "EnableAlarmActions"
    } else {
        "DisableAlarmActions"
    };
    cw(emulator, operation, &json!({"AlarmNames": [ALARM]})).await;
    cw(emulator, "DescribeAlarms", &json!({"AlarmNames": [ALARM]}))
        .await
        .get("MetricAlarms")
        .and_then(Value::as_array)
        .and_then(|alarms| alarms.first().cloned())
        .and_then(|alarm| alarm.get("ActionsEnabled").and_then(Value::as_bool))
}

/// What the alarm reports for `member`.
async fn reported(emulator: &Emulator, member: &str) -> String {
    cw(emulator, "DescribeAlarms", &json!({"AlarmNames": [ALARM]}))
        .await["MetricAlarms"][0][member]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn a_forced_transition_delivers_its_action_and_the_switch_decides_whether_it_does() {
    let emulator = emulator();
    let (topic, queue_url) = given_topic_with_subscriber(&emulator, ALARM).await;

    // An alarm over a series nothing publishes into, so the only thing that moves its state is
    // the force itself. Both action lists name the topic, so a transition into either state has
    // an action to execute.
    cw(
        &emulator,
        "PutMetricAlarm",
        &json!({
            "AlarmName": ALARM,
            "Namespace": "Custom/ForcedDelivery",
            "MetricName": "Errors",
            "Statistic": "Average",
            "Period": 60,
            "EvaluationPeriods": 1,
            "Threshold": 1.0,
            "ComparisonOperator": "GreaterThanThreshold",
            "TreatMissingData": "missing",
            "AlarmActions": [topic.clone()],
            "OKActions": [topic],
        }),
    )
    .await;

    // The positive control, the first thing this suite does: the actions are on by default, so
    // the forced transition into ALARM publishes to the topic and the subscribed queue receives
    // that one notification.
    force(&emulator, "ALARM", "baseline").await;
    let delivered = until_notified(&emulator, &queue_url).await;
    assert_eq!(
        delivered.len(),
        1,
        "the forced transition must reach the subscribed queue exactly once, got {delivered:?}"
    );
    assert_eq!(
        (
            delivered[0]["AlarmName"].as_str(),
            delivered[0]["NewStateValue"].as_str(),
            delivered[0]["NewStateReason"].as_str(),
        ),
        (Some(ALARM), Some("ALARM"), Some("baseline")),
        "the notification must carry the alarm, the state it moved to and the reason the force \
         supplied, got {delivered:?}"
    );

    // A force into the state the alarm is ALREADY in moves it nowhere, so it is no transition
    // and delivers nothing.
    force(&emulator, "ALARM", "no movement").await;
    let repeated = notifications(&emulator, &queue_url).await;
    assert!(
        repeated.is_empty(),
        "a force into the state the alarm already holds delivers nothing, got {repeated:?}"
    );

    // With the switch OFF the state still moves and the publish is withheld. The move into OK
    // first is what makes the following move into ALARM a state CHANGE.
    assert_eq!(
        switch(&emulator, false).await,
        Some(false),
        "DisableAlarmActions must turn the switch off"
    );
    force(&emulator, "OK", "cleared while suppressed").await;
    force(&emulator, "ALARM", "suppressed").await;
    // The suppressed transition is VISIBLE on the alarm before the queue is read, so an empty
    // queue is an absence rather than a delivery still in flight.
    assert_eq!(
        reported(&emulator, "StateReason").await,
        "suppressed",
        "the suppressed transition must still move the alarm"
    );
    let withheld = notifications(&emulator, &queue_url).await;
    assert!(
        withheld.is_empty(),
        "nothing may be delivered while the actions are off, got {withheld:?}"
    );

    // And back on: the next transition is delivered, carrying ITS own reason, and the one
    // withheld while the actions were off is not delivered late.
    assert_eq!(
        switch(&emulator, true).await,
        Some(true),
        "EnableAlarmActions must turn the switch back on"
    );
    force(&emulator, "OK", "restored").await;
    let restored = until_notified(&emulator, &queue_url).await;
    assert_eq!(
        restored.len(),
        1,
        "the transition made with the actions back on must be delivered, and only that one, got \
         {restored:?}"
    );
    assert_eq!(
        (
            restored[0]["NewStateValue"].as_str(),
            restored[0]["NewStateReason"].as_str(),
            restored[0]["OldStateValue"].as_str(),
        ),
        (Some("OK"), Some("restored"), Some("ALARM")),
        "the restored transition's notification must report that transition, got {restored:?}"
    );
}
