// SPDX-License-Identifier: CC0-1.0

//! Reading a planned query's result out of the points one DB instance's store holds.
//!
//! `from(bucket:) |> range(…)` produces one record per FIELD of every point in the window —
//! the records carry `_measurement`, the point's tags, `_field`, `_value`, `_time` and the
//! window's `_start` and `_stop` — and `filter` keeps the records its predicate holds for.
//! What is left is grouped into TABLES by everything but `_time` and `_value`, which is the
//! group key `from` gives a read, and each table's rows are reported oldest first.
//!
//! Every value in the result comes from a stored point or from the query's own window:
//! nothing here computes a value of its own.

use ::std::collections::BTreeMap;

use super::super::time_series::Point;
use super::parser::{BinaryOp, Expr, UnaryOp};
use super::plan::Plan;
use super::{FluxFault, Value};

/// What a table's rows share: the window, the series they belong to and the field they
/// carry. Two records differing in any of it belong to two tables.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct GroupKey {
    /// The first instant of the window the read was bounded by.
    pub start_ns: i64,
    /// The instant that window ends at.
    pub stop_ns: i64,
    /// The measurement the series belongs to.
    pub measurement: String,
    /// The tag set that is the rest of the series key.
    pub tags: BTreeMap<String, String>,
    /// The field the rows carry.
    pub field: String,
    /// The `#datatype` of that field's values. Part of the key because a field written
    /// with two types is two series to read back, not one column of mixed cells.
    pub datatype: &'static str,
}

/// One row of a table: when the point was taken and the field value it carried.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The point's own timestamp.
    pub time_ns: i64,
    /// The field's value.
    pub value: Value,
}

/// One table of the result.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// What its rows share.
    pub key: GroupKey,
    /// Its rows, oldest first.
    pub rows: Vec<Row>,
}

/// How deeply one predicate may be walked while it is evaluated.
///
/// An EMULATOR bound on the RECURSION this walk does, beside the width bound above: a
/// predicate is a tree, and walking a tree recursively costs stack in proportion to its
/// depth, which a stack bound rather than a heap bound would end. It is the same bound the
/// parse puts on the nodes one query may build ([`super::parser::MAX_EXPRESSION_NODES`]), so
/// every predicate this endpoint parses is one it can walk, and a tree deeper than any parse
/// can produce is reported rather than walked.
pub const MAX_PREDICATE_DEPTH: usize = super::parser::MAX_EXPRESSION_NODES;

/// How many predicate terms one read may evaluate.
///
/// An EMULATOR bound: the work a read does is the records in its window times the terms of
/// its predicates, and a client chooses both, so the product is bounded rather than left to
/// run as long as it takes. It is far above any read over a store this size — the points one
/// bucket holds are bounded in turn
/// ([`super::super::time_series::MAX_POINTS_PER_BUCKET`]) — and a read past it is reported
/// rather than served slowly.
pub const MAX_PREDICATE_TERMS: u64 = 1_000_000;

/// Read `plan`'s result out of `points` — the points the bucket it names holds.
///
/// Reporting only: the points are read and nothing about them is changed. The caller holds
/// the instance's own store while this runs, which is what [`MAX_PREDICATE_TERMS`] bounds.
pub fn evaluate(plan: &Plan, points: &[Point]) -> Result<Vec<Table>, FluxFault> {
    let mut budget = MAX_PREDICATE_TERMS;
    let mut grouped: BTreeMap<GroupKey, Vec<Row>> = BTreeMap::new();
    for point in points {
        // `range` is the half-open window Flux reads: start inclusive, stop exclusive.
        if point.timestamp_ns < plan.start_ns || point.timestamp_ns >= plan.stop_ns {
            continue;
        }
        for (field, stored) in &point.fields {
            let value = Value::from(stored);
            let record = Record {
                start_ns: plan.start_ns,
                stop_ns: plan.stop_ns,
                time_ns: point.timestamp_ns,
                measurement: &point.measurement,
                tags: &point.tags,
                field,
                value: &value,
            };
            if !kept(plan, &record, &mut budget)? {
                continue;
            }
            let key = GroupKey {
                start_ns: plan.start_ns,
                stop_ns: plan.stop_ns,
                measurement: point.measurement.clone(),
                tags: point.tags.clone(),
                field: field.clone(),
                datatype: value.datatype(),
            };
            grouped.entry(key).or_default().push(Row {
                time_ns: point.timestamp_ns,
                value,
            });
        }
    }
    let mut tables = Vec::with_capacity(grouped.len());
    for (key, mut rows) in grouped {
        rows.sort_by_key(|row| row.time_ns);
        let windowed: Vec<Row> = match plan.limit {
            Some(limit) => rows.into_iter().skip(plan.offset).take(limit).collect(),
            None => rows.into_iter().skip(plan.offset).collect(),
        };
        if windowed.is_empty() {
            continue;
        }
        tables.push(Table {
            key,
            rows: windowed,
        });
    }
    Ok(tables)
}

/// Whether every predicate of the read holds for `record`, spending `budget` as it reads.
fn kept(plan: &Plan, record: &Record<'_>, budget: &mut u64) -> Result<bool, FluxFault> {
    for filter in &plan.filters {
        if !truth(&filter.predicate, &filter.parameter, record, budget)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// One record of the read, as a predicate sees it.
struct Record<'a> {
    start_ns: i64,
    stop_ns: i64,
    time_ns: i64,
    measurement: &'a str,
    tags: &'a BTreeMap<String, String>,
    field: &'a str,
    value: &'a Value,
}

impl Record<'_> {
    /// The column `name` of this record, or nothing when it carries no such column — which
    /// is what a predicate naming a tag this series does not carry reads.
    fn column(&self, name: &str) -> Value {
        match name {
            "_measurement" => Value::Text(self.measurement.to_string()),
            "_field" => Value::Text(self.field.to_string()),
            "_value" => self.value.clone(),
            "_time" => Value::Time(self.time_ns),
            "_start" => Value::Time(self.start_ns),
            "_stop" => Value::Time(self.stop_ns),
            tag => self
                .tags
                .get(tag)
                .map_or(Value::Null, |value| Value::Text(value.clone())),
        }
    }
}

/// Whether `predicate` holds for `record`, with the record read under `parameter`.
///
/// A predicate that does not evaluate to a boolean keeps nothing: a record it cannot decide
/// is a record it does not hold for.
fn truth(
    predicate: &Expr,
    parameter: &str,
    record: &Record<'_>,
    budget: &mut u64,
) -> Result<bool, FluxFault> {
    match evaluated(predicate, parameter, record, budget, 0)? {
        Value::Boolean(held) => Ok(held),
        _ => Ok(false),
    }
}

/// The value `expression` takes for `record`, spending one term of `budget` per term read
/// and refusing to walk deeper than [`MAX_PREDICATE_DEPTH`].
fn evaluated(
    expression: &Expr,
    parameter: &str,
    record: &Record<'_>,
    budget: &mut u64,
    depth: usize,
) -> Result<Value, FluxFault> {
    if depth >= MAX_PREDICATE_DEPTH {
        return Err(FluxFault::Unsupported(format!(
            "this predicate nests deeper than the {MAX_PREDICATE_DEPTH} terms this endpoint \
             evaluates"
        )));
    }
    let depth = depth + 1;
    let Some(left) = budget.checked_sub(1) else {
        return Err(FluxFault::Unsupported(format!(
            "this read evaluates more than the {MAX_PREDICATE_TERMS} predicate terms this \
             endpoint evaluates in one request; narrow its window or its predicates"
        )));
    };
    *budget = left;
    match expression {
        Expr::Literal(value) => Ok(value.clone()),
        Expr::Identifier(name) if name == parameter => Err(FluxFault::Unsupported(
            "a predicate this endpoint evaluates reads columns off its record, as in \
             r._measurement, rather than the record itself"
                .to_string(),
        )),
        Expr::Identifier(name) => Err(FluxFault::Invalid(format!(
            "the predicate reads {name}, which a record of this read does not carry"
        ))),
        Expr::Member { base, name } => match base.as_ref() {
            Expr::Identifier(read) if read == parameter => Ok(record.column(name)),
            _ => Err(FluxFault::Unsupported(format!(
                "a predicate this endpoint evaluates reads {name} off its own record"
            ))),
        },
        Expr::Unary { operator, operand } => {
            let value = evaluated(operand, parameter, record, budget, depth)?;
            match (operator, value) {
                (UnaryOp::Not, Value::Boolean(held)) => Ok(Value::Boolean(!held)),
                (UnaryOp::Negate, Value::Integer(number)) => {
                    Ok(number.checked_neg().map_or(Value::Null, Value::Integer))
                }
                (UnaryOp::Negate, Value::Float(number)) => Ok(Value::Float(-number)),
                (UnaryOp::Negate, Value::Duration(nanos)) => {
                    Ok(nanos.checked_neg().map_or(Value::Null, Value::Duration))
                }
                _ => Ok(Value::Null),
            }
        }
        Expr::Binary {
            operator,
            left,
            right,
        } => {
            let left = evaluated(left, parameter, record, budget, depth)?;
            // `and` and `or` are the language's short-circuiting operators, so the right
            // side is read only when the left side does not already decide the predicate.
            match (operator, &left) {
                (BinaryOp::And, Value::Boolean(false)) => return Ok(Value::Boolean(false)),
                (BinaryOp::Or, Value::Boolean(true)) => return Ok(Value::Boolean(true)),
                _ => {}
            }
            let right = evaluated(right, parameter, record, budget, depth)?;
            Ok(joined(*operator, &left, &right))
        }
        Expr::Function { .. } => Err(FluxFault::Unsupported(
            "a predicate this endpoint evaluates carries no function of its own".to_string(),
        )),
        Expr::Call(call) => Err(FluxFault::Unsupported(format!(
            "the function {}() is not evaluated by this endpoint inside a predicate",
            call.name
        ))),
    }
}

/// What `operator` makes of two values.
fn joined(operator: BinaryOp, left: &Value, right: &Value) -> Value {
    use ::std::cmp::Ordering;

    match operator {
        BinaryOp::And => match (left, right) {
            (Value::Boolean(left), Value::Boolean(right)) => Value::Boolean(*left && *right),
            _ => Value::Null,
        },
        BinaryOp::Or => match (left, right) {
            (Value::Boolean(left), Value::Boolean(right)) => Value::Boolean(*left || *right),
            _ => Value::Null,
        },
        BinaryOp::Equal => Value::Boolean(left.compared(right) == Some(Ordering::Equal)),
        BinaryOp::NotEqual => Value::Boolean(
            left.compared(right)
                .is_some_and(|ordering| ordering != Ordering::Equal),
        ),
        BinaryOp::Less => Value::Boolean(left.compared(right) == Some(Ordering::Less)),
        BinaryOp::LessEqual => Value::Boolean(matches!(
            left.compared(right),
            Some(Ordering::Less | Ordering::Equal)
        )),
        BinaryOp::Greater => Value::Boolean(left.compared(right) == Some(Ordering::Greater)),
        BinaryOp::GreaterEqual => Value::Boolean(matches!(
            left.compared(right),
            Some(Ordering::Greater | Ordering::Equal)
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::super::compile;
    use super::super::super::time_series::FieldValue;
    use super::*;

    /// The instant the cases below are read at.
    const NOW: i64 = 1_767_225_600_000_000_000;

    /// One point of the store below.
    fn point(
        measurement: &str,
        tags: &[(&str, &str)],
        fields: &[(&str, FieldValue)],
        time_ns: i64,
    ) -> Point {
        Point {
            measurement: measurement.to_string(),
            tags: tags
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect(),
            fields: fields
                .iter()
                .map(|(name, value)| ((*name).to_string(), value.clone()))
                .collect(),
            timestamp_ns: time_ns,
        }
    }

    /// The points every case below reads: two measurements, two hosts, two fields and one
    /// point outside the window.
    fn points() -> Vec<Point> {
        vec![
            point(
                "cpu",
                &[("host", "a")],
                &[("value", FieldValue::Float(1.0))],
                NOW - 120_000_000_000,
            ),
            point(
                "cpu",
                &[("host", "a")],
                &[("value", FieldValue::Float(2.0))],
                NOW - 60_000_000_000,
            ),
            point(
                "cpu",
                &[("host", "b")],
                &[
                    ("value", FieldValue::Float(3.0)),
                    ("spare", FieldValue::Integer(4)),
                ],
                NOW - 30_000_000_000,
            ),
            point(
                "mem",
                &[("host", "a")],
                &[("free", FieldValue::Integer(5))],
                NOW - 30_000_000_000,
            ),
            // Older than every window below.
            point(
                "cpu",
                &[("host", "a")],
                &[("value", FieldValue::Float(99.0))],
                NOW - 7_200_000_000_000,
            ),
        ]
    }

    /// The result of `source` over those points, as `(measurement, host, field, values)`
    /// per table.
    fn read(case: &str, source: &str) -> Vec<(String, String, String, Vec<String>)> {
        let plan = compile(source, NOW)
            .unwrap_or_else(|fault| panic!("case {case:?}: {source:?} must plan, got {fault:?}"));
        let tables = evaluate(&plan, &points())
            .unwrap_or_else(|fault| panic!("case {case:?}: {source:?} must read, got {fault:?}"));
        tables
            .into_iter()
            .map(|table| {
                (
                    table.key.measurement.clone(),
                    table.key.tags.get("host").cloned().unwrap_or_default(),
                    table.key.field.clone(),
                    table
                        .rows
                        .iter()
                        .map(|row| row.value.rendered())
                        .collect(),
                )
            })
            .collect()
    }

    /// RULE: a read reports one table per series and field, holding the values stored in
    /// the window, and a predicate keeps the records it holds for — whichever column it
    /// reads.
    #[test]
    fn a_read_reports_the_stored_points_its_predicates_keep() {
        for (case, source, expected) in [
            (
                "every series in the window",
                "from(bucket:\"metrics\") |> range(start: -5m)",
                vec![
                    ("cpu", "a", "value", vec!["1", "2"]),
                    ("cpu", "b", "spare", vec!["4"]),
                    ("cpu", "b", "value", vec!["3"]),
                    ("mem", "a", "free", vec!["5"]),
                ],
            ),
            (
                "one measurement",
                "from(bucket:\"metrics\") |> range(start: -5m) \
                 |> filter(fn: (r) => r._measurement == \"mem\")",
                vec![("mem", "a", "free", vec!["5"])],
            ),
            (
                "one tag value",
                "from(bucket:\"metrics\") |> range(start: -5m) \
                 |> filter(fn: (r) => r.host == \"b\")",
                vec![("cpu", "b", "spare", vec!["4"]), ("cpu", "b", "value", vec!["3"])],
            ),
            (
                "a measurement and a field",
                "from(bucket:\"metrics\") |> range(start: -5m) \
                 |> filter(fn: (r) => r._measurement == \"cpu\" and r._field == \"value\")",
                vec![("cpu", "a", "value", vec!["1", "2"]), ("cpu", "b", "value", vec!["3"])],
            ),
            (
                "either of two measurements, by a column read in brackets",
                "from(bucket:\"metrics\") |> range(start: -5m) \
                 |> filter(fn: (r) => r[\"_measurement\"] == \"mem\" or r[\"_field\"] == \"spare\")",
                vec![("cpu", "b", "spare", vec!["4"]), ("mem", "a", "free", vec!["5"])],
            ),
            (
                "a bound on the value itself",
                "from(bucket:\"metrics\") |> range(start: -5m) \
                 |> filter(fn: (r) => r._value > 2.5)",
                vec![
                    ("cpu", "b", "spare", vec!["4"]),
                    ("cpu", "b", "value", vec!["3"]),
                    ("mem", "a", "free", vec!["5"]),
                ],
            ),
            (
                "a negated predicate",
                "from(bucket:\"metrics\") |> range(start: -5m) \
                 |> filter(fn: (r) => not r._measurement == \"cpu\")",
                vec![("mem", "a", "free", vec!["5"])],
            ),
            (
                "a tag this series does not carry",
                "from(bucket:\"metrics\") |> range(start: -5m) \
                 |> filter(fn: (r) => r.region == \"eu\")",
                vec![],
            ),
            (
                "a narrower window",
                "from(bucket:\"metrics\") |> range(start: -45s)",
                vec![("cpu", "b", "spare", vec!["4"]), ("cpu", "b", "value", vec!["3"]), ("mem", "a", "free", vec!["5"])],
            ),
            (
                "a window that reaches the older point",
                "from(bucket:\"metrics\") |> range(start: -3h) \
                 |> filter(fn: (r) => r.host == \"a\" and r._measurement == \"cpu\")",
                vec![("cpu", "a", "value", vec!["99", "1", "2"])],
            ),
            (
                "a bounded read",
                "from(bucket:\"metrics\") |> range(start: -5m) \
                 |> filter(fn: (r) => r._measurement == \"cpu\" and r._field == \"value\") \
                 |> limit(n: 1)",
                vec![("cpu", "a", "value", vec!["1"]), ("cpu", "b", "value", vec!["3"])],
            ),
            (
                "a bounded read past the first row",
                "from(bucket:\"metrics\") |> range(start: -5m) \
                 |> filter(fn: (r) => r._measurement == \"cpu\" and r._field == \"value\") \
                 |> limit(n: 5, offset: 1)",
                vec![("cpu", "a", "value", vec!["2"])],
            ),
        ] {
            let expected: Vec<(String, String, String, Vec<String>)> = expected
                .into_iter()
                .map(|(measurement, host, field, values): (&str, &str, &str, Vec<&str>)| {
                    (
                        measurement.to_string(),
                        host.to_string(),
                        field.to_string(),
                        values.into_iter().map(str::to_string).collect(),
                    )
                })
                .collect();
            let read = read(case, source);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: a window carries its own bounds onto every table, so a reader knows the window
    /// the rows were read over.
    #[test]
    fn every_table_carries_the_window_it_was_read_over() {
        let plan = compile("from(bucket:\"metrics\") |> range(start: -5m)", NOW)
            .expect("the read must plan");
        let tables = evaluate(&plan, &points()).expect("the read must evaluate");
        assert!(!tables.is_empty(), "case \"the window\": expected tables");
        for table in &tables {
            assert_eq!(
                (table.key.start_ns, table.key.stop_ns),
                (NOW - 300_000_000_000, NOW),
                "case \"the window\": every table carries the read's window, got {:?}",
                (table.key.start_ns, table.key.stop_ns)
            );
        }
    }

    /// RULE: a read that would evaluate more predicate terms than this endpoint evaluates in
    /// one request is reported rather than run to the end, so one client's query cannot hold
    /// the instance's store for as long as it likes.
    #[test]
    fn a_read_past_the_term_budget_is_reported() {
        // A predicate of as many terms as one query may build, none of which holds, so every
        // one of them is read for every record: the product of the two is what the budget
        // bounds.
        let terms: Vec<String> = (0..100)
            .map(|index| format!("r.host == \"nobody-{index}\""))
            .collect();
        let source = format!(
            "from(bucket:\"metrics\") |> range(start: -1h) |> filter(fn: (r) => {})",
            terms.join(" or ")
        );
        let plan = compile(&source, NOW).expect("the read must plan");
        let many: Vec<Point> = (0..3_000)
            .map(|index| {
                point(
                    "cpu",
                    &[("host", "a")],
                    &[("value", FieldValue::Integer(index))],
                    NOW - index,
                )
            })
            .collect();
        let fault = evaluate(&plan, &many).expect_err("a read past the budget must be reported");
        assert!(
            fault.message().contains(&MAX_PREDICATE_TERMS.to_string()),
            "case \"past the term budget\": the report must name the bound, got {fault:?}"
        );
        // The same predicate over a store small enough to stay inside the budget is read.
        assert!(
            evaluate(&plan, &many[..1]).is_ok(),
            "case \"inside the term budget\": a read within the bound must be evaluated"
        );
    }

    /// RULE: a predicate nested deeper than this endpoint walks is reported rather than
    /// walked, so no tree can drive the evaluation down the stack. The tree is built here
    /// rather than parsed, because the parse bounds the nodes one query may build and so
    /// admits no tree this deep.
    #[test]
    fn a_predicate_nested_past_the_walk_bound_is_reported() {
        use super::super::{Expr, Filter, UnaryOp};

        let plan = compile("from(bucket:\"metrics\") |> range(start: -1h)", NOW)
            .expect("the read must plan");
        let mut predicate = Expr::Literal(Value::Boolean(true));
        for _ in 0..MAX_PREDICATE_DEPTH + 1 {
            predicate = Expr::Unary {
                operator: UnaryOp::Not,
                operand: Box::new(predicate),
            };
        }
        let deep = Plan {
            filters: vec![Filter {
                parameter: "r".to_string(),
                predicate,
            }],
            ..plan
        };
        let fault =
            evaluate(&deep, &points()).expect_err("a predicate past the walk bound is reported");
        assert!(
            fault.message().contains(&MAX_PREDICATE_DEPTH.to_string()),
            "case \"past the walk bound\": the report must name the bound, got {fault:?}"
        );
    }

    /// RULE: a predicate that reads something no record of this read carries is reported
    /// rather than quietly keeping or dropping every record.
    #[test]
    fn a_predicate_this_endpoint_cannot_evaluate_is_reported() {
        for (case, source) in [
            (
                "a function call inside the predicate",
                "from(bucket:\"metrics\") |> range(start: -5m) \
                 |> filter(fn: (r) => now() == r._time)",
            ),
            (
                "a name that is not a column",
                "from(bucket:\"metrics\") |> range(start: -5m) \
                 |> filter(fn: (r) => elsewhere == \"a\")",
            ),
            (
                "a column read off something other than the record",
                "from(bucket:\"metrics\") |> range(start: -5m) \
                 |> filter(fn: (r) => other._value == 1)",
            ),
        ] {
            let plan = compile(source, NOW)
                .unwrap_or_else(|fault| panic!("case {case:?}: {source:?} must plan, got {fault:?}"));
            let fault = evaluate(&plan, &points())
                .expect_err(&format!("case {case:?}: {source:?} must not evaluate"));
            assert!(
                !fault.message().is_empty(),
                "case {case:?}: the report must say what could not be evaluated"
            );
        }
    }
}
