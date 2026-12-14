// SPDX-License-Identifier: CC0-1.0

//! The Flux query language one DB instance's `/api/v2/query` route is read and answered in.
//!
//! A client of this service reads its points back by sending Flux to the address the
//! control plane published, so this module is what turns that text into a result over the
//! points the instance's own store holds ([`super::time_series`]): the source is TOKENISED
//! ([`lexer`]), PARSED into the language's own pipeline expression ([`parser`]), reduced to
//! the read it describes ([`plan`]), EVALUATED over the stored points ([`eval`]) and
//! rendered as the annotated CSV the API answers with ([`annotated_csv`]).
//!
//! Flux is InfluxData's own language and no crate in this registry reads it, so the reader
//! here is this crate's; it follows the language's published grammar for the pipeline
//! expression a read is written as. What it evaluates is the read path itself —
//! `from(bucket:)`, `range(start:, stop:)`, `filter(fn: (r) => …)`, `limit(n:, offset:)` and
//! `yield(name:)` — over the records `from |> range` produces. A query that asks for
//! anything else is told so ([`FluxFault::Unsupported`]) rather than answered with a result
//! nothing computed, and a query that is not Flux at all is reported as the language error
//! it is ([`FluxFault::Invalid`]).
//!
//! What this is, and what it is not. A read is a SELECTION over the records the instance
//! already holds: which bucket, which window, which records of it, how many rows of each
//! series. Nothing here runs a program on the caller's behalf — the shapes it evaluates are
//! literals, a column read off the record in hand, the comparison and logical operators
//! between them, and the five pipeline functions named above. It admits no assignment, no
//! loop, no caller-defined function (a function literal anywhere but `filter`'s predicate is
//! refused, as is every call inside one), no name beyond the record's own columns, and no
//! effect on the store: a query reads points and reports them, and a second identical query
//! reports the same. So there is no host primitive here for a query to reach — none was
//! written — and the work one can ask for is bounded before it starts, by the source length
//! and the node count the parse admits (`lexer::MAX_SOURCE_BYTES`,
//! `parser::MAX_EXPRESSION_NODES`, `parser::MAX_DEPTH`) and by the terms and the walk
//! depth the evaluation spends (`eval::MAX_PREDICATE_TERMS`, `eval::MAX_PREDICATE_DEPTH`).

use ::std::collections::BTreeMap;

/// The annotated CSV an InfluxDB v2 query answers with.
pub mod annotated_csv;

/// Reading the result of a planned query out of the instance's stored points.
pub mod eval;

/// The instants a time literal names and an answer reports.
pub mod instants;

/// The tokens a Flux source is read as.
mod lexer;

/// The pipeline expression the tokens parse into.
mod parser;

/// The read a parsed pipeline describes.
mod plan;

pub use eval::{evaluate, GroupKey, Row, Table};
pub use lexer::MAX_SOURCE_BYTES;
pub use parser::{BinaryOp, Expr, UnaryOp};
pub use plan::{Filter, Plan, DEFAULT_RESULT_NAME};

/// Why a Flux query could not be answered: the two kinds apart, because InfluxDB answers
/// them with different statuses — a query that is not the language is the caller's error,
/// and a query this engine does not evaluate is this endpoint's limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FluxFault {
    /// The source is not a Flux read: it does not parse, or an argument is not of the type
    /// the function takes. Answered as the API's `invalid`.
    Invalid(String),
    /// The source is Flux this engine does not evaluate. Answered as the API's
    /// `not implemented`, naming what was asked for.
    Unsupported(String),
}

impl FluxFault {
    /// What the client is told.
    #[must_use]
    pub fn message(&self) -> &str {
        match self {
            Self::Invalid(message) | Self::Unsupported(message) => message,
        }
    }

    /// Whether this is a limit of the engine rather than an error in the query.
    #[must_use]
    pub fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported(_))
    }
}

/// One value the language's expressions take: the literals a query carries and the column
/// values a record of the read holds.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A string.
    Text(String),
    /// A signed integer.
    Integer(i64),
    /// An unsigned integer, which only a stored field value is.
    Unsigned(u64),
    /// A float.
    Float(f64),
    /// A boolean.
    Boolean(bool),
    /// An instant, in nanoseconds since the Unix epoch.
    Time(i64),
    /// A span, in nanoseconds. Negative for a duration written with a leading `-`.
    Duration(i64),
    /// The absence of a value — what a column the record does not carry reads as.
    Null,
}

impl Value {
    /// The `#datatype` annotation an annotated-CSV column of this value carries, from
    /// InfluxDB's own CSV dialect.
    #[must_use]
    pub fn datatype(&self) -> &'static str {
        match self {
            Self::Text(_) | Self::Null => "string",
            Self::Integer(_) => "long",
            Self::Unsigned(_) => "unsignedLong",
            Self::Float(_) => "double",
            Self::Boolean(_) => "boolean",
            Self::Time(_) => "dateTime:RFC3339",
            Self::Duration(_) => "duration",
        }
    }

    /// How an annotated-CSV cell renders this value.
    #[must_use]
    pub fn rendered(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Integer(number) => number.to_string(),
            Self::Unsigned(number) => number.to_string(),
            Self::Float(number) => number.to_string(),
            Self::Boolean(value) => value.to_string(),
            Self::Time(nanos) => instants::rendered(*nanos),
            Self::Duration(nanos) => format!("{nanos}ns"),
            Self::Null => String::new(),
        }
    }

    /// This value as a number, for a comparison between two numeric values of different
    /// types — which Flux's own numeric comparisons are.
    fn as_number(&self) -> Option<f64> {
        match self {
            #[allow(clippy::cast_precision_loss)]
            Self::Integer(number) => Some(*number as f64),
            #[allow(clippy::cast_precision_loss)]
            Self::Unsigned(number) => Some(*number as f64),
            Self::Float(number) => Some(*number),
            _ => None,
        }
    }

    /// How this value orders against `other`, or `None` when the two are not comparable —
    /// a string against a number, or anything against the absence of a value.
    ///
    /// Two integers are compared as integers, so values a float cannot tell apart (past
    /// `2^53`) still order; a comparison against a float is the one that goes through the
    /// float, because that is the only type both sides share.
    fn compared(&self, other: &Self) -> Option<::std::cmp::Ordering> {
        match (self, other) {
            (Self::Text(left), Self::Text(right)) => Some(left.cmp(right)),
            (Self::Boolean(left), Self::Boolean(right)) => Some(left.cmp(right)),
            (Self::Time(left), Self::Time(right))
            | (Self::Duration(left), Self::Duration(right))
            | (Self::Integer(left), Self::Integer(right)) => Some(left.cmp(right)),
            (Self::Unsigned(left), Self::Unsigned(right)) => Some(left.cmp(right)),
            (Self::Integer(left), Self::Unsigned(right)) => {
                Some(i128::from(*left).cmp(&i128::from(*right)))
            }
            (Self::Unsigned(left), Self::Integer(right)) => {
                Some(i128::from(*left).cmp(&i128::from(*right)))
            }
            _ => {
                let left = self.as_number()?;
                let right = other.as_number()?;
                left.partial_cmp(&right)
            }
        }
    }
}

/// The point values this store holds, as the language sees them.
impl From<&super::time_series::FieldValue> for Value {
    fn from(value: &super::time_series::FieldValue) -> Self {
        use super::time_series::FieldValue;
        match value {
            FieldValue::Float(number) => Self::Float(*number),
            FieldValue::Integer(number) => Self::Integer(*number),
            FieldValue::Unsigned(number) => Self::Unsigned(*number),
            FieldValue::Boolean(value) => Self::Boolean(*value),
            FieldValue::Text(text) => Self::Text(text.clone()),
        }
    }
}

/// Read `source` as the Flux read it describes, with every relative time in it taken
/// against `now_ns` — the instant the request is being answered at.
///
/// The whole query is read before anything is evaluated, so a query this endpoint cannot
/// answer is reported before a single point is touched.
pub fn compile(source: &str, now_ns: i64) -> Result<Plan, FluxFault> {
    let pipeline = parser::parse(source)?;
    plan::plan(&pipeline, now_ns)
}

/// The tag keys of a group key, in key order — the columns a table carries beside the ones
/// every table has.
#[must_use]
pub fn tag_keys(tags: &BTreeMap<String, String>) -> Vec<String> {
    tags.keys().cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: every value kind reports the `#datatype` InfluxDB's CSV dialect names it with,
    /// and renders as the cell that dialect writes.
    #[test]
    fn each_value_reports_its_csv_datatype_and_cell() {
        // Source: InfluxDB's annotated-CSV `#datatype` vocabulary.
        for (case, value, datatype, rendered) in [
            ("a string", Value::Text("a".to_string()), "string", "a"),
            ("a signed integer", Value::Integer(-2), "long", "-2"),
            ("an unsigned integer", Value::Unsigned(7), "unsignedLong", "7"),
            ("a float", Value::Float(1.5), "double", "1.5"),
            ("a boolean", Value::Boolean(true), "boolean", "true"),
            (
                "an instant",
                Value::Time(0),
                "dateTime:RFC3339",
                "1970-01-01T00:00:00Z",
            ),
            ("a span", Value::Duration(5), "duration", "5ns"),
            ("nothing", Value::Null, "string", ""),
        ] {
            assert_eq!(
                value.datatype(),
                datatype,
                "case {case:?}: expected the datatype {datatype:?}, got {:?}",
                value.datatype()
            );
            assert_eq!(
                value.rendered(),
                rendered,
                "case {case:?}: expected the cell {rendered:?}, got {:?}",
                value.rendered()
            );
        }
    }

    /// RULE: values of one kind order among themselves, numbers order across the numeric
    /// kinds, and anything else is not comparable at all.
    #[test]
    fn only_comparable_values_compare() {
        use ::std::cmp::Ordering;

        for (case, left, right, expected) in [
            (
                "two strings",
                Value::Text("a".to_string()),
                Value::Text("b".to_string()),
                Some(Ordering::Less),
            ),
            (
                "an integer against a float",
                Value::Integer(2),
                Value::Float(2.0),
                Some(Ordering::Equal),
            ),
            (
                "an unsigned against an integer",
                Value::Unsigned(3),
                Value::Integer(2),
                Some(Ordering::Greater),
            ),
            (
                "two instants",
                Value::Time(1),
                Value::Time(2),
                Some(Ordering::Less),
            ),
            (
                "two integers a float cannot tell apart",
                Value::Integer(9_007_199_254_740_993),
                Value::Integer(9_007_199_254_740_992),
                Some(Ordering::Greater),
            ),
            (
                "an unsigned against an integer past what a float holds",
                Value::Unsigned(9_007_199_254_740_993),
                Value::Integer(9_007_199_254_740_992),
                Some(Ordering::Greater),
            ),
            (
                "a string against a number",
                Value::Text("2".to_string()),
                Value::Integer(2),
                None,
            ),
            ("nothing against a number", Value::Null, Value::Integer(2), None),
            (
                "a boolean against a number",
                Value::Boolean(true),
                Value::Integer(1),
                None,
            ),
        ] {
            assert_eq!(
                left.compared(&right),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                left.compared(&right)
            );
        }
    }
}
