// SPDX-License-Identifier: CC0-1.0

//! What `$util.transform.toSubscriptionFilter` writes: the SUBSCRIPTION FILTER a filter object
//! comes to, the value `extensions.setSubscriptionFilter` installs on a subscription.
//!
//! A subscription filter is a `filterGroup`: a list of filter objects, each carrying `filters`
//! of `{fieldName, operator, value}`, where a publication satisfies the group when it satisfies
//! ANY of its objects and satisfies an object when EVERY filter of that object holds
//! (`crate::service::graphql_api::subscription_filters` evaluates exactly that). So the group is
//! an OR of ANDs, and writing one is putting the predicate the filter object states
//! ([`super::filter_object`]) into that form: one filter object per way the predicate can hold.
//!
//! The operator each filter carries is the one the filter object named: the comparisons a
//! subscription filter is evaluated under are named as the filter language names them, so the
//! translation moves the comparison rather than renaming it, and the ONE place an operator
//! decides anything is the evaluation that reads it. A filter object stating a NEGATED GROUP
//! (`not`) states nothing a group of filters can hold instead, so no filter is written from it
//! at all.
//!
//! Nothing here reads or writes any state: it is a pure transformation of the value the call was
//! made with, bounded by how many filter objects one group may hold ([`MAX_FILTER_OBJECTS`]).

use ::serde_json::{Map as JsonMap, Value as Json};

use super::filter_object::{self, Comparison, Predicate};

/// The subscription filter `stated` comes to, or `None` where the call states nothing a filter
/// group can be written from.
///
/// `ignored` and `rules` are the helper's own further parameters, taken as its published
/// parameter list states them: `ignoredFields` names the attributes left OUT of the translation,
/// and `rulesObject` is a filter object whose own comparisons are added to every filter object
/// written — the filters a subscription is held to whatever the caller's filter said.
pub(super) fn document(
    stated: &Json,
    ignored: Option<&Json>,
    rules: Option<&Json>,
) -> Option<Json> {
    let left_out = ignored_fields(ignored);
    let mut objects = ways_to_hold(&filter_object::read(stated)?)?;
    for filters in &mut objects {
        filters.retain(|filter| !left_out.contains(&filter.attribute));
    }
    objects.retain(|filters| !filters.is_empty());
    if let Some(held) = rules.filter(|rules| !rules.is_null()) {
        let added = ways_to_hold(&filter_object::read(held)?)?;
        objects = combined(&[objects, added])?;
    }
    if objects.is_empty() {
        return None;
    }
    let group: Vec<Json> = objects
        .iter()
        .map(|filters| written_object(filters))
        .collect();
    let mut filter = JsonMap::new();
    filter.insert(FILTER_GROUP_MEMBER.to_string(), Json::Array(group));
    Some(Json::Object(filter))
}

/// The attributes a call asks to be left out: the names the `ignoredFields` parameter lists, or
/// the one name it states on its own. A call naming none leaves none out.
fn ignored_fields(stated: Option<&Json>) -> Vec<String> {
    match stated {
        Some(Json::Array(listed)) => listed
            .iter()
            .filter_map(|name| name.as_str().map(str::to_string))
            .collect(),
        Some(Json::String(name)) => vec![name.clone()],
        _ => Vec::new(),
    }
}

/// Every way `predicate` can hold, as the conjunctions of comparisons that each satisfy it:
/// one entry per filter object of the group.
///
/// `None` for a predicate no group of filters can state — a negated group — and for one whose
/// ways to hold are more than a group may carry ([`MAX_FILTER_OBJECTS`]) or whose filters are
/// more than a group may write ([`MAX_FILTERS`]).
fn ways_to_hold(predicate: &Predicate) -> Option<Vec<Vec<Comparison>>> {
    match predicate {
        Predicate::Compared(comparison) => Some(vec![vec![comparison.clone()]]),
        // Every part has to hold, so a way to hold the whole is one way to hold each part
        // taken together: the ways multiply ([`combined`]).
        Predicate::All(parts) => {
            let held: Option<Vec<Vec<Vec<Comparison>>>> =
                parts.iter().map(ways_to_hold).collect();
            combined(&held?)
        }
        // Any part may hold, so every way to hold any part is a way to hold the whole.
        Predicate::Any(parts) => {
            let mut ways: Vec<Vec<Comparison>> = Vec::new();
            for part in parts {
                ways.extend(ways_to_hold(part)?);
                if ways.len() > MAX_FILTER_OBJECTS {
                    return None;
                }
            }
            Some(ways)
        }
        Predicate::Not(_) => None,
    }
}

/// The ways to hold EVERY one of `held` TOGETHER: one way per combination of a way to hold each
/// of them, which is how a conjunction of groups multiplies the ways it can hold.
///
/// Refused BEFORE anything is built where the combinations are more than a group may carry
/// ([`MAX_FILTER_OBJECTS`]) or the filters they would hold are more than a group may write
/// ([`MAX_FILTERS`]): the ways to hold a caller-supplied filter multiply with every group it
/// nests, so what that costs is decided from the COUNTS rather than by building and measuring.
///
/// Each combination is then built ONCE, so one comparison is copied once per written filter and
/// never again — a combination is addressed by reading the combinations' index as a digit per
/// part, which is what keeps the cost the size of the answer rather than the square of the parts.
fn combined(held: &[Vec<Vec<Comparison>>]) -> Option<Vec<Vec<Comparison>>> {
    let mut combinations: usize = 1;
    let mut filters: usize = 0;
    for ways in held {
        combinations = combinations.checked_mul(ways.len())?;
        if combinations > MAX_FILTER_OBJECTS {
            return None;
        }
        filters = filters.saturating_add(ways.iter().map(Vec::len).max().unwrap_or(0));
    }
    if combinations.saturating_mul(filters) > MAX_FILTERS {
        return None;
    }
    let mut combined = Vec::with_capacity(combinations);
    for combination in 0..combinations {
        let mut way = Vec::with_capacity(filters);
        let mut addressed = combination;
        for ways in held {
            // Never zero: a part with no way to hold it makes the whole product zero, so this
            // loop runs for no combination at all.
            let width = ways.len().max(1);
            if let Some(chosen) = ways.get(addressed % width) {
                way.extend(chosen.iter().cloned());
            }
            addressed /= width;
        }
        combined.push(way);
    }
    Some(combined)
}

/// ONE filter object of the group: the filters that all have to hold, each naming the member of
/// the publication it is about, the operator it compares under and the value it compares with.
fn written_object(filters: &[Comparison]) -> Json {
    let written: Vec<Json> = filters
        .iter()
        .map(|filter| {
            let mut entry = JsonMap::new();
            entry.insert(
                FIELD_NAME_MEMBER.to_string(),
                Json::String(filter.attribute.clone()),
            );
            entry.insert(
                OPERATOR_MEMBER.to_string(),
                Json::String(filter.operator.clone()),
            );
            entry.insert(VALUE_MEMBER.to_string(), filter.operand.clone());
            Json::Object(entry)
        })
        .collect();
    let mut object = JsonMap::new();
    object.insert(FILTERS_MEMBER.to_string(), Json::Array(written));
    Json::Object(object)
}

/// The members a subscription filter is written in, as the plane that evaluates one reads them
/// (`crate::service::graphql_api::subscription_filters`).
const FILTER_GROUP_MEMBER: &str = "filterGroup";
/// See [`FILTER_GROUP_MEMBER`].
const FILTERS_MEMBER: &str = "filters";
/// See [`FILTER_GROUP_MEMBER`].
const FIELD_NAME_MEMBER: &str = "fieldName";
/// See [`FILTER_GROUP_MEMBER`].
const OPERATOR_MEMBER: &str = "operator";
/// See [`FILTER_GROUP_MEMBER`].
const VALUE_MEMBER: &str = "value";

/// How many filter objects ONE group written here may carry: a bound of this emulator's own, as
/// every other ceiling an evaluation is held to, because the ways a filter can hold multiply
/// with every group the caller nests.
const MAX_FILTER_OBJECTS: usize = 64;

/// And how many FILTERS one written group may carry between all of its objects — the product of
/// how many objects it holds and how many comparisons each of them states, which is what the
/// answer costs to build. Bounded for the reason the object count is, because the two factors
/// multiply: the comparisons one filter object may state are bounded where the filter is READ
/// (`super::filter_object`), and this is the bound on the two together.
const MAX_FILTERS: usize = 256;

#[cfg(test)]
mod tests {
    use ::serde_json::json;

    use super::*;

    /// The group written from a filter object is the OR of ANDs that filter states.
    #[test]
    fn a_filter_object_is_written_as_the_group_of_filters_it_states() {
        /// One row: the filter a caller states, the further parameters the call names, and the
        /// subscription filter it comes to.
        struct Row {
            case: &'static str,
            stated: Json,
            ignored: Option<Json>,
            rules: Option<Json>,
            expected: Option<Json>,
        }
        // The rows differ along what the rule generalises over: how many attributes and
        // operators the filter names, which group joins them, whether a group multiplies the
        // ways it can hold, the further parameters the call names, and the inputs no group can
        // be written from.
        let rows: Vec<Row> = vec![
            Row {
                case: "one attribute compared under one operator",
                stated: json!({"title": {"eq": "lost"}}),
                ignored: None,
                rules: None,
                expected: Some(json!({"filterGroup": [
                    {"filters": [{"fieldName": "title", "operator": "eq", "value": "lost"}]},
                ]})),
            },
            Row {
                case: "two attributes, which hold together in one filter object",
                stated: json!({"title": {"eq": "lost"}, "votes": {"gt": 3}}),
                ignored: None,
                rules: None,
                expected: Some(json!({"filterGroup": [
                    {"filters": [
                        {"fieldName": "title", "operator": "eq", "value": "lost"},
                        {"fieldName": "votes", "operator": "gt", "value": 3},
                    ]},
                ]})),
            },
            Row {
                case: "an or group, whose branches are filter objects of their own",
                stated: json!({"or": [{"title": {"eq": "a"}}, {"votes": {"between": [1, 9]}}]}),
                ignored: None,
                rules: None,
                expected: Some(json!({"filterGroup": [
                    {"filters": [{"fieldName": "title", "operator": "eq", "value": "a"}]},
                    {"filters": [
                        {"fieldName": "votes", "operator": "between", "value": [1, 9]},
                    ]},
                ]})),
            },
            Row {
                case: "an and over an or, whose ways to hold multiply",
                stated: json!({
                    "and": [
                        {"votes": {"ge": 1}},
                        {"or": [{"title": {"eq": "a"}}, {"title": {"eq": "b"}}]},
                    ]
                }),
                ignored: None,
                rules: None,
                expected: Some(json!({"filterGroup": [
                    {"filters": [
                        {"fieldName": "votes", "operator": "ge", "value": 1},
                        {"fieldName": "title", "operator": "eq", "value": "a"},
                    ]},
                    {"filters": [
                        {"fieldName": "votes", "operator": "ge", "value": 1},
                        {"fieldName": "title", "operator": "eq", "value": "b"},
                    ]},
                ]})),
            },
            Row {
                case: "an attribute the call asks to be left out",
                stated: json!({"title": {"eq": "lost"}, "secret": {"eq": "x"}}),
                ignored: Some(json!(["secret"])),
                rules: None,
                expected: Some(json!({"filterGroup": [
                    {"filters": [{"fieldName": "title", "operator": "eq", "value": "lost"}]},
                ]})),
            },
            Row {
                case: "a rule added to every filter object written",
                stated: json!({"or": [{"title": {"eq": "a"}}, {"title": {"eq": "b"}}]}),
                ignored: None,
                rules: Some(json!({"tenant": {"eq": "t-1"}})),
                expected: Some(json!({"filterGroup": [
                    {"filters": [
                        {"fieldName": "title", "operator": "eq", "value": "a"},
                        {"fieldName": "tenant", "operator": "eq", "value": "t-1"},
                    ]},
                    {"filters": [
                        {"fieldName": "title", "operator": "eq", "value": "b"},
                        {"fieldName": "tenant", "operator": "eq", "value": "t-1"},
                    ]},
                ]})),
            },
            Row {
                case: "a negated group, which no group of filters states",
                stated: json!({"not": {"title": {"eq": "a"}}}),
                ignored: None,
                rules: None,
                expected: None,
            },
            Row {
                case: "a value that states no filter at all",
                stated: json!("every record"),
                ignored: None,
                rules: None,
                expected: None,
            },
            Row {
                case: "a filter whose only attribute is left out",
                stated: json!({"secret": {"eq": "x"}}),
                ignored: Some(json!(["secret"])),
                rules: None,
                expected: None,
            },
        ];
        for row in &rows {
            let actual = document(&row.stated, row.ignored.as_ref(), row.rules.as_ref());
            assert_eq!(
                actual, row.expected,
                "case {:?}: expected {:?}, got {actual:?}",
                row.case, row.expected
            );
        }
    }

    /// A filter whose ways to hold run past the bound is written as no group at all, and so is
    /// one whose ways and comparisons together would write more filters than a group carries.
    #[test]
    fn a_filter_past_either_bound_on_what_a_group_carries_is_written_as_none() {
        // An `or` of `count` branches, each comparing one attribute of its own: `count` ways
        // to hold, one comparison each.
        let branches = |count: usize| {
            let listed: Vec<Json> = (0..count)
                .map(|index| json!({format!("branch{index}"): {"eq": index}}))
                .collect();
            json!({"or": listed})
        };
        // One object comparing `count` attributes, which is ONE way holding `count` filters.
        let attributes = |count: usize| {
            let mut members = ::serde_json::Map::new();
            for index in 0..count {
                members.insert(format!("attribute{index}"), json!({"eq": index}));
            }
            Json::Object(members)
        };
        // The rows differ along WHICH bound the filter runs past: the number of filter objects
        // (the ways multiply with every group nested), the number of filters the objects hold
        // together (the ways multiplied by the comparisons each carries), and the filter that
        // runs past neither.
        let rows: Vec<(&str, Json, bool)> = vec![
            (
                "more ways to hold than a group carries",
                json!({"and": (0..7).map(|_| branches(2)).collect::<Vec<Json>>()}),
                false,
            ),
            (
                "ways a group carries, holding more filters than it writes",
                json!({"and": [branches(8), attributes(48)]}),
                false,
            ),
            (
                "a filter inside both bounds",
                json!({"and": [branches(4), attributes(20)]}),
                true,
            ),
        ];
        for (case, stated, written) in &rows {
            let actual = document(stated, None, None);
            assert_eq!(
                actual.is_some(),
                *written,
                "case {case:?}: a group is written: {written}, got {actual:?}"
            );
        }
    }
}
