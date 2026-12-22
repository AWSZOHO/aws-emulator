// SPDX-License-Identifier: CC0-1.0

//! What `MetricAlarm$StateReasonData` names: the WINDOW the evaluation graded under
//! `recentDatapoints`, and the periods its verdict RESTS ON under `evaluatedDatapoints`, oldest
//! first.
//!
//! `MetricAlarm$StateReasonData` is "An explanation for the alarm state, in JSON format."
//! (`smithy_query(query="shape",shape="MetricAlarm")`), so the model fixes no member of the
//! document and what a client parses out of it is recorded behaviour. The rule this suite pins:
//!
//! * the document names the periods the verdict RESTS ON — the alarm's `DatapointsToAlarm`
//!   breaching periods for a state the breaching ones decided ("The number of data points that
//!   must be breaching to trigger the alarm"), and `EvaluationPeriods - DatapointsToAlarm + 1`
//!   non-breaching ones for a state the non-breaching ones decided — and not the whole window, so
//!   an "M out of N" alarm's record names M of its periods and leaves out the ones that read
//!   against the direction the state was decided in;
//! * the entries are written OLDEST FIRST, the order the window of values beside them
//!   (`recentDatapoints`) is written in, each one period apart and all of them inside the span the
//!   record opens at (`startDate`);
//! * an entry for a period a datapoint was measured over carries the value the statistic took and
//!   the observations it folded, and an entry for a period the series held nothing over carries
//!   neither — nothing was measured over it to report;
//! * all three read surfaces that project the member (`DescribeAlarms`,
//!   `DescribeAlarmsForMetric` and the `StateUpdate` item of `DescribeAlarmHistory`) serve the
//!   one document the evaluation stored.
//!
//! The rows differ along what the rule generalises over: which member configured the statistic,
//! how many periods the window covers, how many of them the alarm needs (its M), which direction
//! the state went, and how much of the window the series actually held.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    build_router, document_instant_secs, graded_window_stamp, ok, reason_statistic_member,
    wait_for_period_room, LOOK_INTERVAL, WORK_WAIT,
};

/// The namespace every alarm of this suite watches.
const NAMESPACE: &str = "Custom/GradedWindow";

/// The metric every alarm of this suite watches; the rows are told apart by this dimension, so
/// each row has a series of its own and all of them share one emulator.
const METRIC: &str = "Latency";

/// The dimension a row's own series is named by.
const SERIES_DIMENSION: &str = "Series";

/// The `Period` every alarm of this suite grades, in seconds.
const PERIOD_SECS: i64 = 60;

/// The threshold every alarm of this suite compares its folded window against.
const THRESHOLD: f64 = 10.0;

/// A value above [`THRESHOLD`], so the period it fills reads as breaching.
const BREACHING: f64 = 100.0;

/// A value below [`THRESHOLD`], so the period it fills reads as not breaching.
const CLEAN: f64 = 1.0;

/// How much of the current period a row needs for its publish, the evaluation the write owes and
/// the reads that follow to land in the window the row placed its datapoints relative to.
const PERIOD_ROOM_SECS: f64 = 25.0;

/// How close two instants a document writes may be and still count as the same instant: both are
/// whole seconds on the period grid, so this leaves room for the rendering's own rounding alone.
const INSTANT_TOLERANCE_SECS: f64 = 1e-6;

/// One row: an alarm, the series it grades and the window its record must report.
struct Row {
    /// What this row varies, named by every assertion it makes.
    case: &'static str,
    /// The request member the row's statistic arrives on (`Statistic` or `ExtendedStatistic`).
    configured_on: &'static str,
    /// The statistic the row's alarm folds each period by.
    statistic: &'static str,
    /// The alarm's `EvaluationPeriods` — how many periods its record must name.
    evaluation_periods: i64,
    /// The alarm's `DatapointsToAlarm`, where the row names one.
    datapoints_to_alarm: Option<i64>,
    /// The alarm's `TreatMissingData`.
    treat_missing_data: &'static str,
    /// The values the row publishes, as `(periods back from the newest graded period, value)`.
    published: &'static [(i64, f64)],
    /// The state the row's evaluation must reach.
    state: &'static str,
    /// The values the window HELD, oldest first — what `recentDatapoints` must report.
    window: &'static [f64],
    /// How many entries `evaluatedDatapoints` must hold: the minimum of the direction the state
    /// was decided in, counting the periods a missing-data arm stood in for among them.
    deciding: usize,
    /// The values those entries carry, oldest first — empty where every period the verdict rests
    /// on was stood in for by the missing-data arm, which measured nothing to report.
    names: &'static [f64],
}

/// The table: one row per shape the rule generalises over.
const ROWS: &[Row] = &[
    Row {
        case: "a basic statistic whose every period breached",
        configured_on: "Statistic",
        statistic: "Average",
        evaluation_periods: 3,
        datapoints_to_alarm: None,
        treat_missing_data: "missing",
        published: &[(2, BREACHING), (1, BREACHING), (0, BREACHING)],
        state: "ALARM",
        window: &[BREACHING, BREACHING, BREACHING],
        // A 3-of-3 alarm needs all three of its periods to breach, so all three are its
        // justification.
        deciding: 3,
        names: &[BREACHING, BREACHING, BREACHING],
    },
    Row {
        // The M-of-N case: ONE breaching period reaches an M of one, and that single period is
        // the whole justification of the state — the two clean ones are no part of why it was
        // reached.
        case: "a 1-of-3 window with one breaching period",
        configured_on: "Statistic",
        statistic: "Maximum",
        evaluation_periods: 3,
        datapoints_to_alarm: Some(1),
        treat_missing_data: "missing",
        published: &[(2, CLEAN), (1, CLEAN), (0, BREACHING)],
        state: "ALARM",
        window: &[CLEAN, CLEAN, BREACHING],
        deciding: 1,
        names: &[BREACHING],
    },
    Row {
        // The other direction over a mixed window: one period breaches and the alarm needs all
        // three to, so it reports OK — on the one clean period that makes three breaches
        // impossible inside the window.
        case: "a 3-of-3 window one breaching period short",
        configured_on: "Statistic",
        statistic: "Minimum",
        evaluation_periods: 3,
        datapoints_to_alarm: None,
        treat_missing_data: "missing",
        published: &[(2, CLEAN), (1, BREACHING), (0, CLEAN)],
        state: "OK",
        window: &[CLEAN, BREACHING, CLEAN],
        deciding: 1,
        names: &[CLEAN],
    },
    Row {
        // A percentile over a window the series only partly filled: the arm substitutes a
        // datapoint for the two periods it held nothing over, and those periods are named with
        // no measurement of them beside the one that was measured.
        case: "a percentile over a window the series only partly filled",
        configured_on: "ExtendedStatistic",
        statistic: "p90",
        evaluation_periods: 3,
        datapoints_to_alarm: None,
        treat_missing_data: "breaching",
        published: &[(0, BREACHING)],
        state: "ALARM",
        window: &[BREACHING],
        // Every one of the three periods reads as breaching — one measured, two substituted — and
        // a 3-of-3 alarm rests on all three.
        deciding: 3,
        names: &[BREACHING],
    },
    Row {
        // The reported case: a look-back the series held NOTHING over, decided by the arm alone.
        case: "a look-back the series held nothing over",
        configured_on: "ExtendedStatistic",
        statistic: "p90",
        evaluation_periods: 3,
        datapoints_to_alarm: None,
        treat_missing_data: "breaching",
        published: &[],
        state: "ALARM",
        window: &[],
        // Three substituted breaching periods are the whole justification, and none of them
        // measured anything to report.
        deciding: 3,
        names: &[],
    },
    Row {
        // A two-period window, so the rule is not read off one width alone.
        case: "a two-period window the arm filled from one measured period",
        configured_on: "Statistic",
        statistic: "Maximum",
        evaluation_periods: 2,
        datapoints_to_alarm: None,
        treat_missing_data: "breaching",
        published: &[(0, BREACHING)],
        state: "ALARM",
        window: &[BREACHING],
        deciding: 2,
        names: &[BREACHING],
    },
];

/// The alarm `name` as the row configures it.
fn alarm_of(row: &Row, name: &str) -> Value {
    let mut request = json!({
        "AlarmName": name,
        "Namespace": NAMESPACE,
        "MetricName": METRIC,
        "Dimensions": [{"Name": SERIES_DIMENSION, "Value": name}],
        "Period": PERIOD_SECS,
        "EvaluationPeriods": row.evaluation_periods,
        "Threshold": THRESHOLD,
        "ComparisonOperator": "GreaterThanThreshold",
        "TreatMissingData": row.treat_missing_data,
        "ActionsEnabled": false,
    });
    request[row.configured_on] = json!(row.statistic);
    if let Some(minimum) = row.datapoints_to_alarm {
        request["DatapointsToAlarm"] = json!(minimum);
    }
    request
}

/// Publish the row's values, each into the period it names.
async fn publish(router: &MultiServiceRouter, name: &str, row: &Row) {
    if row.published.is_empty() {
        return;
    }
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

/// Look again until the alarm `name` reports `wanted` WITH the record that explains it, or until
/// a generous deadline passes — the wait is for the condition, not for a span of the clock.
async fn until_explained(router: &MultiServiceRouter, case: &str, name: &str, wanted: &str) -> String {
    let deadline = Instant::now() + WORK_WAIT;
    loop {
        let body = ok(router, "DescribeAlarms", &json!({"AlarmNames": [name]})).await;
        let alarm = body.pointer("/MetricAlarms/0").cloned().unwrap_or(Value::Null);
        if alarm.get("StateValue").and_then(Value::as_str) == Some(wanted) {
            if let Some(record) = alarm.get("StateReasonData").and_then(Value::as_str) {
                return record.to_string();
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {name:?} to reach {wanted} with a decision record, got {alarm}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The instants the record's entries name, in the order the record writes them.
fn entry_instants(case: &str, entries: &[Value]) -> Vec<f64> {
    entries
        .iter()
        .map(|entry| {
            entry
                .get("timestamp")
                .and_then(Value::as_str)
                .and_then(document_instant_secs)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every entry names the period it stands for, got {entry}")
                })
        })
        .collect()
}

#[tokio::test]
async fn a_decision_record_names_the_periods_its_verdict_rests_on_oldest_first() {
    // Every row needs its datapoints and the evaluation they owe to land in the window it placed
    // them relative to, so the suite starts with room left in the current period.
    #[allow(clippy::cast_precision_loss)]
    let period = PERIOD_SECS as f64;
    wait_for_period_room(period, PERIOD_ROOM_SECS).await;

    let router = build_router();
    let mut names: Vec<String> = Vec::with_capacity(ROWS.len());
    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("graded-window-{index}");
        ok(&router, "PutMetricAlarm", &alarm_of(row, &name)).await;
        publish(&router, &name, row).await;
        names.push(name);
    }

    for (row, name) in ROWS.iter().zip(&names) {
        let case = row.case;
        let raw = until_explained(&router, case, name, row.state).await;
        let record: Value = serde_json::from_str(&raw)
            .unwrap_or_else(|error| panic!("case {case:?}: the record is not JSON: {error}"));

        // The statistic the fold was performed by, so the row is reading the record of the alarm
        // it configured.
        let member = reason_statistic_member(row.configured_on);
        assert_eq!(
            record.get(member).and_then(Value::as_str),
            Some(row.statistic),
            "case {case:?}: expected the statistic under {member}, got {record}"
        );

        // ONE entry per period the verdict rests on.
        let entries = record
            .get("evaluatedDatapoints")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected evaluatedDatapoints, got {record}"));
        assert_eq!(
            entries.len(),
            row.deciding,
            "case {case:?}: expected one entry per deciding period ({}), got {record}",
            row.deciding
        );

        // Oldest first, one period apart, and inside the span the record opens at.
        let instants = entry_instants(case, &entries);
        for pair in instants.windows(2) {
            let [older, newer] = pair else { continue };
            assert!(
                (newer - older - period).abs() < INSTANT_TOLERANCE_SECS,
                "case {case:?}: expected the periods one after another, {period} seconds apart, \
                 got {instants:?}"
            );
        }
        let start_date = record
            .get("startDate")
            .and_then(Value::as_str)
            .and_then(document_instant_secs)
            .unwrap_or_else(|| panic!("case {case:?}: expected a startDate, got {record}"));
        let oldest = instants
            .first()
            .copied()
            .unwrap_or_else(|| panic!("case {case:?}: expected a first entry, got {record}"));
        assert!(
            oldest - start_date > -INSTANT_TOLERANCE_SECS,
            "case {case:?}: every entry sits inside the span the record opens at \
             ({start_date}), got {oldest} in {record}"
        );

        // The window of values is what the evaluation HELD, while the entries carry the values of
        // the periods the verdict rests on — a sub-list of that window, in the same oldest-first
        // order.
        let recent: Vec<f64> = record
            .get("recentDatapoints")
            .and_then(Value::as_array)
            .map(|values| values.iter().filter_map(Value::as_f64).collect())
            .unwrap_or_else(|| panic!("case {case:?}: expected recentDatapoints, got {record}"));
        assert_eq!(
            recent,
            row.window.to_vec(),
            "case {case:?}: expected the window of values {:?}, got {record}",
            row.window
        );
        let measured: Vec<f64> = entries
            .iter()
            .filter_map(|entry| entry.get("value").and_then(Value::as_f64))
            .collect();
        assert_eq!(
            measured,
            row.names.to_vec(),
            "case {case:?}: the entries must carry the deciding values {:?}, got {record}",
            row.names
        );

        // A period a datapoint was measured over reports what was measured; a period the series
        // held nothing over reports no measurement at all.
        for entry in &entries {
            let value = entry.get("value").and_then(Value::as_f64);
            let samples = entry.get("sampleCount").and_then(Value::as_f64);
            match value {
                Some(_) => assert!(
                    samples.is_some_and(|count| count > 0.0),
                    "case {case:?}: a measured period counts the observations it folded, got \
                     {entry}"
                ),
                None => assert!(
                    samples.is_none(),
                    "case {case:?}: a period nothing was measured over reports no measurement, \
                     got {entry}"
                ),
            }
        }

        // The metric-scoped read serves the same document, byte for byte …
        let mut for_metric = json!({
            "Namespace": NAMESPACE,
            "MetricName": METRIC,
            "Dimensions": [{"Name": SERIES_DIMENSION, "Value": name}],
            "Period": PERIOD_SECS,
        });
        for_metric[row.configured_on] = json!(row.statistic);
        let by_metric = ok(&router, "DescribeAlarmsForMetric", &for_metric).await;
        assert_eq!(
            by_metric
                .pointer("/MetricAlarms/0/StateReasonData")
                .and_then(Value::as_str),
            Some(raw.as_str()),
            "case {case:?}: the metric-scoped read serves the stored record, got {by_metric}"
        );

        // … and so does the history item of the transition that stored it, which embeds the
        // record as the document it is.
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
