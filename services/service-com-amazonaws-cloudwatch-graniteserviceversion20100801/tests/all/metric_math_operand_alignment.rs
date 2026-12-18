// SPDX-License-Identifier: CC0-1.0

//! How a metric-math expression over TWO series lines the two up, end to end over the wire.
//!
//! The rule under test: **a binary operator over two time series is evaluated per time stamp,
//! reading an operand that reported nothing at a time stamp as 0 there, so the expression
//! answers every time stamp AT LEAST ONE operand carries a datapoint at — whichever operator
//! combines them. A time stamp neither operand reported is in neither series and is answered
//! not at all, and a time stamp whose two values leave the operator no finite number (a quotient
//! or a remainder whose divisor is the absent side's 0) carries no value either.**
//!
//! "A math expression can use the `Id` of the other metrics or queries to refer to those
//! metrics" (`smithy_query(query="doc",shape="MetricDataQuery",member="Expression")`) is how
//! each row's expression names the two series it combines, and every value below is read back
//! through `GetMetricData` over the datapoints `PutMetricData` wrote.
//!
//! The rows differ along what the rule generalises over: which operator combines the two series,
//! which operand is the one with the hole, how the two series overlap (fully, partially, in one
//! period only, in none at all, and against a series nothing was ever published into), how many
//! datapoints each carries, the `Period` the two are folded into, and whether the expression
//! scales the quotient or closes the hole with a `FILL`.

use std::collections::BTreeMap;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, ok};

/// The namespace every series of this suite is published under.
const NAMESPACE: &str = "MyApp/OperandAlignment";

/// One minute, in the epoch seconds a published time stamp carries.
const MINUTE: f64 = 60.0;

/// The widest `Period` a row folds its datapoints into, and so the alignment the window every
/// row is read over is laid on.
const WIDEST_PERIOD: f64 = 300.0;

/// How close two computed values have to be to count as the same number.
const TOLERANCE: f64 = 1e-9;

/// The ids the three queries of every row carry.
const LEFT_ID: &str = "m1";
const RIGHT_ID: &str = "m2";
const EXPRESSION_ID: &str = "e1";

/// An instant half an hour in the past, aligned to the widest period a row reads at: recent
/// enough to sit inside every retention tier, and aligned so a row reading at 60 and one reading
/// at 300 lay their windows on the same instants.
fn base_time() -> f64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    (now / WIDEST_PERIOD).floor() * WIDEST_PERIOD - 30.0 * MINUTE
}

/// One row of the table: the two series it publishes, the expression over them, and the
/// `(offset from the base in seconds, value)` pairs the expression's result must carry.
struct Row {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The `(minute offset from the base, value)` datapoints of the left operand's series.
    left: &'static [(f64, f64)],
    /// The same for the right operand's series.
    right: &'static [(f64, f64)],
    /// The expression the returning query carries.
    expression: &'static str,
    /// The `Period` the two series are folded into and the expression is answered at.
    period: i64,
    /// The `(offset from the base in seconds, value)` pairs the expression must answer with.
    expected: &'static [(f64, f64)],
    /// Whether the expression's instants must equal the UNION of the two operands' own instants,
    /// as the response itself reports them. False for a row some of whose buckets leave the
    /// operator no finite number, which is a value the result cannot carry.
    unions: bool,
}

/// The table: one row per way the rule's inputs differ.
const ROWS: &[Row] = &[
    Row {
        // The shape a 5xx rate is derived in: the numerator reported nothing in an earlier
        // minute the denominator did, so the rate of that minute is the numerator's 0 over what
        // the denominator reported.
        case: "a scaled rate whose numerator is idle in an earlier period",
        left: &[(1.0, 6.0)],
        right: &[(0.0, 1.0), (1.0, 8.0)],
        expression: "100 * m1 / m2",
        period: 60,
        expected: &[(0.0, 0.0), (MINUTE, 75.0)],
        unions: true,
    },
    Row {
        // The other side of the same quotient: the denominator is the operand with the hole, and
        // the filled 0 divides into no finite number, so that period carries no value.
        case: "a scaled rate whose denominator is idle in an earlier period",
        left: &[(0.0, 10.0), (1.0, 4.0)],
        right: &[(1.0, 8.0)],
        expression: "100 * m1 / m2",
        period: 60,
        expected: &[(MINUTE, 50.0)],
        unions: false,
    },
    Row {
        // The scaling is not what decides it: the bare quotient reads each absent operand the
        // same way, so the numerator's hole is a 0 and the denominator's is a dropped period.
        case: "a bare quotient over partially overlapping series",
        left: &[(0.0, 10.0), (2.0, 4.0)],
        right: &[(0.0, 5.0), (1.0, 2.0)],
        expression: "m1 / m2",
        period: 60,
        expected: &[(0.0, 2.0), (MINUTE, 0.0)],
        unions: false,
    },
    Row {
        // A product over a period only one side reported is that side's value times the absent
        // side's 0 — a datapoint of its own rather than a hole.
        case: "a product over partially overlapping series",
        left: &[(0.0, 10.0), (2.0, 4.0)],
        right: &[(0.0, 3.0)],
        expression: "m1 * m2",
        period: 60,
        expected: &[(0.0, 30.0), (2.0 * MINUTE, 0.0)],
        unions: true,
    },
    Row {
        case: "a remainder whose divisor is idle in an earlier period",
        left: &[(0.0, 10.0), (1.0, 7.0)],
        right: &[(1.0, 4.0)],
        expression: "m1 % m2",
        period: 60,
        expected: &[(MINUTE, 3.0)],
        unions: false,
    },
    Row {
        case: "a power whose base is idle in an earlier period",
        left: &[(0.0, 2.0), (1.0, 3.0)],
        right: &[(1.0, 4.0)],
        expression: "m1 ^ m2",
        period: 60,
        expected: &[(0.0, 1.0), (MINUTE, 81.0)],
        unions: true,
    },
    Row {
        // Series that share no period still answer both periods: each is one operand's value
        // against the other's filled 0, so the one whose divisor is that 0 is dropped.
        case: "operands that overlap in no period",
        left: &[(0.0, 10.0)],
        right: &[(1.0, 5.0)],
        expression: "m1 / m2",
        period: 60,
        expected: &[(MINUTE, 0.0)],
        unions: false,
    },
    Row {
        // Against a series nothing was ever published into every bucket divides by that
        // series' filled 0, so the quotient has no finite value anywhere.
        case: "a quotient against a series nothing was published into",
        left: &[(0.0, 10.0), (1.0, 4.0)],
        right: &[],
        expression: "m1 / m2",
        period: 60,
        expected: &[],
        unions: false,
    },
    Row {
        // Fully overlapping series: nothing is filled at all, so every period is answered from
        // the two values it holds.
        case: "a quotient over series that overlap in every period",
        left: &[(0.0, 10.0), (1.0, 20.0), (2.0, 9.0)],
        right: &[(0.0, 5.0), (1.0, 4.0), (2.0, 3.0)],
        expression: "m1 / m2",
        period: 60,
        expected: &[(0.0, 2.0), (MINUTE, 5.0), (2.0 * MINUTE, 3.0)],
        unions: true,
    },
    Row {
        // A wider period folds several minutes into one window, and the rule holds over those
        // windows: the second window is the denominator's alone, so the numerator reads 0 there.
        case: "a quotient read at a five-minute period",
        left: &[(0.0, 6.0), (1.0, 4.0)],
        right: &[(0.0, 4.0), (6.0, 2.0)],
        expression: "100 * m1 / m2",
        period: 300,
        expected: &[(0.0, 250.0), (WIDEST_PERIOD, 0.0)],
        unions: true,
    },
    Row {
        // The recorded shape: a hole INSIDE one series, which the product values 0 and keeps, so
        // the result carries one bucket per period of the window rather than a shortened series.
        case: "a product over a series with a hole between two reported periods",
        left: &[(0.0, 10.0), (1.0, 20.0), (2.0, 40.0)],
        right: &[(0.0, 1.0), (2.0, 3.0)],
        expression: "m1 * m2",
        period: 60,
        expected: &[(0.0, 10.0), (MINUTE, 0.0), (2.0 * MINUTE, 120.0)],
        unions: true,
    },
    Row {
        // A period NEITHER operand reported is answered by neither: over two series nothing was
        // ever published into there is no time stamp to answer at all.
        case: "two series nothing was published into",
        left: &[],
        right: &[],
        expression: "m1 + m2",
        period: 60,
        expected: &[],
        unions: true,
    },
    Row {
        // A sum reads the absent operand the same way every other operator does, which is what
        // makes the reading the TIME STAMP's rather than the operator's.
        case: "a sum over the same partially overlapping series",
        left: &[(0.0, 10.0), (2.0, 4.0)],
        right: &[(0.0, 3.0)],
        expression: "m1 + m2",
        period: 60,
        expected: &[(0.0, 13.0), (2.0 * MINUTE, 4.0)],
        unions: true,
    },
    Row {
        // What a client writes to get the dropped period back: filling the sparse operand gives
        // it a datapoint in every period of the window, so the rate is answered wherever the
        // other operand has one.
        case: "a scaled rate whose idle numerator is filled with a zero",
        left: &[(1.0, 6.0)],
        right: &[(0.0, 1.0), (1.0, 8.0)],
        expression: "100 * FILL(m1, 0) / m2",
        period: 60,
        expected: &[(0.0, 0.0), (MINUTE, 75.0)],
        unions: true,
    },
];

/// Publish one row's series: one datum per `(minute offset, value)` pair, under the dimension
/// that keys this row's own series.
async fn publish(router: &MultiServiceRouter, metric: &str, base: f64, points: &[(f64, f64)]) {
    if points.is_empty() {
        return;
    }
    let data: Vec<Value> = points
        .iter()
        .map(|(minute, value)| {
            json!({
                "MetricName": metric,
                "Value": value,
                "Unit": "Count",
                "Timestamp": base + minute * MINUTE,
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

/// The three queries one row reads: the two series it combines, each returning its own data, and
/// the expression over them.
fn queries(index: usize, row: &Row) -> Value {
    let read = |id: &str, metric: String| {
        json!({
            "Id": id,
            "ReturnData": true,
            "MetricStat": {
                "Metric": {"Namespace": NAMESPACE, "MetricName": metric},
                "Period": row.period,
                "Stat": "Sum",
            },
        })
    };
    json!([
        read(LEFT_ID, format!("Left{index}")),
        read(RIGHT_ID, format!("Right{index}")),
        {
            "Id": EXPRESSION_ID,
            "Expression": row.expression,
            "ReturnData": true,
            "Period": row.period,
        },
    ])
}

/// What one `GetMetricData` call answers for a row: each result's `(timestamps, values)` by `Id`,
/// oldest first.
async fn read_results(
    router: &MultiServiceRouter,
    index: usize,
    row: &Row,
    base: f64,
) -> BTreeMap<String, (Vec<f64>, Vec<f64>)> {
    let body = ok(
        router,
        "GetMetricData",
        &json!({
            "MetricDataQueries": queries(index, row),
            "StartTime": base,
            "EndTime": base + 15.0 * MINUTE,
            "ScanBy": "TimestampAscending",
        }),
    )
    .await;
    body.get("MetricDataResults")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|result| {
            let id = result.get("Id").and_then(Value::as_str)?.to_string();
            let numbers = |member: &str| -> Vec<f64> {
                result
                    .get(member)
                    .and_then(Value::as_array)
                    .map(|many| many.iter().filter_map(Value::as_f64).collect())
                    .unwrap_or_default()
            };
            Some((id, (numbers("Timestamps"), numbers("Values"))))
        })
        .collect()
}

/// The instants of one result, as offsets from `base`, in time order.
fn offsets(results: &BTreeMap<String, (Vec<f64>, Vec<f64>)>, id: &str, base: f64) -> Vec<f64> {
    let mut found: Vec<f64> = results
        .get(id)
        .map(|(timestamps, _)| timestamps.iter().map(|at| at - base).collect())
        .unwrap_or_default();
    found.sort_by(f64::total_cmp);
    found
}

#[tokio::test]
async fn a_two_series_expression_answers_every_instant_either_operand_reports() {
    let router = build_router();
    let base = base_time();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        publish(&router, &format!("Left{index}"), base, row.left).await;
        publish(&router, &format!("Right{index}"), base, row.right).await;

        let results = read_results(&router, index, row, base).await;
        let (timestamps, values) = results
            .get(EXPRESSION_ID)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no result for {EXPRESSION_ID}"));
        let answered: Vec<(f64, f64)> = timestamps
            .iter()
            .map(|at| at - base)
            .zip(values.iter().copied())
            .collect();

        assert_eq!(
            answered.len(),
            row.expected.len(),
            "case {case:?} ({}): expected {:?}, got {answered:?}",
            row.expression,
            row.expected
        );
        for ((offset, value), (wanted_offset, wanted)) in answered.iter().zip(row.expected) {
            assert!(
                (offset - wanted_offset).abs() < TOLERANCE && (value - wanted).abs() < TOLERANCE,
                "case {case:?} ({}): expected {:?}, got {answered:?}",
                row.expression,
                row.expected
            );
        }

        // The invariant a client that zips the result with its operands relies on, on every row:
        // an expression answers no instant NEITHER operand reports, as the very same response
        // reports them.
        let left = offsets(&results, LEFT_ID, base);
        let right = offsets(&results, RIGHT_ID, base);
        let union: Vec<f64> = {
            let mut all = left.clone();
            all.extend(right.iter().copied());
            all.sort_by(f64::total_cmp);
            all.dedup_by(|one, other| (*one - *other).abs() < TOLERANCE);
            all
        };
        let reached = offsets(&results, EXPRESSION_ID, base);
        for at in &reached {
            assert!(
                union.iter().any(|other| (other - at).abs() < TOLERANCE),
                "case {case:?} ({}): {at} is an instant neither operand reports ({left:?} and \
                 {right:?}), got {reached:?}",
                row.expression
            );
        }
        // And where no bucket leaves the operator a value it cannot carry, the instants are
        // exactly that union: a period only one operand reported is answered, not dropped.
        if row.unions {
            assert_eq!(
                reached.len(),
                union.len(),
                "case {case:?} ({}): expected every instant either operand carries ({union:?}, \
                 from {left:?} and {right:?}), got {reached:?}",
                row.expression
            );
            for (at, wanted) in reached.iter().zip(&union) {
                assert!(
                    (at - wanted).abs() < TOLERANCE,
                    "case {case:?} ({}): expected every instant either operand carries \
                     ({union:?}, from {left:?} and {right:?}), got {reached:?}",
                    row.expression
                );
            }
        }
    }
}
