// SPDX-License-Identifier: CC0-1.0

//! The read a parsed pipeline describes: which bucket, over which window, under which
//! predicates, and how much of each table.
//!
//! This is where the language's functions are given their meaning. The read path of the v2
//! API is `from(bucket:) |> range(start:, stop:) |> filter(fn: (r) => …)`, optionally
//! narrowed by `limit(n:, offset:)` and named by `yield(name:)`, and those are the
//! functions reduced here. Every other function of the language is reported as one this
//! endpoint does not evaluate, naming it, rather than silently dropped from the pipeline —
//! a result that left a stage out is not the result the query asked for.
//!
//! The arguments are read as the language types them: `range`'s bounds are an instant or a
//! span (a span being taken against the instant the request is answered at, which is how
//! `range(start: -5m)` names the last five minutes), `limit`'s are integers and `yield`'s
//! name is a string.

use super::parser::{Call, Expr, Pipeline, UnaryOp};
use super::{FluxFault, Value};

/// The `result` column's value when the query names none, as InfluxDB's own query API
/// defaults it.
pub const DEFAULT_RESULT_NAME: &str = "_result";

/// One `filter` of the read: the record parameter its predicate names and the predicate.
#[derive(Debug, Clone, PartialEq)]
pub struct Filter {
    /// The name the predicate reads the record under — `r` in `(r) => …`.
    pub parameter: String,
    /// The predicate itself.
    pub predicate: Expr,
}

/// The read a pipeline describes.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// The bucket read from.
    pub bucket: String,
    /// The first instant of the window, inclusive, in nanoseconds since the Unix epoch.
    pub start_ns: i64,
    /// The instant the window ends at, exclusive.
    pub stop_ns: i64,
    /// The predicates every record must satisfy, in pipeline order.
    pub filters: Vec<Filter>,
    /// How many rows of each table are reported, when the query bounded it.
    pub limit: Option<usize>,
    /// How many rows of each table are passed over first.
    pub offset: usize,
    /// What the `result` column reports.
    pub result_name: String,
}

/// Reduce `pipeline` to the read it describes, with every span in it taken against
/// `now_ns`.
pub fn plan(pipeline: &Pipeline, now_ns: i64) -> Result<Plan, FluxFault> {
    if pipeline.source.name != "from" {
        return Err(FluxFault::Unsupported(format!(
            "a read this endpoint evaluates begins with from(bucket: …), and this query \
             begins with {}()",
            pipeline.source.name
        )));
    }
    let bucket = source_bucket(&pipeline.source)?;
    let mut window: Option<(i64, i64)> = None;
    let mut filters = Vec::new();
    let mut limit = None;
    let mut offset = 0;
    let mut result_name = DEFAULT_RESULT_NAME.to_string();
    for stage in &pipeline.stages {
        match stage.name.as_str() {
            "range" => {
                let (start, stop) = range_window(stage, now_ns)?;
                // A second range narrows the first, as piping one onto the other does.
                window = Some(match window {
                    Some((held_start, held_stop)) => {
                        (held_start.max(start), held_stop.min(stop))
                    }
                    None => (start, stop),
                });
            }
            "filter" => filters.push(stage_filter(stage)?),
            "limit" => {
                limit = Some(count(stage, "n")?);
                if stage.argument("offset").is_some() {
                    offset = count(stage, "offset")?;
                }
            }
            "yield" => {
                if let Some(expression) = stage.argument("name") {
                    result_name = text(expression, "yield", "name")?;
                }
            }
            other => {
                return Err(FluxFault::Unsupported(format!(
                    "the function {other}() is not evaluated by this endpoint, which \
                     evaluates from(), range(), filter(), limit() and yield()"
                )))
            }
        }
    }
    let Some((start_ns, stop_ns)) = window else {
        return Err(FluxFault::Invalid(
            "cannot submit unbounded read: the query must bound its window with \
             range(start: …)"
                .to_string(),
        ));
    };
    Ok(Plan {
        bucket,
        start_ns,
        stop_ns,
        filters,
        limit,
        offset,
        result_name,
    })
}

/// The bucket `from` reads, or the refusal a source this endpoint cannot read gets.
fn source_bucket(source: &Call) -> Result<String, FluxFault> {
    for (name, _) in &source.arguments {
        if name != "bucket" {
            return Err(FluxFault::Unsupported(format!(
                "from()'s {name} argument is not read by this endpoint, which reads the \
                 bucket of this DB instance by name"
            )));
        }
    }
    let Some(expression) = source.argument("bucket") else {
        return Err(FluxFault::Invalid(
            "from() must specify the bucket to read".to_string(),
        ));
    };
    text(expression, "from", "bucket")
}

/// The window `range` names, with a span taken against `now_ns`.
fn range_window(stage: &Call, now_ns: i64) -> Result<(i64, i64), FluxFault> {
    for (name, _) in &stage.arguments {
        if name != "start" && name != "stop" {
            return Err(FluxFault::Unsupported(format!(
                "range()'s {name} argument is not read by this endpoint, which reads start \
                 and stop"
            )));
        }
    }
    let Some(start) = stage.argument("start") else {
        return Err(FluxFault::Invalid(
            "range() must specify the start of its window".to_string(),
        ));
    };
    let start = bound(start, now_ns, "start")?;
    let stop = match stage.argument("stop") {
        Some(expression) => bound(expression, now_ns, "stop")?,
        None => now_ns,
    };
    Ok((start, stop))
}

/// One bound of a window: an instant as written, or a span taken against `now_ns`.
fn bound(expression: &Expr, now_ns: i64, argument: &str) -> Result<i64, FluxFault> {
    match literal(expression, now_ns)? {
        Value::Time(nanos) => Ok(nanos),
        Value::Duration(nanos) => Ok(now_ns.saturating_add(nanos)),
        other => Err(FluxFault::Invalid(format!(
            "range()'s {argument} is an instant or a duration, and the query gives it {}",
            rendered_kind(&other)
        ))),
    }
}

/// The predicate `filter` applies.
fn stage_filter(stage: &Call) -> Result<Filter, FluxFault> {
    for (name, _) in &stage.arguments {
        if name != "fn" && name != "onEmpty" {
            return Err(FluxFault::Unsupported(format!(
                "filter()'s {name} argument is not read by this endpoint, which reads fn"
            )));
        }
    }
    match stage.argument("fn") {
        Some(Expr::Function { parameter, body }) => Ok(Filter {
            parameter: parameter.clone(),
            predicate: (**body).clone(),
        }),
        Some(_) => Err(FluxFault::Invalid(
            "filter()'s fn is a predicate over one record, as in \
             (r) => r._measurement == \"cpu\""
                .to_string(),
        )),
        None => Err(FluxFault::Invalid(
            "filter() must specify the predicate fn to filter by".to_string(),
        )),
    }
}

/// A non-negative count argument, as `limit` takes them.
fn count(stage: &Call, argument: &str) -> Result<usize, FluxFault> {
    let Some(expression) = stage.argument(argument) else {
        return Err(FluxFault::Invalid(format!(
            "limit() must specify {argument}"
        )));
    };
    match literal(expression, 0)? {
        Value::Integer(number) if number >= 0 => {
            Ok(usize::try_from(number).unwrap_or(usize::MAX))
        }
        other => Err(FluxFault::Invalid(format!(
            "limit()'s {argument} is a non-negative integer, and the query gives it {}",
            rendered_kind(&other)
        ))),
    }
}

/// A string argument, named by the function and argument it belongs to.
fn text(expression: &Expr, function: &str, argument: &str) -> Result<String, FluxFault> {
    match literal(expression, 0)? {
        Value::Text(text) => Ok(text),
        other => Err(FluxFault::Invalid(format!(
            "{function}()'s {argument} is a string, and the query gives it {}",
            rendered_kind(&other)
        ))),
    }
}

/// The value an argument's expression stands for, which is a literal, a sign applied to
/// one, or `now()`.
///
/// An argument that reads a column or calls anything else is a value only per record, which
/// is not what the functions above take.
fn literal(expression: &Expr, now_ns: i64) -> Result<Value, FluxFault> {
    match expression {
        Expr::Literal(value) => Ok(value.clone()),
        Expr::Unary {
            operator: UnaryOp::Negate,
            operand,
        } => match literal(operand, now_ns)? {
            Value::Duration(nanos) => Ok(Value::Duration(nanos.checked_neg().unwrap_or(0))),
            Value::Integer(number) => Ok(Value::Integer(number.checked_neg().unwrap_or(0))),
            Value::Float(number) => Ok(Value::Float(-number)),
            other => Err(FluxFault::Invalid(format!(
                "a sign applies to a number or a duration, and the query applies one to {}",
                rendered_kind(&other)
            ))),
        },
        Expr::Call(call) if call.name == "now" && call.arguments.is_empty() => {
            Ok(Value::Time(now_ns))
        }
        Expr::Call(call) => Err(FluxFault::Unsupported(format!(
            "the function {}() is not evaluated by this endpoint",
            call.name
        ))),
        _ => Err(FluxFault::Invalid(
            "this argument is a value the query states, not one read per record".to_string(),
        )),
    }
}

/// How a refusal names the kind of value the query gave an argument.
fn rendered_kind(value: &Value) -> String {
    match value {
        Value::Text(text) => format!("the string {text:?}"),
        Value::Integer(_) | Value::Unsigned(_) => "an integer".to_string(),
        Value::Float(_) => "a float".to_string(),
        Value::Boolean(_) => "a boolean".to_string(),
        Value::Time(_) => "an instant".to_string(),
        Value::Duration(_) => "a duration".to_string(),
        Value::Null => "nothing".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::compile;

    /// The instant every case below takes its spans against.
    const NOW: i64 = 1_767_225_600_000_000_000;

    /// RULE: a window is the instants the query names, with a duration taken against the
    /// instant the request is answered at and an unnamed stop meaning that instant.
    #[test]
    fn a_window_is_read_as_the_instants_it_names() {
        for (case, source, expected) in [
            (
                "a span back from now",
                "from(bucket:\"b\") |> range(start: -5m)",
                (NOW - 300_000_000_000, NOW),
            ),
            (
                "a span with an explicit stop",
                "from(bucket:\"b\") |> range(start: -1h, stop: -30m)",
                (NOW - 3_600_000_000_000, NOW - 1_800_000_000_000),
            ),
            (
                "two absolute instants",
                "from(bucket:\"b\") |> range(start: 2026-01-01T00:00:00Z, stop: \
                 2026-01-02T00:00:00Z)",
                (NOW, NOW + 86_400_000_000_000),
            ),
            (
                "a stop of now()",
                "from(bucket:\"b\") |> range(start: -1m, stop: now())",
                (NOW - 60_000_000_000, NOW),
            ),
            (
                "a compound duration",
                "from(bucket:\"b\") |> range(start: -1h30m)",
                (NOW - 5_400_000_000_000, NOW),
            ),
            (
                "a second range narrowing the first",
                "from(bucket:\"b\") |> range(start: -1h) |> range(start: -30m)",
                (NOW - 1_800_000_000_000, NOW),
            ),
        ] {
            let plan = compile(source, NOW)
                .unwrap_or_else(|fault| panic!("case {case:?}: {source:?} must plan, got {fault:?}"));
            assert_eq!(
                (plan.start_ns, plan.stop_ns),
                expected,
                "case {case:?}: expected the window {expected:?}, got {:?}",
                (plan.start_ns, plan.stop_ns)
            );
            assert_eq!(
                plan.bucket, "b",
                "case {case:?}: expected the bucket b, got {:?}",
                plan.bucket
            );
        }
    }

    /// RULE: the stages a read is written with are reduced to the read, and the functions
    /// of the language this endpoint does not evaluate are reported naming the function.
    #[test]
    fn the_stages_of_a_read_are_reduced_and_the_rest_reported() {
        let plan = compile(
            "from(bucket:\"metrics\") |> range(start: -5m) \
             |> filter(fn: (r) => r._measurement == \"cpu\") \
             |> filter(fn: (r) => r._field == \"value\") \
             |> limit(n: 3, offset: 1) |> yield(name: \"named\")",
            NOW,
        )
        .expect("the read must plan");
        assert_eq!(
            plan.filters.len(),
            2,
            "case \"two filters\": expected both predicates, got {:?}",
            plan.filters.len()
        );
        assert_eq!(
            (plan.limit, plan.offset),
            (Some(3), 1),
            "case \"a bounded read\": expected limit 3 offset 1, got {:?}",
            (plan.limit, plan.offset)
        );
        assert_eq!(
            plan.result_name, "named",
            "case \"a named result\": expected the name the query gave, got {:?}",
            plan.result_name
        );

        for (case, source) in [
            ("an aggregate", "from(bucket:\"b\") |> range(start:-5m) |> mean()"),
            ("a reshape", "from(bucket:\"b\") |> range(start:-5m) |> pivot()"),
            ("a source that is not from", "buckets()"),
            (
                "a source argument this endpoint does not read",
                "from(bucketID: \"0000\") |> range(start:-5m)",
            ),
        ] {
            let fault = compile(source, NOW)
                .expect_err(&format!("case {case:?}: {source:?} must not plan"));
            assert!(
                fault.is_unsupported(),
                "case {case:?}: expected a report of what is not evaluated, got {fault:?}"
            );
        }
    }

    /// RULE: a read that is not bounded in time, or whose argument is not of the type the
    /// function takes, is reported as the invalid read it is.
    #[test]
    fn an_invalid_read_is_reported() {
        for (case, source) in [
            ("no range at all", "from(bucket:\"b\")"),
            ("no bucket", "from() |> range(start: -5m)"),
            ("a bucket that is not a string", "from(bucket: 5) |> range(start: -5m)"),
            ("a start that is not a time", "from(bucket:\"b\") |> range(start: \"-5m\")"),
            ("a range with no start", "from(bucket:\"b\") |> range(stop: now())"),
            (
                "a predicate that is not a function",
                "from(bucket:\"b\") |> range(start:-5m) |> filter(fn: \"cpu\")",
            ),
            (
                "a filter with no predicate",
                "from(bucket:\"b\") |> range(start:-5m) |> filter()",
            ),
            (
                "a negative limit",
                "from(bucket:\"b\") |> range(start:-5m) |> limit(n: -1)",
            ),
        ] {
            let fault = compile(source, NOW)
                .expect_err(&format!("case {case:?}: {source:?} must not plan"));
            assert!(
                !fault.is_unsupported(),
                "case {case:?}: expected an invalid-read report, got {fault:?}"
            );
        }
    }
}
