// SPDX-License-Identifier: CC0-1.0

//! The FILTER OBJECT every `$util.transform` helper is handed, as this service reads it.
//!
//! One language, stated as an object: one entry per attribute, whose value names the operators
//! that attribute is compared under, with `and`, `or` and `not` grouping entries — the language
//! the AppSync transformation helpers take, whichever document they then write it into.
//!
//! This is the READING of it; what each helper WRITES from that reading is its own
//! ([`super::subscription_filter`], [`super::query_dsl`]), so the helpers of the family cannot
//! read one filter two ways. The DynamoDB members of the family write their documents through
//! the one walk that MINTS expression placeholders
//! (`crate::service::graphql_api::dynamodb::helpers::expressions`), which is the same language
//! read against the request object that carries it.
//!
//! Nothing here reads or writes any state: reading a filter is a pure transformation of the
//! value the call was made with. The walk is bounded by the depth a filter may nest
//! ([`MAX_FILTER_DEPTH`]), because the object is caller-supplied.

use ::serde_json::Value as Json;

/// What a filter object states, as a tree.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Predicate {
    /// One comparison of one attribute.
    Compared(Comparison),
    /// Every predicate of the group has to hold, which is what an object's own entries and an
    /// `and` group state.
    All(Vec<Predicate>),
    /// Any predicate of the group may hold, which is what an `or` group states.
    Any(Vec<Predicate>),
    /// The predicate must NOT hold, which is what a `not` group states.
    Not(Box<Predicate>),
}

/// ONE comparison the language states: the attribute it is about, the operator it compares
/// under and the operand it compares with.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Comparison {
    pub attribute: String,
    pub operator: String,
    pub operand: Json,
}

/// The predicate `stated` states, or `None` for a value that states no filter at all: one that
/// is no object, one comparing nothing, an entry naming no comparison, a group that is no list
/// of filters, one nested past [`MAX_FILTER_DEPTH`], and one stating more comparisons than
/// [`MAX_FILTER_COMPARISONS`].
pub(super) fn read(stated: &Json) -> Option<Predicate> {
    let mut left = MAX_FILTER_COMPARISONS;
    read_to_depth(stated, 0, &mut left)
}

/// See [`read`]. `left` is how many comparisons the walk may still read, spent as each is read
/// and checked BEFORE it is built, so a filter stating more than a reading may hold costs the
/// host no more than the bound however large the caller's value is.
fn read_to_depth(stated: &Json, depth: usize, left: &mut usize) -> Option<Predicate> {
    if depth > MAX_FILTER_DEPTH {
        return None;
    }
    let members = stated.as_object().filter(|members| !members.is_empty())?;
    let mut stated_predicates = Vec::with_capacity(members.len());
    for (name, member) in members {
        let entry = match name.as_str() {
            AND_GROUP => Predicate::All(grouped(member, depth, left)?),
            OR_GROUP => Predicate::Any(grouped(member, depth, left)?),
            NOT_GROUP => Predicate::Not(Box::new(read_to_depth(
                member,
                depth.saturating_add(1),
                left,
            )?)),
            attribute => Predicate::All(compared(attribute, member, left)?),
        };
        stated_predicates.push(flattened(entry));
    }
    Some(flattened(Predicate::All(stated_predicates)))
}

/// The predicates one GROUP lists, each read as a filter of its own.
fn grouped(member: &Json, depth: usize, left: &mut usize) -> Option<Vec<Predicate>> {
    let listed = member.as_array().filter(|listed| !listed.is_empty())?;
    listed
        .iter()
        .map(|element| read_to_depth(element, depth.saturating_add(1), left))
        .collect()
}

/// Every comparison one entry states about one attribute: the operators its value names, each
/// over the operand it carries, and never more of them together than the walk may still read.
fn compared(attribute: &str, member: &Json, left: &mut usize) -> Option<Vec<Predicate>> {
    let operators = member.as_object().filter(|stated| !stated.is_empty())?;
    let mut compared = Vec::with_capacity(operators.len());
    for (operator, operand) in operators {
        *left = left.checked_sub(1)?;
        compared.push(Predicate::Compared(Comparison {
            attribute: attribute.to_string(),
            operator: operator.clone(),
            operand: operand.clone(),
        }));
    }
    Some(compared)
}

/// A group of ONE predicate read as that predicate: an object stating one entry, and an entry
/// naming one operator, state exactly what that one comparison states, so the document a helper
/// writes carries no grouping the filter did not state.
fn flattened(predicate: Predicate) -> Predicate {
    match predicate {
        Predicate::All(mut parts) | Predicate::Any(mut parts) if parts.len() == 1 => {
            match parts.pop() {
                Some(one) => flattened(one),
                None => Predicate::All(Vec::new()),
            }
        }
        other => other,
    }
}

/// How deeply the groups of one filter may nest, so a filter object built in a loop cannot take
/// the host's stack: the depth the sibling walk of this same language reads a condition to
/// (`crate::service::graphql_api::dynamodb::helpers::expressions`), a bound of this emulator's
/// own as every other ceiling an evaluation is held to.
const MAX_FILTER_DEPTH: usize = 16;

/// And how many COMPARISONS one filter may state between all of its entries and groups, for the
/// same reason: what a helper of this family writes from a filter costs one clause per
/// comparison — multiplied, for the group of filter objects, by the ways the filter can hold
/// (`super::subscription_filter`) — so the count the writing is driven by is bounded here, where
/// the filter is read, rather than by how much the caller's value holds.
const MAX_FILTER_COMPARISONS: usize = 64;

/// The entries of a filter that GROUP other filters rather than comparing an attribute.
const AND_GROUP: &str = "and";
/// See [`AND_GROUP`].
const OR_GROUP: &str = "or";
/// See [`AND_GROUP`].
const NOT_GROUP: &str = "not";

#[cfg(test)]
mod tests {
    use ::serde_json::json;

    use super::*;

    /// One comparison, as a predicate.
    fn compared_as(attribute: &str, operator: &str, operand: Json) -> Predicate {
        Predicate::Compared(Comparison {
            attribute: attribute.to_string(),
            operator: operator.to_string(),
            operand,
        })
    }

    /// The reading answers the tree the filter states, and nothing for a value stating no
    /// filter.
    #[test]
    fn a_filter_object_is_read_as_the_tree_it_states() {
        /// One row: the filter as a caller states it, and the predicate it states.
        struct Row {
            case: &'static str,
            stated: Json,
            expected: Option<Predicate>,
        }
        // The rows differ along what the language generalises over: how many attributes one
        // object names, how many operators one attribute names, which GROUP joins them, how
        // deeply the groups nest, and the forms that state no filter at all.
        let rows: Vec<Row> = vec![
            Row {
                case: "one attribute compared under one operator",
                stated: json!({"title": {"eq": "lost"}}),
                expected: Some(compared_as("title", "eq", json!("lost"))),
            },
            Row {
                case: "two attributes, which every one of has to hold",
                stated: json!({"title": {"eq": "lost"}, "votes": {"gt": 3}}),
                expected: Some(Predicate::All(vec![
                    compared_as("title", "eq", json!("lost")),
                    compared_as("votes", "gt", json!(3)),
                ])),
            },
            Row {
                case: "one attribute compared under two operators",
                stated: json!({"votes": {"gt": 3, "lt": 9}}),
                expected: Some(Predicate::All(vec![
                    compared_as("votes", "gt", json!(3)),
                    compared_as("votes", "lt", json!(9)),
                ])),
            },
            Row {
                case: "two attributes each compared under two operators, which is a group per \
                       attribute",
                stated: json!({
                    "votes": {"ne": 23, "between": [11, 47]},
                    "title": {"eq": "a", "wildcard": "a*"},
                }),
                expected: Some(Predicate::All(vec![
                    Predicate::All(vec![
                        compared_as("votes", "ne", json!(23)),
                        compared_as("votes", "between", json!([11, 47])),
                    ]),
                    Predicate::All(vec![
                        compared_as("title", "eq", json!("a")),
                        compared_as("title", "wildcard", json!("a*")),
                    ]),
                ])),
            },
            Row {
                case: "an or group of two filters",
                stated: json!({"or": [{"title": {"eq": "a"}}, {"title": {"eq": "b"}}]}),
                expected: Some(Predicate::Any(vec![
                    compared_as("title", "eq", json!("a")),
                    compared_as("title", "eq", json!("b")),
                ])),
            },
            Row {
                case: "a not group over one filter",
                stated: json!({"not": {"title": {"eq": "a"}}}),
                expected: Some(Predicate::Not(Box::new(compared_as(
                    "title",
                    "eq",
                    json!("a"),
                )))),
            },
            Row {
                case: "an and group holding an or group, which nests one level further",
                stated: json!({
                    "and": [
                        {"votes": {"ge": 1}},
                        {"or": [{"title": {"eq": "a"}}, {"author": {"beginsWith": "b"}}]},
                    ]
                }),
                expected: Some(Predicate::All(vec![
                    compared_as("votes", "ge", json!(1)),
                    Predicate::Any(vec![
                        compared_as("title", "eq", json!("a")),
                        compared_as("author", "beginsWith", json!("b")),
                    ]),
                ])),
            },
            Row {
                case: "a value that is no object",
                stated: json!("every record"),
                expected: None,
            },
            Row {
                case: "an object comparing nothing at all",
                stated: json!({}),
                expected: None,
            },
            Row {
                case: "an attribute naming no operator",
                stated: json!({"title": "lost"}),
                expected: None,
            },
            Row {
                case: "a group that is no list of filters",
                stated: json!({"or": {"title": {"eq": "a"}}}),
                expected: None,
            },
            Row {
                case: "a group holding nothing",
                stated: json!({"and": []}),
                expected: None,
            },
        ];
        for row in &rows {
            let actual = read(&row.stated);
            assert_eq!(
                actual, row.expected,
                "case {:?}: expected {:?}, got {actual:?}",
                row.case, row.expected
            );
        }
    }

    /// A filter nested past the bound states no filter at all, however it is built.
    #[test]
    fn a_filter_nested_past_the_bound_states_no_filter() {
        let mut stated = json!({"title": {"eq": "lost"}});
        for _ in 0..=MAX_FILTER_DEPTH {
            stated = json!({"and": [stated]});
        }
        let actual = read(&stated);
        assert!(
            actual.is_none(),
            "a filter nested past {MAX_FILTER_DEPTH} states no filter, got {actual:?}"
        );
    }

    /// A filter stating more comparisons than a reading may hold states no filter either, and
    /// one stating exactly as many is read.
    #[test]
    fn a_filter_stating_more_comparisons_than_the_bound_states_no_filter() {
        let stating = |count: usize| {
            let mut members = ::serde_json::Map::new();
            for index in 0..count {
                members.insert(format!("attribute{index}"), json!({"eq": index}));
            }
            Json::Object(members)
        };
        for (case, count, reads) in [
            ("as many comparisons as a reading holds", MAX_FILTER_COMPARISONS, true),
            (
                "one comparison past it",
                MAX_FILTER_COMPARISONS.saturating_add(1),
                false,
            ),
            (
                "far past it",
                MAX_FILTER_COMPARISONS.saturating_mul(16),
                false,
            ),
        ] {
            let actual = read(&stating(count));
            assert_eq!(
                actual.is_some(),
                reads,
                "case {case:?}: a filter of {count} comparisons is read: {reads}, got \
                 {actual:?}"
            );
        }
    }
}
