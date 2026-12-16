// SPDX-License-Identifier: CC0-1.0

//! What a `Search*` of this service's control plane admits a stored resource by: the leaf
//! string condition, the tag conditions a search filter carries, and the AND/OR tree both
//! of them hang in.
//!
//! One concern, so one file. Every control-plane search of this service is modelled the same
//! way — a criteria shape holding `AndConditions`, `OrConditions` and a `StringCondition`
//! leaf, beside a search filter holding a `ControlPlaneTagFilter`
//! (`smithy_query(query="shape",shape="QuickConnectSearchCriteria,ControlPlaneTagFilter")`) —
//! so the rule that reads one is written once here and each search names only the fields
//! ITS resource publishes ([`SearchableFields`]).
//!
//! The reading of each part, and where it comes from:
//!
//! * A LEAF names a field and a value, and the comparison the model's own enum admits
//!   (`smithy_query(query="shape",shape="StringComparisonType")` -> STARTS_WITH, CONTAINS,
//!   EXACT) decides how the two are compared, on the value as the resource holds it.
//! * `AndConditions` is "a list of conditions which would be applied together with an AND
//!   condition" and `OrConditions` the same with OR
//!   (`smithy_query(query="doc",shape="QuickConnectSearchCriteria",member="AndConditions")`),
//!   so a node admits a resource when every part it CARRIES admits it, and a list carrying
//!   no condition constrains nothing.
//! * A tag filter "accepts an OR of AND (List of List) input"
//!   (`smithy_query(query="doc",shape="ControlPlaneTagFilter")`), so the outer list is
//!   satisfied by any inner list all of whose conditions the resource's tags satisfy.
//!
//! A field the resource does not publish, and a condition naming no field at all, admit no
//! resource: a criteria the service cannot evaluate narrows the answer to nothing rather
//! than widening it to everything.

use std::collections::BTreeMap;

use crate::ops::types::{ControlPlaneTagFilter, StringCondition, TagCondition};

/// The comparison a `StringCondition` that names none is read as: the prefix match, the
/// comparison a search of a resource by the opening of its name makes
/// (`com.amazonaws.connect#StringComparisonType`, whose member the model leaves optional and
/// documents no default for).
pub const DEFAULT_STRING_COMPARISON: &str = "STARTS_WITH";

/// How many levels of a criteria tree are evaluated. The tree comes from the request, so its
/// depth is the caller's to choose; the walk below is recursive, and this is what keeps the
/// work one request can drive — and the stack it is driven on — finite. A node deeper than
/// this is not evaluated, and so admits nothing.
pub const SEARCH_CRITERIA_DEPTH: usize = 16;

/// A resource's searchable fields: each `FieldName` the model documents for that resource's
/// search criteria, paired with the value this resource holds for it, or `None` where the
/// resource carries none (an absent description is a field no condition on it admits).
pub type SearchableFields<'a> = &'a [(&'a str, Option<&'a str>)];

/// One node of a search criteria tree, as every `Search*` criteria shape of this service is
/// modelled: sub-conditions joined by AND, sub-conditions joined by OR, and a string
/// condition leaf. Each search's own criteria type implements it, so the walk below is
/// written once for all of them.
pub trait SearchCriteria: Sized {
    /// The sub-conditions that all have to admit a resource, empty where the node carries
    /// none.
    fn and_conditions(&self) -> &[Self];
    /// The sub-conditions any one of which admits a resource, empty where the node carries
    /// none.
    fn or_conditions(&self) -> &[Self];
    /// The leaf condition this node compares a field by, where it carries one.
    fn string_condition(&self) -> Option<&StringCondition>;
}

/// Whether `criteria` admits a resource whose searchable fields are `fields`.
///
/// Every part the node carries has to admit it, and a part it does not carry says nothing —
/// so an empty criteria admits every resource, which is what makes a search without criteria
/// a listing of the collection.
#[must_use]
pub fn criteria_admits<C: SearchCriteria>(criteria: &C, fields: SearchableFields<'_>) -> bool {
    admits(criteria, fields, SEARCH_CRITERIA_DEPTH)
}

/// [`criteria_admits`] with the depth still left to walk; a node past
/// [`SEARCH_CRITERIA_DEPTH`] admits nothing.
fn admits<C: SearchCriteria>(criteria: &C, fields: SearchableFields<'_>, budget: usize) -> bool {
    let Some(deeper) = budget.checked_sub(1) else {
        return false;
    };
    let and = criteria.and_conditions();
    let or = criteria.or_conditions();
    criteria
        .string_condition()
        .is_none_or(|condition| string_condition_admits(condition, fields))
        && (and.is_empty() || and.iter().all(|child| admits(child, fields, deeper)))
        && (or.is_empty() || or.iter().any(|child| admits(child, fields, deeper)))
}

/// Whether the leaf `condition` admits a resource whose searchable fields are `fields`.
///
/// The field is the one the condition names, matched against the names the resource
/// publishes without regard to case, so the documented spelling and the member's own both
/// name it. The value is compared as the resource holds it, the way the comparison the
/// condition names reads it; a condition naming no field, or a field this resource does not
/// publish or holds no value for, admits nothing.
#[must_use]
pub fn string_condition_admits(
    condition: &StringCondition,
    fields: SearchableFields<'_>,
) -> bool {
    let Some(field_name) = condition.field_name.as_deref() else {
        return false;
    };
    let Some((_, held)) = fields
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(field_name))
    else {
        return false;
    };
    let Some(held) = held else {
        return false;
    };
    let value = condition.value.as_deref().unwrap_or_default();
    match condition
        .comparison_type
        .as_deref()
        .unwrap_or(DEFAULT_STRING_COMPARISON)
    {
        "EXACT" => *held == value,
        "CONTAINS" => held.contains(value),
        "STARTS_WITH" => held.starts_with(value),
        // The member targets an enum, so the request boundary has already refused every
        // value but the three above by the time a handler asks this.
        _ => false,
    }
}

/// Whether the tag conditions `filter` carries admit a resource carrying `tags`.
///
/// As [`criteria_admits`] reads a criteria node: every part the filter carries has to admit
/// the resource, the outer list of the OR-of-AND input is satisfied by any one of its inner
/// lists, and a list carrying no condition constrains nothing.
#[must_use]
pub fn tag_filter_admits(
    filter: &ControlPlaneTagFilter,
    tags: &BTreeMap<String, String>,
) -> bool {
    let and = filter.and_conditions.as_deref().unwrap_or_default();
    let or = filter.or_conditions.as_deref().unwrap_or_default();
    filter
        .tag_condition
        .as_ref()
        .is_none_or(|condition| tag_condition_admits(condition, tags))
        && (and.is_empty()
            || and
                .iter()
                .all(|condition| tag_condition_admits(condition, tags)))
        && (or.is_empty()
            || or.iter().any(|group| {
                group
                    .iter()
                    .all(|condition| tag_condition_admits(condition, tags))
            }))
}

/// Whether one tag condition admits a resource carrying `tags`: the resource has to carry the
/// key the condition names, with the value it names where it names one. A condition naming no
/// key admits nothing.
#[must_use]
pub fn tag_condition_admits(condition: &TagCondition, tags: &BTreeMap<String, String>) -> bool {
    let Some(key) = condition.tag_key.as_deref() else {
        return false;
    };
    let Some(held) = tags.get(key) else {
        return false;
    };
    condition
        .tag_value
        .as_deref()
        .is_none_or(|value| held == value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::QuickConnectSearchCriteria;

    /// A leaf condition on `field`, comparing `value` the way `comparison` names.
    fn leaf(field: &str, value: &str, comparison: Option<&str>) -> StringCondition {
        StringCondition {
            field_name: Some(field.to_string()),
            value: Some(value.to_string()),
            comparison_type: comparison.map(str::to_string),
        }
    }

    /// The fields one resource publishes, for the rows below.
    fn fields<'a>(name: &'a str, description: Option<&'a str>) -> [(&'a str, Option<&'a str>); 2] {
        [("name", Some(name)), ("description", description)]
    }

    /// RULE: a leaf condition admits a resource when the field it names holds a value the
    /// comparison it names admits, and nothing else does.
    ///
    /// The rows cross the three comparisons the model's enum declares with the ways a value
    /// can relate to the one held (equal, a prefix, inside it, absent from it), plus the
    /// comparison left out, a field the resource does not publish and a field it holds no
    /// value for.
    #[test]
    fn a_leaf_condition_admits_what_its_comparison_admits() {
        let held = fields("Transfer to Sales", None);
        let cases: [(&str, StringCondition, bool); 10] = [
            ("exact, equal", leaf("name", "Transfer to Sales", Some("EXACT")), true),
            ("exact, a prefix", leaf("name", "Transfer", Some("EXACT")), false),
            ("starts with, a prefix", leaf("name", "Transfer", Some("STARTS_WITH")), true),
            ("starts with, inside", leaf("name", "to Sales", Some("STARTS_WITH")), false),
            ("contains, inside", leaf("name", "to Sales", Some("CONTAINS")), true),
            ("contains, absent", leaf("name", "Marketing", Some("CONTAINS")), false),
            ("no comparison, a prefix", leaf("name", "Transfer", None), true),
            ("no comparison, inside", leaf("name", "to Sales", None), false),
            ("a field the resource does not publish", leaf("arn", "Transfer", Some("CONTAINS")), false),
            ("a field it holds no value for", leaf("description", "", Some("CONTAINS")), false),
        ];
        for (case, condition, expected) in cases {
            let actual = string_condition_admits(&condition, &held);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected admitted={expected}, got {actual} for {condition:?}"
            );
        }
    }

    /// RULE: a criteria node admits a resource when every part it carries admits it — an AND
    /// list all of its children, an OR list any one of them — and a part it does not carry
    /// says nothing.
    #[test]
    fn a_criteria_node_joins_the_parts_it_carries() {
        let held = fields("Transfer to Sales", Some("the sales queue"));
        let node = |string_condition: Option<StringCondition>,
                    and: Option<Vec<QuickConnectSearchCriteria>>,
                    or: Option<Vec<QuickConnectSearchCriteria>>| {
            QuickConnectSearchCriteria {
                string_condition,
                and_conditions: and,
                or_conditions: or,
            }
        };
        let on = |field: &str, value: &str| {
            node(Some(leaf(field, value, Some("CONTAINS"))), None, None)
        };
        let cases: [(&str, QuickConnectSearchCriteria, bool); 8] = [
            ("nothing at all", node(None, None, None), true),
            ("a leaf that admits", on("name", "Sales"), true),
            ("a leaf that does not", on("name", "Marketing"), false),
            (
                "AND of two that admit",
                node(None, Some(vec![on("name", "Sales"), on("description", "queue")]), None),
                true,
            ),
            (
                "AND where one does not",
                node(None, Some(vec![on("name", "Sales"), on("description", "flow")]), None),
                false,
            ),
            (
                "OR where one admits",
                node(None, None, Some(vec![on("name", "Marketing"), on("description", "queue")])),
                true,
            ),
            (
                "OR where neither does",
                node(None, None, Some(vec![on("name", "Marketing"), on("description", "flow")])),
                false,
            ),
            (
                "an empty list beside a leaf that admits",
                node(Some(leaf("name", "Sales", Some("CONTAINS"))), Some(Vec::new()), Some(Vec::new())),
                true,
            ),
        ];
        for (case, criteria, expected) in cases {
            let actual = criteria_admits(&criteria, &held);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected admitted={expected}, got {actual}"
            );
        }
    }

    /// RULE: a tag filter admits a resource whose tags satisfy every part it carries, its
    /// OR-of-AND input being satisfied by any one inner list.
    #[test]
    fn a_tag_filter_reads_an_or_of_and_input() {
        let tags: BTreeMap<String, String> = [("team", "sales"), ("tier", "gold")]
            .into_iter()
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect();
        let condition = |key: &str, value: Option<&str>| TagCondition {
            tag_key: Some(key.to_string()),
            tag_value: value.map(str::to_string),
        };
        let filter = |tag_condition: Option<TagCondition>,
                      and: Option<Vec<TagCondition>>,
                      or: Option<Vec<Vec<TagCondition>>>| ControlPlaneTagFilter {
            tag_condition,
            and_conditions: and,
            or_conditions: or,
        };
        let cases: [(&str, ControlPlaneTagFilter, bool); 7] = [
            ("nothing at all", filter(None, None, None), true),
            ("one condition it carries", filter(Some(condition("team", Some("sales"))), None, None), true),
            ("a value it does not hold", filter(Some(condition("team", Some("support"))), None, None), false),
            ("a key alone", filter(Some(condition("tier", None)), None, None), true),
            ("a key it does not carry", filter(Some(condition("owner", None)), None, None), false),
            (
                "AND of both tags",
                filter(None, Some(vec![condition("team", Some("sales")), condition("tier", Some("gold"))]), None),
                true,
            ),
            (
                "OR where the second inner list holds",
                filter(
                    None,
                    None,
                    Some(vec![
                        vec![condition("team", Some("support"))],
                        vec![condition("tier", Some("gold"))],
                    ]),
                ),
                true,
            ),
        ];
        for (case, filter, expected) in cases {
            let actual = tag_filter_admits(&filter, &tags);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected admitted={expected}, got {actual}"
            );
        }
    }

    /// RULE: a criteria tree deeper than the walk evaluates admits nothing, so a request
    /// cannot drive an unbounded walk.
    #[test]
    fn a_tree_deeper_than_the_walk_admits_nothing() {
        let held = fields("Transfer to Sales", None);
        let mut criteria = QuickConnectSearchCriteria {
            string_condition: Some(leaf("name", "Transfer", Some("STARTS_WITH"))),
            and_conditions: None,
            or_conditions: None,
        };
        // Each wrap is one more level between the root and the leaf that admits.
        for depth in 1..=SEARCH_CRITERIA_DEPTH + 1 {
            criteria = QuickConnectSearchCriteria {
                string_condition: None,
                and_conditions: Some(vec![criteria]),
                or_conditions: None,
            };
            let expected = depth < SEARCH_CRITERIA_DEPTH;
            let actual = criteria_admits(&criteria, &held);
            assert_eq!(
                actual, expected,
                "case {depth} levels: expected admitted={expected}, got {actual}"
            );
        }
    }
}
