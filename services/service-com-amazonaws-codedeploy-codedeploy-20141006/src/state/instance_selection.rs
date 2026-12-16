// SPDX-License-Identifier: CC0-1.0

//! How a deployment group's INSTANCE SELECTION is reported: the one place a
//! stored tag-filter list becomes the member a read answers with.
//!
//! A deployment group states which instances it deploys to in exactly one of two
//! forms per fleet — a flat tag-FILTER LIST (`ec2TagFilters`,
//! `onPremisesInstanceTagFilters`) or a grouped TAG SET (`ec2TagSet`,
//! `onPremisesTagSet`) — and never in both: a request naming both forms for the
//! same fleet is refused (`InvalidEC2TagCombinationException`,
//! `InvalidOnPremisesTagCombinationException`), and a write that names one form
//! clears the other. So a group whose selection is a tag set holds NO filter list
//! at all, and the member that would carry one is absent from the read rather
//! than reported as an empty list; a group whose selection is a filter list
//! reports that list, the empty list included, so a client can index the member
//! instead of telling absent from empty.

/// A fleet's tag-FILTER list as a read reports it: the list the group holds,
/// the empty list included, or nothing at all when the group's selection for
/// that fleet is a TAG SET instead.
///
/// `filters` is the stored list and `selects_by_tag_set` says whether the group
/// holds the grouped form for the same fleet. A stored list that carries entries
/// is reported whatever else the group holds, so a group that somehow holds both
/// forms still reports everything it selects on.
#[must_use]
pub fn reported_filters<T: Clone>(filters: &[T], selects_by_tag_set: bool) -> Option<Vec<T>> {
    (!filters.is_empty() || !selects_by_tag_set).then(|| filters.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the reporting table: the case name, the stored filters,
    /// whether the group selects by a tag set, and what the member reports.
    type ReportCase<'a> = (&'a str, &'a [&'a str], bool, Option<Vec<&'a str>>);

    #[test]
    fn a_filter_list_is_reported_unless_the_selection_is_a_tag_set() {
        // Rows differ along what the rule generalises over: how many filters the
        // group holds, and which form its selection takes.
        let cases: &[ReportCase<'_>] = &[
            ("no filters, no tag set", &[], false, Some(Vec::new())),
            ("no filters, a tag set", &[], true, None),
            ("one filter, no tag set", &["stage"], false, Some(vec!["stage"])),
            ("one filter, a tag set", &["stage"], true, Some(vec!["stage"])),
            (
                "several filters, no tag set",
                &["stage", "tier", "owner"],
                false,
                Some(vec!["stage", "tier", "owner"]),
            ),
        ];

        for (case, filters, selects_by_tag_set, expected) in cases {
            let answered = reported_filters(filters, *selects_by_tag_set);
            assert_eq!(
                answered.as_deref(),
                expected.as_deref(),
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
