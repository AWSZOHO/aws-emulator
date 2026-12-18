// SPDX-License-Identifier: CC0-1.0

//! A probe of the alarm-action round a QUERY-PROTOCOL client drives: the alarm, its action list
//! and every force sent as an `awsQuery` FORM body, with the notification asserted where that
//! client reads it — on the queue subscribed to the alarm's topic.
//!
//! The RULE asserted here: a transition INTO a state executes the actions that state's own list
//! names, however the transition came about — "When the updated state differs from the previous
//! value, the action configured for the appropriate state is invoked. For example, if your alarm
//! is configured to send an Amazon SNS message when an alarm is triggered, temporarily changing
//! the alarm state to ALARM sends an SNS message"
//! (`smithy_query(query="operation",operation="SetAlarmState")`) — and `ActionsEnabled` is the one
//! switch over it: "Indicates whether actions should be executed during any changes to the alarm
//! state" (`MetricAlarm$ActionsEnabled`), so while it is false the transition still happens and
//! nothing is delivered, and turning it back on restores delivery for the NEXT transition.
//!
//! What this suite adds to the siblings that pin the same rule over the `awsJson1_0` wire
//! ([`crate::forced_transition_action_delivery`], [`crate::standing_alarm_suppression`]) is the
//! WIRE: a query-protocol client sends the alarm's action list as `AlarmActions.member.1` rather
//! than as a JSON array, so an action list that codec dropped — and with it a delivery that only
//! the JSON wire makes — is a failure this suite reports.
//!
//! The rows are the three phases the switch has: as the create left it, turned off, and turned
//! back on. Every wait is on a CONDITION — the notification having arrived, or the suppressed
//! transition being VISIBLE on the alarm before its queue is read — so an empty queue on the
//! middle row is an absence rather than a delivery still in flight.

use crate::harness::{
    element, emulator, given_topic_with_subscriber, notifications, query_call, until_notified,
    Emulator,
};

/// The media type a query-protocol client spells its form body with.
const FORM: &str = "application/x-www-form-urlencoded";

/// The alarm this suite writes, and the series it watches: nothing is ever published into it, so
/// the only thing that moves the alarm's state is a force.
const ALARM: &str = "query-wire-forced-delivery";
const NAMESPACE: &str = "Custom/QueryWireDelivery";

/// One CloudWatch call over the form wire, requiring a 200, answered with the XML it carried.
async fn cw(emulator: &Emulator, action: &str, params: &[(&str, &str)]) -> String {
    let (status, media_type, body) =
        query_call(&emulator.router, FORM, &[], action, params).await;
    assert_eq!(
        (status, media_type.as_str()),
        (200, "text/xml"),
        "{action}: expected the query envelope, got {status} / {media_type:?} with {body}"
    );
    body
}

/// Force the alarm into `state`, with `reason` as the reason the transition reports.
async fn force(emulator: &Emulator, state: &str, reason: &str) {
    cw(
        emulator,
        "SetAlarmState",
        &[
            ("AlarmName", ALARM),
            ("StateValue", state),
            ("StateReason", reason),
        ],
    )
    .await;
}

/// What `member` of the described alarm reads as right now.
async fn reported(emulator: &Emulator, member: &str) -> String {
    let body = cw(
        emulator,
        "DescribeAlarms",
        &[("AlarmNames.member.1", ALARM)],
    )
    .await;
    element(&body, member)
}

#[tokio::test]
async fn an_alarm_written_on_the_query_wire_delivers_what_its_switch_allows() {
    let emulator = emulator();
    let (topic, queue_url) = given_topic_with_subscriber(&emulator, ALARM).await;

    // The alarm as a query-protocol client writes it: its one action list arrives as an indexed
    // form field rather than as a JSON array.
    let body = cw(
        &emulator,
        "PutMetricAlarm",
        &[
            ("AlarmName", ALARM),
            ("Namespace", NAMESPACE),
            ("MetricName", "Errors"),
            ("Statistic", "Average"),
            ("Period", "60"),
            ("EvaluationPeriods", "1"),
            ("Threshold", "1.0"),
            ("ComparisonOperator", "GreaterThanThreshold"),
            ("TreatMissingData", "missing"),
            ("AlarmActions.member.1", &topic),
        ],
    )
    .await;
    assert!(
        body.contains("PutMetricAlarmResponse"),
        "the write must be served in the query envelope, got {body}"
    );
    let described = cw(
        &emulator,
        "DescribeAlarms",
        &[("AlarmNames.member.1", ALARM)],
    )
    .await;
    assert!(
        described.contains(topic.as_str()),
        "the stored alarm must report the action list the form body carried, got {described}"
    );

    // (case, the switch this phase sets before its force, the reason the force carries, how many
    // notifications the phase must deliver). Every phase forces OK first, so its force into ALARM
    // is a state CHANGE whatever the phase before it left behind; the OK force itself fires
    // nothing, this alarm carrying no `OKActions`.
    let phases: [(&str, Option<bool>, &str, usize); 3] = [
        ("the switch as the create left it", None, "baseline", 1),
        ("the switch turned off", Some(false), "suppressed", 0),
        ("the switch turned back on", Some(true), "restored", 1),
    ];

    for (case, switch, reason, wanted) in phases {
        force(&emulator, "OK", "back to OK").await;
        // The OK force delivers nothing of its own, so anything left on the queue here would be
        // counted against the phase below.
        let after_ok = notifications(&emulator, &queue_url).await;
        assert!(
            after_ok.is_empty(),
            "case {case:?}: an alarm carrying no OKActions delivers nothing on a move to OK, got \
             {after_ok:?}"
        );
        if let Some(enabled) = switch {
            let operation = if enabled {
                "EnableAlarmActions"
            } else {
                "DisableAlarmActions"
            };
            cw(&emulator, operation, &[("AlarmNames.member.1", ALARM)]).await;
            let switched = reported(&emulator, "ActionsEnabled").await;
            assert_eq!(
                switched,
                enabled.to_string(),
                "case {case:?}: {operation} must report ActionsEnabled {enabled}, got \
                 {switched:?}"
            );
        }

        force(&emulator, "ALARM", reason).await;
        // A forced transition's publish is made INSIDE the forcing call, so a phase that must
        // deliver nothing is read once — with the state the force moved the alarm to asserted
        // first, which is what tells a SUPPRESSED delivery from a transition that never happened.
        let delivered = if wanted == 0 {
            let moved = reported(&emulator, "StateValue").await;
            assert_eq!(
                moved, "ALARM",
                "case {case:?}: the suppressed transition must still move the state, got \
                 {moved:?}"
            );
            notifications(&emulator, &queue_url).await
        } else {
            until_notified(&emulator, &queue_url).await
        };
        assert_eq!(
            delivered.len(),
            wanted,
            "case {case:?}: expected {wanted} notification(s) on the subscribed queue, got \
             {delivered:?}"
        );
        for notification in &delivered {
            assert_eq!(
                (
                    notification["AlarmName"].as_str(),
                    notification["NewStateValue"].as_str(),
                    notification["NewStateReason"].as_str(),
                ),
                (Some(ALARM), Some("ALARM"), Some(reason)),
                "case {case:?}: the notification must carry the alarm, the state it moved to and \
                 the reason the force supplied, got {notification}"
            );
        }
    }
}
