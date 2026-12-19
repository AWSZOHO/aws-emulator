// SPDX-License-Identifier: CC0-1.0

//! Which `AggregateType`s a data stream admits, and what an aggregate read that
//! names one the stream's data type does not admit is refused with.
//!
//! # The rule
//!
//! Every aggregate function except `COUNT` reduces the NUMBERS of the data points
//! in a window — an average, a sum, an extremum, a standard deviation — so it is
//! defined only for a stream whose readings carry a number; `COUNT` counts data
//! points, whatever they hold, so it is defined for every stream. An aggregate
//! read that asks for a function the stream's `PropertyDataType` does not admit is
//! therefore a request error, refused before any window is computed, and the
//! refusal hands back the list of the functions that data type DOES admit so a
//! client can discover the one it may ask for.
//!
//! Stated once here because both aggregate readers —
//! `GetAssetPropertyAggregates` and `BatchGetAssetPropertyAggregates` — are held
//! to it, and because the window reduction itself
//! ([`super::aggregated_values`]) draws the same line: only `integerValue` and
//! `doubleValue` feed a numeric aggregate.

use crate::ops::types::AGGREGATE_TYPE_VALUES;

/// The one `AggregateType` that counts data points rather than reducing their
/// numbers, so it is defined for a stream of any data type. Source: the
/// `AggregateType` enum (`smithy_query(query="shape", shape="AggregateType")`),
/// whose values are AVERAGE | COUNT | MAXIMUM | MINIMUM | SUM |
/// STANDARD_DEVIATION.
pub const AGGREGATE_TYPE_COUNT: &str = "COUNT";

/// The `PropertyDataType`s whose readings carry a NUMBER, which is what every
/// aggregate function other than [`AGGREGATE_TYPE_COUNT`] reduces.
///
/// Source: the `PropertyDataType` enum (`smithy_query(query="shape",
/// shape="PropertyDataType")` — STRING | INTEGER | DOUBLE | BOOLEAN | STRUCT |
/// VIDEO | ANNOTATION | JSON) paired with the `Variant` members a reading of each
/// type sets: only `integerValue` and `doubleValue` are numbers.
const NUMERIC_DATA_TYPES: [&str; 2] = ["INTEGER", "DOUBLE"];

/// The only aggregate a stream whose readings carry no number admits.
const COUNT_ONLY: &[&str] = &[AGGREGATE_TYPE_COUNT];

/// Every `AggregateType` a stream of `data_type` admits: all of them for a
/// numeric data type, and `COUNT` alone for every other one.
pub fn allowed_aggregate_types(data_type: &str) -> &'static [&'static str] {
    if NUMERIC_DATA_TYPES.contains(&data_type) {
        AGGREGATE_TYPE_VALUES
    } else {
        COUNT_ONLY
    }
}

/// The message an aggregate read over a stream of `data_type` is refused with
/// when `aggregate_types` names a function that data type does not admit, or
/// `None` when every one of them is admitted.
///
/// The FIRST function the request names that is not admitted is the one the
/// refusal states, so the diagnosis is a function of the request's own order
/// rather than of a catalogue walk; the bracketed list is every function the
/// data type does admit ([`allowed_aggregate_types`]), which is how a client
/// discovers what it may ask for instead.
pub fn unsupported_aggregate_type(data_type: &str, aggregate_types: &[String]) -> Option<String> {
    let allowed = allowed_aggregate_types(data_type);
    let refused = aggregate_types
        .iter()
        .find(|asked| !allowed.contains(&asked.as_str()))?;
    Some(format!(
        "Aggregate type {refused} is not implemented for property data type {data_type}. \
         The following aggregate types are allowed: [{}]",
        allowed.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a numeric data type admits every modelled aggregate type; every
    /// other one admits `COUNT` alone.
    ///
    /// The rows span the whole `PropertyDataType` catalogue — the two numeric
    /// types and each of the six that carry no number — so the split is pinned
    /// over the class rather than over the one type a recording named.
    #[test]
    fn only_a_numeric_data_type_admits_more_than_count() {
        // (the data type, whether its readings carry a number)
        let rows: [(&str, bool); 8] = [
            ("INTEGER", true),
            ("DOUBLE", true),
            ("STRING", false),
            ("BOOLEAN", false),
            ("STRUCT", false),
            ("VIDEO", false),
            ("ANNOTATION", false),
            ("JSON", false),
        ];
        for (data_type, numeric) in rows {
            let allowed = allowed_aggregate_types(data_type);
            if numeric {
                assert_eq!(
                    allowed, AGGREGATE_TYPE_VALUES,
                    "case {data_type:?}: expected every modelled aggregate type, got {allowed:?}"
                );
            } else {
                assert_eq!(
                    allowed, COUNT_ONLY,
                    "case {data_type:?}: expected COUNT alone, got {allowed:?}"
                );
            }
            assert!(
                allowed.contains(&AGGREGATE_TYPE_COUNT),
                "case {data_type:?}: COUNT counts data points of any type, got {allowed:?}"
            );
        }
    }

    /// RULE: a read is refused for the first aggregate type the data type does
    /// not admit, and the refusal states that type, the data type and the list
    /// of the types that ARE admitted.
    #[test]
    fn the_refusal_states_the_requested_type_the_data_type_and_the_allowed_list() {
        let asked = |types: &[&str]| -> Vec<String> {
            types.iter().map(|value| (*value).to_string()).collect()
        };
        // (case, the data type, the requested types, the expected refusal)
        let rows: [(&str, &str, Vec<String>, Option<String>); 6] = [
            (
                "an average over a string stream",
                "STRING",
                asked(&["AVERAGE"]),
                Some(
                    "Aggregate type AVERAGE is not implemented for property data type STRING. \
                     The following aggregate types are allowed: [COUNT]"
                        .to_string(),
                ),
            ),
            (
                "a sum over a boolean stream",
                "BOOLEAN",
                asked(&["SUM"]),
                Some(
                    "Aggregate type SUM is not implemented for property data type BOOLEAN. \
                     The following aggregate types are allowed: [COUNT]"
                        .to_string(),
                ),
            ),
            (
                "the first unadmitted type of several, after an admitted one",
                "STRUCT",
                asked(&["COUNT", "MAXIMUM", "MINIMUM"]),
                Some(
                    "Aggregate type MAXIMUM is not implemented for property data type STRUCT. \
                     The following aggregate types are allowed: [COUNT]"
                        .to_string(),
                ),
            ),
            ("a count over a string stream", "STRING", asked(&["COUNT"]), None),
            (
                "every type over a double stream",
                "DOUBLE",
                asked(AGGREGATE_TYPE_VALUES),
                None,
            ),
            (
                "an average over an integer stream",
                "INTEGER",
                asked(&["AVERAGE"]),
                None,
            ),
        ];
        for (case, data_type, aggregate_types, expected) in rows {
            let actual = unsupported_aggregate_type(data_type, &aggregate_types);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
