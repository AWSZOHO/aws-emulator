// SPDX-License-Identifier: CC0-1.0

//! How many BYTES a result set holds, as the engine's own pages hold it.
//!
//! This is the measure the runtime statistics of a query report as the bytes it returned
//! (`QueryRuntimeStatisticsRows$OutputBytes`, "the number of bytes returned by the query")
//! and as the bytes its stage put out (`QueryStage$OutputBytes`, "the number of bytes output
//! from the stage after execution"). It is NOT the size of the object the results were saved
//! into: that object carries its column labels and its CSV quoting, which are the saved
//! file's own and not the result the engine handed on.
//!
//! A page holds one COLUMN at a time, so the bytes are summed per column over the rows of
//! the result:
//!
//! * a value of a FIXED-width type occupies the width values of that type are held at
//!   ([`column_width`]), present or null, plus [`NULL_FLAG_BYTES`] recording which it is;
//! * a value of a VARIABLE-width type occupies its own bytes, as the result set carries
//!   them, plus [`VALUE_OFFSET_BYTES`] locating it and that same null byte.
//!
//! So a result of three rows over two 32-bit integer columns holds thirty bytes, which is
//! what AWS reports for one. Derived at read time from the stored result set and nothing
//! else, so two reads of one execution report the same size.

use super::query_engine::StoredResultSet;
use crate::ops::types::ColumnInfo;

/// What one value costs beside its own bytes: the one byte that records whether it is null.
const NULL_FLAG_BYTES: i64 = 1;

/// What a value of a VARIABLE-width type costs on top of that: the 32-bit offset that
/// locates the value's bytes inside its column.
const VALUE_OFFSET_BYTES: i64 = 4;

/// How many bytes the rows of `result` hold in the engine's pages.
///
/// Zero for a result set with no rows at all — a statement that returned none put no bytes
/// out — whatever columns it declared.
#[must_use]
pub fn result_page_bytes(result: &StoredResultSet) -> i64 {
    let rows = i64::try_from(result.rows.len()).unwrap_or(i64::MAX);
    let mut bytes: i64 = 0;
    for (position, column) in result.column_info.iter().enumerate() {
        bytes = bytes.saturating_add(match column_width(column) {
            // A fixed-width column holds one slot per row whether or not the value in it is
            // present, so its size follows from the row count alone.
            Some(width) => rows.saturating_mul(width.saturating_add(NULL_FLAG_BYTES)),
            None => variable_column_bytes(result, position),
        });
    }
    bytes
}

/// How many bytes the values of ONE variable-width column hold: the bytes of each value, as
/// the result set carries it, beside the offset and the null byte every one of them costs.
fn variable_column_bytes(result: &StoredResultSet, position: usize) -> i64 {
    let mut bytes: i64 = 0;
    for row in &result.rows {
        let value = row
            .data
            .as_deref()
            .and_then(|data| data.get(position))
            .and_then(|datum| datum.var_char_value.as_deref());
        // A NULL carries no bytes of its own; it still occupies its offset and its flag.
        let own = i64::try_from(value.unwrap_or_default().len()).unwrap_or(i64::MAX);
        bytes = bytes.saturating_add(
            own.saturating_add(VALUE_OFFSET_BYTES)
                .saturating_add(NULL_FLAG_BYTES),
        );
    }
    bytes
}

/// The width values of `column`'s type are held at, or `None` for a type whose values carry
/// their own length ([`variable_column_bytes`]).
///
/// Read off the type the column REPORTS (`ColumnInfo$Type`, the Athena type name the engine
/// that served the result names it by, see [`super::query_engine`]), so one column's size
/// follows from the type a client reads for it.
fn column_width(column: &ColumnInfo) -> Option<i64> {
    match column.r#type.as_str() {
        // A truth value and the narrow exact integers, each at the width its values are
        // held at.
        "boolean" | "tinyint" => Some(1),
        "smallint" => Some(2),
        // A 32-bit integer, a single-precision number and a count of calendar days.
        "integer" | "real" | "float" | "date" => Some(4),
        // The 64-bit values: the wide exact integer, the double-precision number and the
        // instants, each of which is carried as one 64-bit number.
        "bigint" | "double" | "time" | "timestamp" | "timestamp with time zone" => Some(8),
        // An exact fixed-point value is carried as one 64-bit number while its digits fit
        // one, and as a 128-bit number beyond that.
        "decimal" => Some(if column.precision <= DECIMAL_DIGITS_IN_64_BITS {
            8
        } else {
            16
        }),
        // Character data, binary data and the collection types, whose values carry their
        // own length — as does a column the engine reports no type for.
        _ => None,
    }
}

/// The most significant digits an exact fixed-point value carries in 64 bits: a value of a
/// higher precision is carried in 128 (see [`column_width`]).
const DECIMAL_DIGITS_IN_64_BITS: i32 = 18;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{Datum, Row};

    /// One column of a result set, reporting `name` as `column_type`.
    fn column(name: &str, column_type: &str, precision: i32) -> ColumnInfo {
        ColumnInfo {
            name: name.to_string(),
            r#type: column_type.to_string(),
            precision,
            ..ColumnInfo::default()
        }
    }

    /// One row, its values in column order; `None` is a NULL.
    fn row(values: &[Option<&str>]) -> Row {
        Row {
            data: Some(
                values
                    .iter()
                    .map(|value| Datum {
                        var_char_value: value.map(ToString::to_string),
                    })
                    .collect(),
            ),
        }
    }

    /// RULE: a result set holds, per column, one slot per row — the width of a fixed-width
    /// type plus its null byte, or a variable-width value's own bytes plus its offset and
    /// that byte.
    ///
    /// The rows differ along what the rule generalises over: the type of each column, how
    /// many columns and rows there are, whether a value is null, and how long a
    /// variable-width value is.
    #[test]
    fn a_result_set_holds_one_slot_per_value_of_the_width_its_type_is_held_at() {
        // (case, the result set, the bytes it holds)
        let cases: Vec<(&str, StoredResultSet, i64)> = vec![
            (
                "nothing at all",
                StoredResultSet::default(),
                0,
            ),
            (
                "columns but no rows",
                StoredResultSet {
                    column_info: vec![column("n", "integer", 10)],
                    rows: Vec::new(),
                },
                0,
            ),
            (
                // The recorded shape: three rows over two 32-bit integer columns.
                "three rows of two 32-bit integers",
                StoredResultSet {
                    column_info: vec![column("n", "integer", 10), column("doubled", "integer", 10)],
                    rows: vec![
                        row(&[Some("1"), Some("2")]),
                        row(&[Some("2"), Some("4")]),
                        row(&[Some("3"), Some("6")]),
                    ],
                },
                3 * 2 * (4 + 1),
            ),
            (
                "one row of a 64-bit integer, which is wider",
                StoredResultSet {
                    column_info: vec![column("n", "bigint", 19)],
                    rows: vec![row(&[Some("9223372036854775807")])],
                },
                8 + 1,
            ),
            (
                "a truth value, at the narrowest width there is",
                StoredResultSet {
                    column_info: vec![column("yes", "boolean", 0)],
                    rows: vec![row(&[Some("true")]), row(&[Some("false")])],
                },
                2 * (1 + 1),
            ),
            (
                "character data, whose values carry their own length",
                StoredResultSet {
                    column_info: vec![column("word", "varchar", 2_147_483_647)],
                    rows: vec![row(&[Some("abc")]), row(&[Some("")])],
                },
                // Three bytes and its offset and flag, then a value of no bytes at all,
                // which still occupies the two of them.
                (3 + 4 + 1) + (4 + 1),
            ),
            (
                "a NULL of each kind: a slot either way, bytes only where there are some",
                StoredResultSet {
                    column_info: vec![
                        column("n", "integer", 10),
                        column("word", "varchar", 2_147_483_647),
                    ],
                    rows: vec![row(&[None, None])],
                },
                (4 + 1) + (4 + 1),
            ),
            (
                "an exact fixed-point column whose digits fit 64 bits, and one past them",
                StoredResultSet {
                    column_info: vec![column("small", "decimal", 18), column("big", "decimal", 19)],
                    rows: vec![row(&[Some("1.5"), Some("2.5")])],
                },
                (8 + 1) + (16 + 1),
            ),
            (
                "a row that carries fewer values than the result has columns",
                StoredResultSet {
                    column_info: vec![
                        column("n", "integer", 10),
                        column("word", "varchar", 2_147_483_647),
                    ],
                    rows: vec![row(&[Some("1")])],
                },
                (4 + 1) + (4 + 1),
            ),
        ];

        for (case, result, expected) in cases {
            let actual = result_page_bytes(&result);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected} bytes, got {actual}"
            );
        }
    }
}
