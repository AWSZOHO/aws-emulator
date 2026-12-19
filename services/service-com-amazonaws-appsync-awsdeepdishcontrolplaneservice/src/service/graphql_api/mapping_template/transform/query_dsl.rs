// SPDX-License-Identifier: CC0-1.0

//! What `$util.transform.toElasticsearchQueryDSL` / `toOpenSearchQueryDSL` write: the QUERY DSL
//! document a filter object comes to, which a resolver puts in the `query` of the search it
//! sends to an OpenSearch (Elasticsearch) data source.
//!
//! The document is the compound `bool` query of that DSL: the entries of a filter object are
//! the clauses of one `bool` query under `must`, and the comparisons one entry states about one
//! attribute are the clauses of a `bool` query of its own, so a filter comparing two attributes
//! under two operators each writes a group per attribute. A comparison is written as the query
//! that asks it ([`clause`]) — on its own where it is positive, and under a `bool` of its own
//! where it is NEGATED, which is how a clause says what must not match; a group stating ONE
//! comparison therefore states just that query. A group of the filter language is the same
//! `bool` query: `and` joins under `must`, `or` under `should` and `not` under `must_not`.
//!
//! WHICH query one comparison asks is this module's one table ([`clause`]): the comparisons of
//! the filter language, each written as the DSL query that asks it — an exact match of a value,
//! a range, a match of text, a prefix match, a membership, a pattern or an existence question.
//!
//! Nothing here reads or writes any state: it is a pure transformation of the value the call was
//! made with.

use ::serde_json::{Map as JsonMap, Value as Json};

use super::filter_object::{self, Comparison, Predicate};

/// The query DSL document `stated` comes to, or `None` where the call states nothing a query can
/// be written from — a value that is no filter, and a comparison under an operator this DSL
/// asks nothing by.
pub(super) fn document(stated: &Json) -> Option<Json> {
    written(&filter_object::read(stated)?)
}

/// The query one predicate comes to.
///
/// A group of several predicates is the `bool` query joining them, each member written the same
/// way; a group of one is what that one states, so no grouping the filter did not state is
/// written; and one comparison is the query that asks it — on its own where the comparison is
/// positive, and under a `bool` of its own where it is NEGATED, which is how a clause says what
/// must not match.
fn written(predicate: &Predicate) -> Option<Json> {
    match predicate {
        Predicate::Compared(comparison) => match clause(comparison)? {
            (MUST, query) => Some(query),
            (occurrence, query) => Some(boolean(occurrence, query)),
        },
        Predicate::All(parts) => compound(MUST, parts),
        Predicate::Any(parts) => compound(SHOULD, parts),
        Predicate::Not(inner) => Some(boolean(MUST_NOT, written(inner)?)),
    }
}

/// The `bool` query a GROUP comes to: every part of it under the occurrence the group joins its
/// parts by. A group of ONE part states what that part states.
fn compound(occurrence: &'static str, parts: &[Predicate]) -> Option<Json> {
    if let [one] = parts {
        return written(one);
    }
    let held: Option<Vec<Json>> = parts.iter().map(written).collect();
    Some(boolean(occurrence, Json::Array(held?)))
}

/// One `bool` query: the queries it holds, under the occurrence they are held by.
fn boolean(occurrence: &str, held: Json) -> Json {
    let mut clauses = JsonMap::new();
    clauses.insert(occurrence.to_string(), held);
    let mut query = JsonMap::new();
    query.insert(BOOL_QUERY.to_string(), Json::Object(clauses));
    Json::Object(query)
}

/// The occurrence ONE comparison is asked under and the query that asks it: `must` where the
/// comparison is positive and `must_not` where it is negated.
///
/// The table is the comparisons of the filter language written as the DSL queries that ask them:
/// an EXACT comparison is a `match` — of the attribute's `keyword` subfield where the value
/// compared is text, which is where an exact value of a text attribute is held — a membership is
/// the `terms` of a list, the orderings and the range are `range`, containment and a phrase are
/// the `match` family, a prefix is `match_phrase_prefix`, a pattern is `wildcard` or `regexp`,
/// and an existence question is `exists`.
///
/// An operator the table names none of is nothing this DSL asks, so the whole transformation
/// states no query rather than a query that asks something else.
fn clause(comparison: &Comparison) -> Option<(&'static str, Json)> {
    let field = comparison.attribute.as_str();
    let value = &comparison.operand;
    Some(match comparison.operator.as_str() {
        "eq" => (MUST, exact(field, value)),
        "ne" => (MUST_NOT, exact(field, value)),
        "gt" => (MUST, range(field, &[("gt", value)])),
        "ge" | "gte" => (MUST, range(field, &[("gte", value)])),
        "lt" => (MUST, range(field, &[("lt", value)])),
        "le" | "lte" => (MUST, range(field, &[("lte", value)])),
        // A range is stated as its two ends, which the DSL asks as one `range` query holding
        // both bounds.
        "between" | "range" => match value.as_array().map(Vec::as_slice) {
            Some([low, high]) => (MUST, range(field, &[("gte", low), ("lte", high)])),
            _ => return None,
        },
        "contains" | "match" => (MUST, named(MATCH_QUERY, field, value.clone())),
        "notContains" => (MUST_NOT, named(MATCH_QUERY, field, value.clone())),
        "matchPhrase" => (MUST, named(MATCH_PHRASE_QUERY, field, value.clone())),
        "beginsWith" | "matchPhrasePrefix" => (
            MUST,
            named(MATCH_PHRASE_PREFIX_QUERY, field, value.clone()),
        ),
        "wildcard" => (MUST, named(WILDCARD_QUERY, field, value.clone())),
        "regexp" => (MUST, named(REGEXP_QUERY, field, value.clone())),
        // A membership lists the values the attribute may hold, which the DSL asks as `terms`.
        "in" | "containsAny" => (MUST, terms(field, value.as_array()?)),
        "notIn" => (MUST_NOT, terms(field, value.as_array()?)),
        // An existence question carries a FLAG rather than an operand: whether the document is
        // to carry the attribute at all.
        "exists" | "attributeExists" => match value.as_bool()? {
            true => (MUST, exists(field)),
            false => (MUST_NOT, exists(field)),
        },
        _ => return None,
    })
}

/// The query an EXACT comparison asks: a `match` of the value, against the attribute's `keyword`
/// subfield where that value is text — the subfield an exact value of a text attribute is held
/// in — and against the attribute itself for every other kind of value.
fn exact(field: &str, value: &Json) -> Json {
    match value.is_string() {
        true => named(MATCH_QUERY, &format!("{field}{KEYWORD_SUBFIELD}"), value.clone()),
        false => named(MATCH_QUERY, field, value.clone()),
    }
}

/// The `terms` query: the attribute holds one of these values.
fn terms(field: &str, values: &[Json]) -> Json {
    named(TERMS_QUERY, field, Json::Array(values.to_vec()))
}

/// The `range` query: the attribute's value against the bounds this comparison states.
fn range(field: &str, bounds: &[(&str, &Json)]) -> Json {
    let mut stated = JsonMap::new();
    for (bound, value) in bounds {
        stated.insert((*bound).to_string(), (*value).clone());
    }
    named(RANGE_QUERY, field, Json::Object(stated))
}

/// The `exists` query, which names the attribute under `field` rather than carrying a value.
fn exists(field: &str) -> Json {
    let mut asked = JsonMap::new();
    asked.insert(FIELD_MEMBER.to_string(), Json::String(field.to_string()));
    let mut query = JsonMap::new();
    query.insert(EXISTS_QUERY.to_string(), Json::Object(asked));
    Json::Object(query)
}

/// One query of the DSL that is written as `{<query>: {<attribute>: <asked>}}`, which is the
/// form of every query of the term, range, match and pattern families.
fn named(query: &str, field: &str, asked: Json) -> Json {
    let mut about = JsonMap::new();
    about.insert(field.to_string(), asked);
    let mut written = JsonMap::new();
    written.insert(query.to_string(), Json::Object(about));
    Json::Object(written)
}

/// The compound query every group and every comparison is written into, and the occurrences its
/// clauses are held by.
const BOOL_QUERY: &str = "bool";
/// See [`BOOL_QUERY`].
const MUST: &str = "must";
/// See [`BOOL_QUERY`].
const MUST_NOT: &str = "must_not";
/// See [`BOOL_QUERY`].
const SHOULD: &str = "should";

/// The queries one comparison is asked by ([`clause`] names which asks which).
const TERMS_QUERY: &str = "terms";
/// See [`TERMS_QUERY`].
const RANGE_QUERY: &str = "range";
/// See [`TERMS_QUERY`].
const MATCH_QUERY: &str = "match";
/// See [`TERMS_QUERY`].
const MATCH_PHRASE_QUERY: &str = "match_phrase";
/// See [`TERMS_QUERY`].
const MATCH_PHRASE_PREFIX_QUERY: &str = "match_phrase_prefix";
/// See [`TERMS_QUERY`].
const WILDCARD_QUERY: &str = "wildcard";
/// See [`TERMS_QUERY`].
const REGEXP_QUERY: &str = "regexp";
/// See [`TERMS_QUERY`].
const EXISTS_QUERY: &str = "exists";
/// The member an `exists` query names its attribute under.
const FIELD_MEMBER: &str = "field";
/// The subfield an exact value of a TEXT attribute is held in, which an exact comparison of text
/// is asked of ([`exact`]).
const KEYWORD_SUBFIELD: &str = ".keyword";

#[cfg(test)]
mod tests {
    use ::serde_json::json;

    use super::*;

    /// The document is the `bool` query the filter states, one clause per comparison.
    #[test]
    fn a_filter_object_is_written_as_the_bool_query_it_states() {
        /// One row: the filter a caller states, and the query DSL document it comes to.
        struct Row {
            case: &'static str,
            stated: Json,
            expected: Option<Json>,
        }
        // The rows differ along what the rule generalises over: the OPERATOR the comparison
        // names (an equality, a difference, each ordering, a range, containment, a prefix, a
        // membership, an existence question, a pattern), the kind of value it carries (text, a
        // number, a list, a flag), the GROUP that joins comparisons, and the inputs no query can
        // be written from.
        let rows: Vec<Row> = vec![
            Row {
                case: "one equality of text on its own, which is asked of the keyword subfield",
                stated: json!({"title": {"eq": "lost"}}),
                expected: Some(json!({"match": {"title.keyword": "lost"}})),
            },
            Row {
                case: "an equality of a NUMBER, which is asked of the attribute itself",
                stated: json!({"votes": {"eq": 3}}),
                expected: Some(json!({"match": {"votes": 3}})),
            },
            Row {
                case: "a difference, which asks the same match under must_not",
                stated: json!({"votes": {"ne": 3}}),
                expected: Some(json!({"bool": {"must_not": {"match": {"votes": 3}}}})),
            },
            Row {
                case: "an ordering the published form did not cite",
                stated: json!({"votes": {"ge": 3}}),
                expected: Some(json!({"range": {"votes": {"gte": 3}}})),
            },
            Row {
                case: "the other ordering",
                stated: json!({"votes": {"lt": 3}}),
                expected: Some(json!({"range": {"votes": {"lt": 3}}})),
            },
            Row {
                case: "a range, whose two ends are the bounds of one range query",
                stated: json!({"votes": {"between": [1, 9]}}),
                expected: Some(json!({"range": {"votes": {"gte": 1, "lte": 9}}})),
            },
            Row {
                case: "containment, which asks a match",
                stated: json!({"body": {"contains": "sunken"}}),
                expected: Some(json!({"match": {"body": "sunken"}})),
            },
            Row {
                case: "its negation, which asks the same match under must_not",
                stated: json!({"body": {"notContains": "sunken"}}),
                expected: Some(json!({"bool": {"must_not": {"match": {"body": "sunken"}}}})),
            },
            Row {
                case: "a prefix, which asks a phrase-prefix match",
                stated: json!({"author": {"beginsWith": "a"}}),
                expected: Some(json!({"match_phrase_prefix": {"author": "a"}})),
            },
            Row {
                case: "a membership, which asks the terms of a list",
                stated: json!({"grade": {"in": ["HIGH", "LOW"]}}),
                expected: Some(json!({"terms": {"grade": ["HIGH", "LOW"]}})),
            },
            Row {
                case: "an existence question, which names the attribute rather than a value",
                stated: json!({"author": {"exists": true}}),
                expected: Some(json!({"exists": {"field": "author"}})),
            },
            Row {
                case: "the same question asked the other way",
                stated: json!({"author": {"exists": false}}),
                expected: Some(json!({"bool": {"must_not": {"exists": {"field": "author"}}}})),
            },
            Row {
                case: "two attributes each compared under two operators, which is a group per \
                       attribute whose own clauses stand on their own",
                stated: json!({
                    "votes": {"ne": 23, "between": [11, 47]},
                    "title": {"eq": "a", "wildcard": "a*"},
                }),
                expected: Some(json!({"bool": {"must": [
                    {"bool": {"must": [
                        {"bool": {"must_not": {"match": {"votes": 23}}}},
                        {"range": {"votes": {"gte": 11, "lte": 47}}},
                    ]}},
                    {"bool": {"must": [
                        {"match": {"title.keyword": "a"}},
                        {"wildcard": {"title": "a*"}},
                    ]}},
                ]}})),
            },
            Row {
                case: "an or group, whose branches may hold instead of each other",
                stated: json!({"or": [{"title": {"eq": "a"}}, {"title": {"eq": "b"}}]}),
                expected: Some(json!({"bool": {"should": [
                    {"match": {"title.keyword": "a"}},
                    {"match": {"title.keyword": "b"}},
                ]}})),
            },
            Row {
                case: "a negated group, which holds its query under must_not",
                stated: json!({"not": {"title": {"eq": "a"}}}),
                expected: Some(json!({"bool": {"must_not":
                    {"match": {"title.keyword": "a"}},
                }})),
            },
            Row {
                case: "an operator this DSL asks nothing by",
                stated: json!({"title": {"bogusOperator": "a"}}),
                expected: None,
            },
            Row {
                case: "a range stated as something other than its two ends",
                stated: json!({"votes": {"between": 3}}),
                expected: None,
            },
            Row {
                case: "a value that states no filter at all",
                stated: json!("every record"),
                expected: None,
            },
        ];
        for row in &rows {
            let actual = document(&row.stated);
            assert_eq!(
                actual, row.expected,
                "case {:?}: expected {:?}, got {actual:?}",
                row.case, row.expected
            );
        }
    }

    /// Two attributes compared under one operator each: the comparisons are the two clauses of
    /// one compound query.
    #[test]
    fn two_comparisons_are_written_as_the_compound_query_of_their_two_clauses() {
        let case = "a difference and an equality over two attributes";
        let stated = json!({"upvotes": {"ne": 15}, "title": {"eq": "hihihi"}});
        let actual = document(&stated).unwrap_or(Json::Null);
        let clauses = actual
            .pointer("/bool/must")
            .and_then(Json::as_array)
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            clauses.len(),
            2,
            "case {case:?}: expected one clause per comparison, got {actual}"
        );
        // The clauses are the comparisons of the filter; which of them is written first is the
        // order the filter object holds its own members in.
        for expected in [
            json!({"bool": {"must_not": {"match": {"upvotes": 15}}}}),
            json!({"match": {"title.keyword": "hihihi"}}),
        ] {
            assert!(
                clauses.contains(&expected),
                "case {case:?}: expected the clause {expected}, got {actual}"
            );
        }
    }
}
