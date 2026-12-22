// SPDX-License-Identifier: CC0-1.0

//! A composite alarm's rule over children a client drives with `SetAlarmState` ONE CALL AT A
//! TIME, with its own reads in between.
//!
//! The rule asserted here: a state `SetAlarmState` forces on a metric alarm stands until that
//! alarm's own next SCHEDULED evaluation — "the length, in seconds, used each time the metric
//! specified in MetricName is evaluated"
//! (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="Period")`) — rather than for a
//! span shorter than that cadence, so every reader inside it sees the forced state, the rule of
//! every composite alarm that references the child among them ("The alarms specified in a
//! composite alarm's rule expression can include metric alarms and other composite alarms",
//! `smithy_query(query="operation",operation="PutCompositeAlarm")`). A client that forces one
//! child, reads the parent to see that the rule does not hold yet, and only then forces the next
//! child therefore has both states in force at once, and the parent's rule is evaluated over
//! them.
//!
//! The rows of the first table differ along what the rule generalises over: which state function
//! the children are tested with, which operator combines them, whether the first force or the
//! second is the one that completes the rule, and whether a child is referenced by name or by
//! ARN. The rows of the second differ along the alarm's own `Period`, which is the cadence the
//! span follows.

use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, ok};

/// The namespace every child of this suite watches: a series NOTHING publishes into, so a
/// child's state is the one a caller forced for as long as that force stands, and the one its
/// own data-less evaluation computes afterwards.
const NAMESPACE: &str = "Custom/ForcedChildren";

/// The metric every child watches.
const METRIC: &str = "InvocationCount";

/// The cadence the children are evaluated on: the shortest regular-resolution one of the
/// documented set ("Valid values are 10, 20, 30, and any multiple of 60",
/// `PutMetricAlarmInput$Period`).
const REGULAR_PERIOD: i32 = 60;

/// The shortest cadence an alarm may be evaluated on at all, from that same set.
const SHORTEST_PERIOD: i32 = 10;

/// A five-minute cadence, an ordinary configuration above the regular-resolution floor.
const LONG_PERIOD: i32 = 300;

/// The state a child with no datapoint of its series is evaluated into: "If this parameter is
/// omitted, the default behavior of missing is used." (`PutMetricAlarmInput$TreatMissingData`),
/// under which a window the series holds nothing for leaves the alarm short of the datapoints
/// either direction needs.
const INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// How long the client's own round trips between its two forces last: many reads of the parent,
/// which is what a client watching for the rule NOT to hold yet does before it drives the next
/// child.
const ROUND_TRIPS: Duration = Duration::from_secs(20);

/// How long a poll for a state keeps looking. Generous: what each row asserts is that the state
/// its rule implies is served at all, never how fast the host runs.
const WORK_WAIT: Duration = Duration::from_secs(90);

/// How often a poll looks meanwhile.
const LOOK_INTERVAL: Duration = Duration::from_millis(250);

/// A child alarm over a series of its own, evaluated on `period` seconds.
async fn given_child(router: &MultiServiceRouter, name: &str, period: i32) {
    ok(
        router,
        "PutMetricAlarm",
        &json!({
            "AlarmName": name,
            "Namespace": NAMESPACE,
            "MetricName": METRIC,
            "Dimensions": [{"Name": "Row", "Value": name}],
            "Statistic": "Average",
            "Period": period,
            "EvaluationPeriods": 1,
            "Threshold": 1.0,
            "ComparisonOperator": "GreaterThanThreshold",
            "ActionsEnabled": false,
        }),
    )
    .await;
}

/// The ARN the service stored for the metric alarm `name`.
async fn alarm_arn(router: &MultiServiceRouter, name: &str) -> String {
    ok(router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await["MetricAlarms"][0]
        ["AlarmArn"]
        .as_str()
        .unwrap_or_else(|| panic!("the stored metric alarm {name} carries its ARN"))
        .to_string()
}

/// Force one alarm's state, the way a client drives a child.
async fn force(router: &MultiServiceRouter, name: &str, state: &str) {
    ok(
        router,
        "SetAlarmState",
        &json!({
            "AlarmName": name,
            "StateValue": state,
            "StateReason": "driven by this suite",
        }),
    )
    .await;
}

/// The `StateValue` `DescribeAlarms` reports for the metric alarm `name`.
async fn metric_alarm_state(router: &MultiServiceRouter, name: &str) -> String {
    ok(router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await["MetricAlarms"][0]
        ["StateValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The `StateValue` `DescribeAlarms` reports for the composite alarm `name`.
async fn composite_alarm_state(router: &MultiServiceRouter, name: &str) -> String {
    let body = ok(
        router,
        "DescribeAlarms",
        &json!({"AlarmNames": [name], "AlarmTypes": ["CompositeAlarm"]}),
    )
    .await;
    body["CompositeAlarms"][0]["StateValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Look at the composite alarm `name` until it reports `wanted`, and answer the last state it
/// reported — a wait for the CONDITION, so the caller asserts on a state rather than on a span.
async fn until_composite_state(router: &MultiServiceRouter, name: &str, wanted: &str) -> String {
    let deadline = Instant::now() + WORK_WAIT;
    let mut last = composite_alarm_state(router, name).await;
    while last != wanted && Instant::now() < deadline {
        tokio::time::sleep(LOOK_INTERVAL).await;
        last = composite_alarm_state(router, name).await;
    }
    last
}

/// One row of the round-trip table.
struct Row {
    case: &'static str,
    /// The rule the composite alarm carries, built from the two children's references.
    rule: fn(&str, &str) -> String,
    /// Whether the first child is referenced by its ARN rather than by its name.
    by_arn: bool,
    /// The state the FIRST force puts on the first child.
    first: &'static str,
    /// The state the SECOND force puts on the second child.
    second: &'static str,
    /// What the parent reports while only the first force has been made — the state the client
    /// watches across its own round trips.
    between: &'static str,
    /// What the parent's rule makes of both forced states together.
    settled: &'static str,
}

#[tokio::test]
async fn a_child_state_forced_before_a_clients_round_trips_still_feeds_the_rule_after_them() {
    let rows: &[Row] = &[
        // The recorded shape: a conjunction of ALARM functions, completed by the second force.
        Row {
            case: "ALARM AND ALARM, completed by the second child",
            rule: |a, b| format!("ALARM(\"{a}\") AND ALARM(\"{b}\")"),
            by_arn: false,
            first: "ALARM",
            second: "ALARM",
            between: "OK",
            settled: "ALARM",
        },
        // The same conjunction with the FIRST child referenced by its ARN: "You can use either
        // alarm names or ARNs to reference the other alarms that are to be evaluated."
        // (`PutCompositeAlarmInput$AlarmRule`)
        Row {
            case: "ALARM AND ALARM, the first child referenced by ARN",
            rule: |a, b| format!("ALARM(\"{a}\") AND ALARM(\"{b}\")"),
            by_arn: true,
            first: "ALARM",
            second: "ALARM",
            between: "OK",
            settled: "ALARM",
        },
        // Another state function: a conjunction of OK functions is true only while BOTH forced
        // OK states stand, since neither child's own data-less evaluation reports OK.
        Row {
            case: "OK AND OK, completed by the second child",
            rule: |a, b| format!("OK(\"{a}\") AND OK(\"{b}\")"),
            by_arn: false,
            first: "OK",
            second: "OK",
            between: "OK",
            settled: "ALARM",
        },
        // A disjunction is made true by the FIRST force, so what the round trips test here is
        // that the parent HOLDS the state that force put it in while the client reads it.
        Row {
            case: "ALARM OR ALARM, made true by the first child",
            rule: |a, b| format!("ALARM(\"{a}\") OR ALARM(\"{b}\")"),
            by_arn: false,
            first: "ALARM",
            second: "OK",
            between: "ALARM",
            settled: "ALARM",
        },
        // A negated function over the state a child with no data is evaluated into, so the rule
        // holds exactly while both forces stand.
        Row {
            case: "NOT INSUFFICIENT_DATA AND NOT INSUFFICIENT_DATA",
            rule: |a, b| {
                format!("NOT INSUFFICIENT_DATA(\"{a}\") AND NOT INSUFFICIENT_DATA(\"{b}\")")
            },
            by_arn: false,
            first: "OK",
            second: "ALARM",
            between: "OK",
            settled: "ALARM",
        },
    ];

    // One emulator for the whole table, so ONE window of the client's round trips covers every
    // row: each row drives two children and one parent of its own.
    let router = build_router();
    let mut driven: Vec<(&Row, String, String, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let first = format!("child-a-{index}");
        let second = format!("child-b-{index}");
        let parent = format!("parent-{index}");
        given_child(&router, &first, REGULAR_PERIOD).await;
        given_child(&router, &second, REGULAR_PERIOD).await;
        // The ARN row names its first child the way a client holding the ARN does; every other
        // row names both children by name.
        let reference = if row.by_arn {
            alarm_arn(&router, &first).await
        } else {
            first.clone()
        };
        ok(
            &router,
            "PutCompositeAlarm",
            &json!({"AlarmName": parent, "AlarmRule": (row.rule)(&reference, &second)}),
        )
        .await;
        driven.push((row, first, second, parent));
    }

    // The first force of each row, and the state the parent's rule then reports.
    for (row, first, _, parent) in &driven {
        force(&router, first, row.first).await;
        let reported = until_composite_state(&router, parent, row.between).await;
        assert_eq!(
            &reported, row.between,
            "case {:?}: with only the first child driven the rule must report {:?}, got \
             {reported:?}",
            row.case, row.between
        );
    }

    // The client's own round trips: it reads the parent over and over, which is what a client
    // watching for the rule to hold — or for it not to hold yet — does between its two forces.
    let deadline = Instant::now() + ROUND_TRIPS;
    while Instant::now() < deadline {
        for (row, _, _, parent) in &driven {
            let reported = composite_alarm_state(&router, parent).await;
            assert_eq!(
                &reported, row.between,
                "case {:?}: the parent must report {:?} for as long as only the first child is \
                 driven, got {reported:?}",
                row.case, row.between
            );
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }

    // The second force, made after all those round trips: the first child's state is still in
    // force, so the rule is evaluated over both.
    for (row, first, second, parent) in &driven {
        let still_forced = metric_alarm_state(&router, first).await;
        assert_eq!(
            &still_forced, row.first,
            "case {:?}: the first child must still report the state the client forced on it, \
             got {still_forced:?}",
            row.case
        );
        force(&router, second, row.second).await;
        let reported = until_composite_state(&router, parent, row.settled).await;
        assert_eq!(
            &reported, row.settled,
            "case {:?}: with both children driven the rule must report {:?}, got {reported:?}",
            row.case, row.settled
        );
    }
}

#[tokio::test]
async fn the_span_a_forced_state_stands_for_follows_the_alarms_own_cadence() {
    // (case, the alarm's `Period`, whether the force must still stand once the alarm of the
    //  shortest cadence has been taken back)
    let rows: &[(&str, i32, bool)] = &[
        (
            "the shortest cadence an alarm may be evaluated on",
            SHORTEST_PERIOD,
            false,
        ),
        ("the shortest regular-resolution cadence", REGULAR_PERIOD, true),
        ("a five-minute cadence", LONG_PERIOD, true),
    ];

    // One emulator for the whole table, so ONE span covers every row: each row forces an alarm
    // of its own over a series of its own, none of which anything publishes into.
    let router = build_router();
    for (case, period, _) in rows {
        let name = format!("cadence-{period}");
        given_child(&router, &name, *period).await;
        force(&router, &name, "ALARM").await;
        let straight_after = metric_alarm_state(&router, &name).await;
        assert_eq!(
            straight_after, "ALARM",
            "case {case:?}: the caller reading straight after the force must see the state it \
             forced, got {straight_after:?}"
        );
    }

    // The alarm of the shortest cadence is taken back by its own next evaluation, which has no
    // datapoint of its series to grade.
    let shortest = format!("cadence-{SHORTEST_PERIOD}");
    let deadline = Instant::now() + WORK_WAIT;
    let mut reclaimed = metric_alarm_state(&router, &shortest).await;
    while reclaimed == "ALARM" && Instant::now() < deadline {
        tokio::time::sleep(LOOK_INTERVAL).await;
        reclaimed = metric_alarm_state(&router, &shortest).await;
    }
    assert_eq!(
        reclaimed, INSUFFICIENT_DATA,
        "the evaluation at the end of the shortest cadence must report the state the empty \
         series decides, got {reclaimed:?}"
    );

    // The alarms of a longer cadence are not taken back with it: each one's force stands until
    // ITS own next evaluation.
    for (case, period, stands) in rows {
        if !stands {
            continue;
        }
        let name = format!("cadence-{period}");
        let reported = metric_alarm_state(&router, &name).await;
        assert_eq!(
            reported, "ALARM",
            "case {case:?}: the force must still stand once the alarm of the shortest cadence \
             has been taken back, got {reported:?}"
        );
    }
}
