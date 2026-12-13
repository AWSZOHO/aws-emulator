// SPDX-License-Identifier: CC0-1.0

//! What a data quality LISTING reads out of its input before it reads anything of the store:
//! the window its filter criteria describe, the data source they filter by, and the
//! continuation token they resume from.
//!
//! Every data quality listing validates its criteria before reporting a page — "the filter
//! criteria" of each of them is a conjunction of bounds, and a conjunction that admits no
//! instant at all, or a data source that addresses no table, is bad input rather than a page
//! of nothing. The checks live HERE, in one place, so the four listings that filter by a time
//! window and page over the same cursor
//! ([`crate::state::history_page_cursor`]) read their input the same way; each operation
//! states its OWN refusal wording ([`crate::state::messages`]), because Glue words the same
//! refusal differently per operation.

use super::*;

/// The pair of bounds of a filter window no instant can sit in, and `None` for one an
/// instant can.
///
/// A bound the criteria leave out narrows nothing, so criteria naming one bound or none
/// describe a window every instant can sit in. Criteria naming BOTH describe the span between
/// them, and the span is read the way the listings read it ([`instant_window_admits`]) —
/// strictly inside both bounds — so an `…After` bound that is not strictly before the
/// `…Before` bound describes no span at all, and the two bounds are answered for the refusing
/// operation to word its refusal over.
#[must_use]
pub fn inverted_filter_window<'bounds>(
    after: Option<&'bounds ::aws_smithy_types::DateTime>,
    before: Option<&'bounds ::aws_smithy_types::DateTime>,
) -> Option<(
    &'bounds ::aws_smithy_types::DateTime,
    &'bounds ::aws_smithy_types::DateTime,
)> {
    let (after, before) = (after?, before?);
    (after.as_secs_f64() >= before.as_secs_f64()).then_some((after, before))
}

/// Whether `data_source` carries a plain `GlueTable` and nothing else.
///
/// A `DataSource` is "an Glue table" under either of two members, both optional
/// ([`data_source_table`] reads the table out of whichever carries it). A listing that
/// filters by the plain table alone admits only the one member: a data source carrying the
/// data quality table instead, carrying both, or carrying neither, is not one it filters by.
#[must_use]
pub fn names_only_glue_table(data_source: &DataSource) -> bool {
    data_source.glue_table.is_some() && data_source.data_quality_glue_table.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An instant as a filter's bound carries one.
    fn at(seconds: i64) -> ::aws_smithy_types::DateTime {
        ::aws_smithy_types::DateTime::from_secs(seconds)
    }

    /// A window is ordered exactly when the bounds it names leave a span between them: the
    /// pair in order, a pair naming the same instant (a span of nothing), the pair inverted,
    /// and every pair in which a bound is missing.
    #[test]
    fn a_window_is_ordered_when_its_bounds_leave_a_span() {
        let cases = [
            ("both bounds, in order", Some(10), Some(20), true),
            ("both bounds, one second apart", Some(19), Some(20), true),
            ("both bounds, the same instant", Some(20), Some(20), false),
            ("both bounds, inverted", Some(21), Some(20), false),
            ("both bounds, inverted by a span", Some(2_000), Some(20), false),
            ("no after bound", None, Some(20), true),
            ("no before bound", Some(20), None, true),
            ("neither bound", None, None, true),
            ("both bounds before the epoch, in order", Some(-20), Some(-10), true),
            ("both bounds before the epoch, inverted", Some(-10), Some(-20), false),
        ];
        for (case, after, before, expected) in cases {
            let after = after.map(at);
            let before = before.map(at);
            let inverted = inverted_filter_window(after.as_ref(), before.as_ref());
            assert_eq!(
                inverted.is_none(),
                expected,
                "case {case:?}: expected ordered {expected}, got {inverted:?}"
            );
            if let Some((reported_after, reported_before)) = inverted {
                // The bounds answered are the ones the criteria submitted, which is what the
                // refusing operation words its message over.
                assert_eq!(
                    (Some(reported_after), Some(reported_before)),
                    (after.as_ref(), before.as_ref()),
                    "case {case:?}: the bounds answered must be the submitted pair"
                );
            }
        }
    }

    /// The data source a listing that filters by the plain Glue table admits: that member
    /// alone, and no other combination of the two a `DataSource` can carry.
    #[test]
    fn only_a_plain_glue_table_is_named_by_itself() {
        let glue_table = GlueTable {
            database_name: "sales".to_string(),
            table_name: "orders".to_string(),
            ..GlueTable::default()
        };
        let data_quality_table = DataQualityGlueTable {
            database_name: "sales".to_string(),
            table_name: "orders".to_string(),
            ..DataQualityGlueTable::default()
        };
        let cases = [
            (
                "the plain table alone",
                Some(glue_table.clone()),
                None,
                true,
            ),
            (
                "the data quality table alone",
                None,
                Some(data_quality_table.clone()),
                false,
            ),
            (
                "both tables",
                Some(glue_table),
                Some(data_quality_table),
                false,
            ),
            ("neither table", None, None, false),
        ];
        for (case, glue_table, data_quality_glue_table, expected) in cases {
            let data_source = DataSource {
                glue_table,
                data_quality_glue_table,
            };
            let named = names_only_glue_table(&data_source);
            assert_eq!(
                named, expected,
                "case {case:?}: expected named-only-GlueTable {expected}, got {named}"
            );
        }
    }
}
