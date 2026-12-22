// SPDX-License-Identifier: CC0-1.0

//! The JUSTIFICATION half of an alarm's decision record: which datapoints
//! `MetricAlarm$StateReasonData.evaluatedDatapoints` names, end to end over the wire.
//!
//! `MetricAlarm$StateReasonData` is "An explanation for the alarm state, in JSON format."
//! (`smithy_query(query="shape",shape="MetricAlarm")`), so the model fixes no member of the
//! document and what a client parses out of it is recorded behaviour. ONE rule, asserted over a
//! table: **`evaluatedDatapoints` names the datapoints the verdict RESTS ON — as many as the
//! direction the state was decided in needed, every one of them on the side of the comparison
//! that state stands for: `DatapointsToAlarm` breaching datapoints for a state the breaching ones
//! decided ("The number of data points that must be breaching to trigger the alarm […] this value
//! is the M", `smithy_query(query="doc",shape="PutMetricAlarmInput",member="DatapointsToAlarm")`)
//! and `EvaluationPeriods - DatapointsToAlarm + 1` non-breaching ones for a state the
//! non-breaching ones decided, the count that makes M breaches unreachable inside the window —
//! while `recentDatapoints` beside it stays the whole window the evaluation graded.**
//!
//! So a reader of the document recovers WHY the alarm moved: the periods it names are the ones
//! whose comparison against the threshold produced the state, and the same values the sentence in
//! `StateReason` cites. The rows differ along what the rule generalises over: M, N, which
//! direction the window satisfied, whether the deciding periods are consecutive, and whether the
//! comparison is the strict or the or-equal-to form of its relation (a value exactly ON the
//! threshold reads differently under the two, and the record follows the comparison that decided
//! it).
//!
//! Both surfaces that serve the document are held to it: the member `DescribeAlarms` projects,
//! and the same document embedded in the `StateUpdate` item of `DescribeAlarmHistory` under
//! `newState.stateReasonData`.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    build_router, document_instant_secs, graded_window_stamp, ok, wait_for_period_room,
    LOOK_INTERVAL, WORK_WAIT,
};

/// The namespace every alarm of this suite watches.
const NAMESPACE: &str = "Custom/Justification";

/// The metric every alarm of this suite watches; the rows are told apart by this dimension, so
/// each row has a series of its own and all of them share one emulator.
const METRIC: &str = "Pattern";

/// The dimension a row's own series is named by.
const SERIES_DIMENSION: &str = "Series";

/// The `Period` every alarm of this suite grades, in seconds.
const PERIOD_SECS: i64 = 60;

/// The threshold every alarm of this suite compares its folded window against.
const THRESHOLD: f64 = 50.0;

/// How much of the current period a row needs for its publish, the evaluation the write owes and
/// the reads that follow to land in the window the row placed its datapoints relative to.
const PERIOD_ROOM_SECS: f64 = 25.0;

/// How close two values a document reports may be and still count as the same measurement.
const VALUE_TOLERANCE: f64 = 1e-9;

/// One row: an alarm, the series it grades, and the datapoints its record must name.
struct Row {
    /// What this row varies, named by every assertion it makes.
    case: &'static str,
    /// The alarm's `ComparisonOperator`.
    comparison: &'static str,
    /// The alarm's `EvaluationPeriods` — the N.
    evaluation_periods: i64,
    /// The alarm's `DatapointsToAlarm` — the M.
    datapoints_to_alarm: i64,
    /// The values the row publishes, as `(periods back from the newest graded period, value)`.
    published: &'static [(i64, f64)],
    /// The state the row's evaluation must reach.
    state: &'static str,
    /// The values the window HELD, oldest first — what `recentDatapoints` must report.
    window: &'static [f64],
    /// The values the record must NAME as the justification of that state, oldest first.
    deciding: &'static [f64],
}

/// The table: one row per shape the rule generalises over.
const ROWS: &[Row] = &[
    Row {
        // The recorded case: two breaching periods of three reach an M of two, and the in-range
        // period BETWEEN them is no part of why the alarm fired.
        case: "a 2-of-3 window whose two breaches straddle an in-range period",
        comparison: "GreaterThanThreshold",
        evaluation_periods: 3,
        datapoints_to_alarm: 2,
        published: &[(2, 90.0), (1, 10.0), (0, 90.0)],
        state: "ALARM",
        window: &[90.0, 10.0, 90.0],
        deciding: &[90.0, 90.0],
    },
    Row {
        // The same alternating pattern one value apart, so the rule is not read off one pair of
        // numbers: the two breaching minutes are the justification and the clean one between them
        // is not.
        case: "a 2-of-3 window of alternating breaching and clear periods",
        comparison: "GreaterThanOrEqualToThreshold",
        evaluation_periods: 3,
        datapoints_to_alarm: 2,
        published: &[(2, 99.0), (1, 1.0), (0, 99.0)],
        state: "ALARM",
        window: &[99.0, 1.0, 99.0],
        deciding: &[99.0, 99.0],
    },
    Row {
        // A value exactly ON the threshold under the STRICT operator does not breach, so a 2-of-2
        // alarm reaches OK — and one non-breaching period (N - M + 1) is the whole justification,
        // however many of them the window held.
        case: "a 2-of-2 window exactly at the threshold under the strict operator",
        comparison: "GreaterThanThreshold",
        evaluation_periods: 2,
        datapoints_to_alarm: 2,
        published: &[(1, THRESHOLD), (0, THRESHOLD)],
        state: "OK",
        window: &[THRESHOLD, THRESHOLD],
        deciding: &[THRESHOLD],
    },
    Row {
        // The or-equal-to form of the same relation over the same series reads the other way, and
        // the record follows the comparison that decided it: both periods breach and both are the
        // justification of the ALARM.
        case: "a 2-of-2 window exactly at the threshold under the or-equal-to operator",
        comparison: "GreaterThanOrEqualToThreshold",
        evaluation_periods: 2,
        datapoints_to_alarm: 2,
        published: &[(1, THRESHOLD), (0, THRESHOLD)],
        state: "ALARM",
        window: &[THRESHOLD, THRESHOLD],
        deciding: &[THRESHOLD, THRESHOLD],
    },
    Row {
        // The other relation, at the same edge: "not less than" is what a value on the threshold
        // reads as under `LessThanThreshold`.
        case: "a less-than alarm whose window sits exactly on the threshold",
        comparison: "LessThanThreshold",
        evaluation_periods: 2,
        datapoints_to_alarm: 2,
        published: &[(1, THRESHOLD), (0, THRESHOLD)],
        state: "OK",
        window: &[THRESHOLD, THRESHOLD],
        deciding: &[THRESHOLD],
    },
    Row {
        // A wider look-back: two breaching periods are one short of M, and the three clean ones
        // are exactly the OK direction's minimum — the two breaching ones are left out.
        case: "a 3-of-5 window holding OK on its three clean periods",
        comparison: "GreaterThanThreshold",
        evaluation_periods: 5,
        datapoints_to_alarm: 3,
        published: &[(4, 1.0), (3, 1.0), (2, 1.0), (1, 99.0), (0, 99.0)],
        state: "OK",
        window: &[1.0, 1.0, 1.0, 99.0, 99.0],
        deciding: &[1.0, 1.0, 1.0],
    },
    Row {
        // An M of one over a four-period window: a single breaching period is the whole reason the
        // alarm fired, and the three clean ones are not.
        case: "a 1-of-4 window with a single breaching period",
        comparison: "GreaterThanThreshold",
        evaluation_periods: 4,
        datapoints_to_alarm: 1,
        published: &[(3, 1.0), (2, 1.0), (1, 1.0), (0, 99.0)],
        state: "ALARM",
        window: &[1.0, 1.0, 1.0, 99.0],
        deciding: &[99.0],
    },
];

/// Whether `value` breaches `THRESHOLD` under the row's comparison — the predicate the state the
/// record explains was decided by, so an entry the record names has to read this way.
fn breaches(row: &Row, value: f64) -> bool {
    match row.comparison {
        "GreaterThanThreshold" => value > THRESHOLD,
        "GreaterThanOrEqualToThreshold" => value >= THRESHOLD,
        "LessThanThreshold" => value < THRESHOLD,
        "LessThanOrEqualToThreshold" => value <= THRESHOLD,
        other => panic!("case {:?}: unknown comparison {other:?}", row.case),
    }
}

/// The alarm `name` as the row configures it.
fn alarm_of(row: &Row, name: &str) -> Value {
    json!({
        "AlarmName": name,
        "Namespace": NAMESPACE,
        "MetricName": METRIC,
        "Dimensions": [{"Name": SERIES_DIMENSION, "Value": name}],
        "Statistic": "Maximum",
        "Period": PERIOD_SECS,
        "EvaluationPeriods": row.evaluation_periods,
        "DatapointsToAlarm": row.datapoints_to_alarm,
        "Threshold": THRESHOLD,
        "ComparisonOperator": row.comparison,
        "TreatMissingData": "missing",
        "ActionsEnabled": false,
    })
}

/// Publish the row's values, each into the period it names.
async fn publish(router: &MultiServiceRouter, name: &str, row: &Row) {
    #[allow(clippy::cast_precision_loss)]
    let period = PERIOD_SECS as f64;
    let newest = graded_window_stamp(period);
    let data: Vec<Value> = row
        .published
        .iter()
        .map(|(back, value)| {
            #[allow(clippy::cast_precision_loss)]
            let back = *back as f64;
            json!({
                "MetricName": METRIC,
                "Dimensions": [{"Name": SERIES_DIMENSION, "Value": name}],
                "Value": value,
                "Timestamp": newest - back * period,
            })
        })
        .collect();
    ok(
        router,
        "PutMetricData",
        &json!({"Namespace": NAMESPACE, "MetricData": data}),
    )
    .await;
}

/// Look again until the alarm `name` reports `wanted` WITH the record that explains it, or until a
/// generous deadline passes — the wait is for the condition, not for a span of the clock.
async fn until_explained(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    wanted: &str,
) -> Value {
    let deadline = Instant::now() + WORK_WAIT;
    loop {
        let body = ok(router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await;
        let alarm = body.pointer("/MetricAlarms/0").cloned().unwrap_or(Value::Null);
        if alarm.get("StateValue").and_then(Value::as_str) == Some(wanted)
            && alarm.get("StateReasonData").is_some()
        {
            return alarm;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {name:?} to reach {wanted} with a decision record, got {alarm}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The values the entries of `evaluatedDatapoints` carry, in the order the record writes them.
fn named_values(case: &str, record: &Value) -> Vec<f64> {
    record
        .get("evaluatedDatapoints")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected evaluatedDatapoints, got {record}"))
        .iter()
        .map(|entry| {
            entry.get("value").and_then(Value::as_f64).unwrap_or_else(|| {
                panic!("case {case:?}: expected the value the period was measured at, got {entry}")
            })
        })
        .collect()
}

/// Whether two lists of measurements are the same list.
fn same(left: &[f64], right: &[f64]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(one, other)| (one - other).abs() < VALUE_TOLERANCE)
}

#[tokio::test]
async fn a_decision_record_names_only_the_datapoints_that_decided_the_state() {
    // Every row needs its datapoints and the evaluation they owe to land in the window it placed
    // them relative to, so the suite starts with room left in the current period.
    #[allow(clippy::cast_precision_loss)]
    let period = PERIOD_SECS as f64;
    wait_for_period_room(period, PERIOD_ROOM_SECS).await;

    let router = build_router();
    let mut names: Vec<String> = Vec::with_capacity(ROWS.len());
    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("justification-{index}");
        ok(&router, "PutMetricAlarm", &alarm_of(row, &name)).await;
        publish(&router, &name, row).await;
        names.push(name);
    }

    for (row, name) in ROWS.iter().zip(&names) {
        let case = row.case;
        let alarm = until_explained(&router, case, name, row.state).await;
        let raw = alarm
            .get("StateReasonData")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let record: Value = serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("case {case:?}: the record is not JSON: {error}"));

        // The window the evaluation graded is reported whole, whichever way its periods read.
        let recent: Vec<f64> = record
            .get("recentDatapoints")
            .and_then(Value::as_array)
            .map(|values| values.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_else(|| panic!("case {case:?}: expected recentDatapoints, got {record}"));
        assert!(
            same(&recent, row.window),
            "case {case:?}: expected the window of values {:?}, got {recent:?} in {record}",
            row.window
        );

        // THE RULE: the record names the justification — that direction's minimum many
        // datapoints, all of them on the side of the comparison the state stands for.
        let named = named_values(case, &record);
        assert!(
            same(&named, row.deciding),
            "case {case:?}: expected the record to name the deciding datapoints {:?}, got \
             {named:?} in {record}",
            row.deciding
        );
        let minimum = if row.state == "ALARM" {
            row.datapoints_to_alarm
        } else {
            row.evaluation_periods - row.datapoints_to_alarm + 1
        };
        assert_eq!(
            i64::try_from(named.len()).ok(),
            Some(minimum),
            "case {case:?}: a {} record names the {minimum} datapoints that direction needed, got \
             {record}",
            row.state
        );
        let wanted_breaching = row.state == "ALARM";
        for value in &named {
            assert_eq!(
                breaches(row, *value),
                wanted_breaching,
                "case {case:?}: a {} record names only datapoints that read {} {THRESHOLD} under \
                 {}, got {value} in {record}",
                row.state,
                if wanted_breaching { "past" } else { "within" },
                row.comparison
            );
        }

        // Each named period is a period of the window: its instant is on the period grid, and the
        // value it names is one the window really held there.
        for entry in record
            .get("evaluatedDatapoints")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let at = entry
                .get("timestamp")
                .and_then(Value::as_str)
                .and_then(document_instant_secs)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every entry names the period it stands for, got {entry}")
                });
            assert!(
                at.rem_euclid(period) == 0.0,
                "case {case:?}: a named period begins on a {period}-second boundary, got {at} in \
                 {record}"
            );
        }

        // The sentence beside the document cites the same datapoints, so the two halves of one
        // record agree about what decided the state.
        let reason = alarm
            .get("StateReason")
            .and_then(Value::as_str)
            .unwrap_or_default();
        for value in &named {
            assert!(
                reason.contains(&format!("{value:.1} (")),
                "case {case:?}: expected the StateReason to cite the deciding value {value}, got \
                 {reason:?}"
            );
        }

        // And the history item of the transition that stored the record embeds that same
        // document, which is where a client reads the justification after the fact.
        let history = ok(
            &router,
            "DescribeAlarmHistory",
            &json!({"AlarmName": name, "HistoryItemType": "StateUpdate"}),
        )
        .await;
        let item = history
            .pointer("/AlarmHistoryItems/0/HistoryData")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected a transition item, got {history}"));
        let parsed: Value = serde_json::from_str(item)
            .unwrap_or_else(|error| panic!("case {case:?}: HistoryData is not JSON: {error}"));
        assert_eq!(
            parsed.pointer("/newState/stateReasonData"),
            Some(&record),
            "case {case:?}: the history item embeds the record the alarm reports, got {item}"
        );
    }
}
