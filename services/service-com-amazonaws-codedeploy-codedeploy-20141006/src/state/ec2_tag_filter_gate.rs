// SPDX-License-Identifier: CC0-1.0

//! What an EC2 tag filter a deployment group would be described by has to CARRY:
//! the one place a filter is asked whether it states the parts its own `Type`
//! selects on.
//!
//! An `EC2TagFilter` is a (Key, Value, Type) triple whose `Type` says which of the
//! other two members the filter selects instances on
//! (`smithy_query(query="shape",shape="EC2TagFilter")`, whose `EC2TagFilterType` is
//! KEY_ONLY | VALUE_ONLY | KEY_AND_VALUE). A filter therefore has nothing to select
//! on unless it STATES every member its own type names, and states no member that
//! type does not look at: the two types that select on the tag's value need a
//! `Value` ([`EC2_TAG_VALUE_REQUIRED`]), the two that select on its key need a `Key`
//! ([`EC2_TAG_KEY_REQUIRED`]), and the type that selects on the key ALONE may not
//! carry a value for the service to ignore ([`EC2_TAG_KEY_ONLY_TAKES_NO_VALUE`]).
//! Such a filter describes no tag the caller can have meant, so a deployment group
//! may not be described by it and the call that names it is refused with the
//! modelled `InvalidEC2TagException` (HTTP 400) before anything is stored.
//!
//! The reading is the SAME for both forms the selector takes — `ec2TagFilters`, the
//! flat list, and `ec2TagSet`, the grouped form of the same filters — and at both
//! operations that write a deployment group, so one request earns one refusal
//! whichever member it carries the filter on and whichever operation it was sent
//! to. The group's filters, once stored, are matched against an instance's tags by
//! [`super::tag_filter_matches`]; that is a question about an instance, this one is
//! a question about the REQUEST.

use crate::ops::types::{EC2TagFilter, EC2TagSet};

/// `InvalidEC2TagException` (HTTP 400): the sentence a call carrying an EC2 tag
/// filter that selects on a value while stating none is refused with.
///
/// Fixed text: it names the two filter types the rule is about and the member they
/// require, so no key, value, group or application name of the request stands in
/// it.
pub const EC2_TAG_VALUE_REQUIRED: &str =
    "A value must be provided for VALUE_ONLY and KEY_AND_VALUE EC2 Tags .";

/// `InvalidEC2TagException` (HTTP 400): the sentence a call carrying an EC2 tag
/// filter that selects on a key while stating none is refused with.
///
/// Fixed text, as the service words it — the two filter types the rule is about and
/// the member they require — so nothing of the request stands in it.
pub const EC2_TAG_KEY_REQUIRED: &str =
    "A key must be provided the for KEY_ONLY and KEY_AND_VALUE EC2 Tag Filters.";

/// `InvalidEC2TagException` (HTTP 400): the sentence a call carrying a KEY_ONLY EC2
/// tag filter that ALSO states a value is refused with.
///
/// Fixed text, as the service words it — the filter type the rule is about and the
/// member it does not take — so nothing of the request stands in it.
pub const EC2_TAG_KEY_ONLY_TAKES_NO_VALUE: &str =
    "Values must not be provided for key-only filters.";

/// The `EC2TagFilterType` value that selects instances on the tag's KEY alone.
const KEY_ONLY: &str = "KEY_ONLY";

/// The `EC2TagFilterType` values that select instances on the tag's VALUE
/// (`super::super::ops::types::E_C2_TAG_FILTER_TYPE_VALUES`: KEY_AND_VALUE |
/// KEY_ONLY | VALUE_ONLY), so a filter of either has to state one.
const VALUE_ONLY: &str = "VALUE_ONLY";
/// See [`VALUE_ONLY`].
const KEY_AND_VALUE: &str = "KEY_AND_VALUE";

/// The refusal the EC2 tag selectors of this request earn, or `None` when every
/// filter they carry states what its type selects on.
///
/// `filters` is the flat `ec2TagFilters` list and `tag_set` the grouped
/// `ec2TagSet`, each as the REQUEST named it; a member the request left out names
/// no filter and is judged on nothing. The filters are read in the order they were
/// sent — the flat list, then the groups of the set — and the FIRST one that
/// describes no tag is what the call is refused for, so one request earns one
/// sentence.
///
/// Call it from every operation that writes a deployment group, BEFORE anything is
/// stored.
#[must_use]
pub fn ec2_tag_filter_refusal(
    filters: Option<&[EC2TagFilter]>,
    tag_set: Option<&EC2TagSet>,
) -> Option<&'static str> {
    let grouped = tag_set
        .and_then(|set| set.ec2_tag_set_list.as_ref())
        .map(|groups| groups.iter().flatten());
    let flat = filters.map(<[EC2TagFilter]>::iter);
    let mut described = flat
        .into_iter()
        .flatten()
        .chain(grouped.into_iter().flatten());
    described.find_map(incomplete_for_its_type)
}

/// The refusal `filter` earns, or `None` when it states every member its own type
/// selects on and none it does not.
///
/// A member the request omitted and one it sent empty both state nothing: an empty
/// string is no tag key and no tag value, so neither describes a tag — and neither
/// is a value a key-only filter was given to ignore. A filter stating no type at all
/// selects by the members it does name ([`super::tag_filter_matches`]), so it is
/// asked for none of them.
fn incomplete_for_its_type(filter: &EC2TagFilter) -> Option<&'static str> {
    let kind = filter.r#type.as_deref()?;
    if matches!(kind, VALUE_ONLY | KEY_AND_VALUE) && !states(filter.value.as_deref()) {
        return Some(EC2_TAG_VALUE_REQUIRED);
    }
    if matches!(kind, KEY_ONLY | KEY_AND_VALUE) && !states(filter.key.as_deref()) {
        return Some(EC2_TAG_KEY_REQUIRED);
    }
    if kind == KEY_ONLY && states(filter.value.as_deref()) {
        return Some(EC2_TAG_KEY_ONLY_TAKES_NO_VALUE);
    }
    None
}

/// Whether a filter's member STATES something to select on: a member the request
/// left out and one it sent empty both state nothing.
fn states(member: Option<&str>) -> bool {
    member.is_some_and(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    //! Which EC2 tag selectors a deployment group may be described by. The same
    //! rule is asserted end to end, through the operations a client calls, in
    //! `tests/all/input_refusals_before_any_write.rs`.

    use super::*;

    /// A filter carrying exactly the members the row names.
    fn filter(key: Option<&str>, value: Option<&str>, kind: Option<&str>) -> EC2TagFilter {
        EC2TagFilter {
            key: key.map(str::to_string),
            value: value.map(str::to_string),
            r#type: kind.map(str::to_string),
        }
    }

    /// The grouped form of `groups`.
    fn tag_set(groups: Vec<Vec<EC2TagFilter>>) -> EC2TagSet {
        EC2TagSet {
            ec2_tag_set_list: Some(groups),
        }
    }

    #[test]
    fn a_filter_has_to_state_every_member_its_type_selects_on() {
        // Rows differ along the filter TYPE (`EC2TagFilterType`'s own values:
        // KEY_ONLY | VALUE_ONLY | KEY_AND_VALUE, plus a filter stating no type),
        // along WHICH member its type needs is missing and how (omitted, empty),
        // and along WHERE in the list the offending filter sits.
        let cases: &[(&str, Vec<EC2TagFilter>, Option<&str>)] = &[
            (
                "a KEY_AND_VALUE filter stating both members",
                vec![filter(Some("Stage"), Some("prod"), Some(KEY_AND_VALUE))],
                None,
            ),
            (
                "a KEY_AND_VALUE filter stating no value",
                vec![filter(Some("Stage"), None, Some(KEY_AND_VALUE))],
                Some(EC2_TAG_VALUE_REQUIRED),
            ),
            (
                "a KEY_AND_VALUE filter whose value is empty",
                vec![filter(Some("Stage"), Some(""), Some(KEY_AND_VALUE))],
                Some(EC2_TAG_VALUE_REQUIRED),
            ),
            (
                "a KEY_AND_VALUE filter stating no key",
                vec![filter(None, Some("prod"), Some(KEY_AND_VALUE))],
                Some(EC2_TAG_KEY_REQUIRED),
            ),
            (
                "a KEY_AND_VALUE filter whose key is empty",
                vec![filter(Some(""), Some("prod"), Some(KEY_AND_VALUE))],
                Some(EC2_TAG_KEY_REQUIRED),
            ),
            (
                "a VALUE_ONLY filter stating a value",
                vec![filter(None, Some("prod"), Some(VALUE_ONLY))],
                None,
            ),
            (
                "a VALUE_ONLY filter stating no value",
                vec![filter(Some("Stage"), None, Some(VALUE_ONLY))],
                Some(EC2_TAG_VALUE_REQUIRED),
            ),
            (
                "a VALUE_ONLY filter whose value is empty",
                vec![filter(None, Some(""), Some(VALUE_ONLY))],
                Some(EC2_TAG_VALUE_REQUIRED),
            ),
            (
                "a KEY_ONLY filter stating a key, which does not look at the value",
                vec![filter(Some("Stage"), None, Some(KEY_ONLY))],
                None,
            ),
            (
                "a KEY_ONLY filter carrying a value as well",
                vec![filter(Some("Stage"), Some("prod"), Some(KEY_ONLY))],
                Some(EC2_TAG_KEY_ONLY_TAKES_NO_VALUE),
            ),
            (
                // An empty value is no value, so it is not one the filter was
                // given to ignore either.
                "a KEY_ONLY filter whose value is empty",
                vec![filter(Some("Stage"), Some(""), Some(KEY_ONLY))],
                None,
            ),
            (
                "a KEY_ONLY filter stating no key",
                vec![filter(None, Some("prod"), Some(KEY_ONLY))],
                Some(EC2_TAG_KEY_REQUIRED),
            ),
            (
                "a KEY_ONLY filter whose key is empty",
                vec![filter(Some(""), None, Some(KEY_ONLY))],
                Some(EC2_TAG_KEY_REQUIRED),
            ),
            (
                "a filter stating no type at all",
                vec![filter(Some("Stage"), None, None)],
                None,
            ),
            (
                "the offending filter last in the list",
                vec![
                    filter(Some("Stage"), Some("prod"), Some(KEY_AND_VALUE)),
                    filter(Some("Role"), None, Some(KEY_AND_VALUE)),
                ],
                Some(EC2_TAG_VALUE_REQUIRED),
            ),
            (
                "a filter missing a key behind one missing a value",
                vec![
                    filter(Some("Stage"), None, Some(KEY_AND_VALUE)),
                    filter(None, Some("prod"), Some(KEY_ONLY)),
                ],
                Some(EC2_TAG_VALUE_REQUIRED),
            ),
            ("no filter at all", Vec::new(), None),
        ];

        for (case, filters, expected) in cases {
            // The flat list and the grouped form are read the same way, so every
            // row is asserted through both members.
            let flat = ec2_tag_filter_refusal(Some(filters.as_slice()), None);
            assert_eq!(
                flat, *expected,
                "case {case:?} as ec2TagFilters: expected {expected:?}, got {flat:?}"
            );
            let grouped =
                ec2_tag_filter_refusal(None, Some(&tag_set(vec![filters.clone()])));
            assert_eq!(
                grouped, *expected,
                "case {case:?} as ec2TagSet: expected {expected:?}, got {grouped:?}"
            );
        }
    }

    #[test]
    fn a_tag_set_is_judged_group_by_group() {
        // One well-formed group beside one that is not: the refusal is earned
        // wherever in the set the filter sits.
        let set = tag_set(vec![
            vec![filter(Some("Stage"), Some("prod"), Some(KEY_AND_VALUE))],
            vec![filter(Some("Role"), Some(""), Some(KEY_AND_VALUE))],
        ]);
        let answered = ec2_tag_filter_refusal(None, Some(&set));
        assert_eq!(
            answered,
            Some(EC2_TAG_VALUE_REQUIRED),
            "case \"a second group whose filter states no value\": expected the refusal, got \
             {answered:?}"
        );
        // And a KEY_ONLY group whose filter states no key earns the key sentence
        // wherever it sits.
        let keyless = tag_set(vec![
            vec![filter(Some("Stage"), Some("prod"), Some(KEY_AND_VALUE))],
            vec![filter(None, None, Some(KEY_ONLY))],
        ]);
        let answered = ec2_tag_filter_refusal(None, Some(&keyless));
        assert_eq!(
            answered,
            Some(EC2_TAG_KEY_REQUIRED),
            "case \"a second group whose filter states no key\": expected the refusal, got \
             {answered:?}"
        );
        // And a set with no list at all names no filter.
        let empty = ec2_tag_filter_refusal(None, Some(&EC2TagSet::default()));
        assert_eq!(
            empty, None,
            "case \"a tag set naming no group\": expected no refusal, got {empty:?}"
        );
    }
}
