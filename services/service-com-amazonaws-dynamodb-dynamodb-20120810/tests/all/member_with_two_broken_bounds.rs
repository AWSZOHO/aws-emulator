// SPDX-License-Identifier: CC0-1.0

//! What a refusal COUNTS: violated MEMBERS, not broken bounds.
//!
//! The rule under test: **a request member whose value breaks several of the bounds its
//! shape declares is reported by ONE clause — the first bound the validating walk found
//! broken — and the `<N> validation error(s) detected: ` envelope counts the members a
//! request got wrong, so a value outside both the length bound and the pattern of one member
//! is `1 validation error detected: ` and two wrong members are `2`.**
//!
//! The member that names a secondary index carries both kinds of bound at once
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#IndexName")` gives
//! `@length` 3..255 and `@pattern` `^[a-zA-Z0-9_.-]+$`), which is why the rows below drive
//! it: a value of the wrong size spelled with a character the expression excludes breaks
//! both at once. It is the member a read ADDRESSES an index by that is under test here; the
//! same name DECLARING an index, nested under a create's index list, is held to the whole
//! form instead and states every rule of it (`crate::index_name_form_clauses`).
//!
//! The rows differ along what the rule generalises over: WHICH bounds the value breaks (the
//! floor with the expression, the ceiling with the expression, each alone), the SIZE of the
//! value (under the floor, inside the bound, past the ceiling), the operation reading the
//! member, and how many members of one request are wrong. A value the bounds ADMIT is the
//! control: it earns no clause at all, and the request is answered by what resolving it
//! finds instead.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message};

/// The `@length` floor and ceiling the model declares on the shape a secondary index is
/// named by, and the expression its characters must satisfy
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#IndexName")`).
const MIN_INDEX_NAME_LENGTH: usize = 3;
const MAX_INDEX_NAME_LENGTH: usize = 255;
const INDEX_NAME_PATTERN: &str = "[a-zA-Z0-9_.-]+";

/// The clause the floor earns, as the paged reads state a clause about that member: the
/// member by its wire spelling, with no value echoed.
fn below_the_floor() -> String {
    format!(
        "Value at 'IndexName' failed to satisfy constraint: Member must have length greater \
         than or equal to {MIN_INDEX_NAME_LENGTH}"
    )
}

/// The clause the ceiling earns, stated the same way.
fn past_the_ceiling() -> String {
    format!(
        "Value at 'IndexName' failed to satisfy constraint: Member must have length less than \
         or equal to {MAX_INDEX_NAME_LENGTH}"
    )
}

/// The clause the expression earns for `name`, which the request validator states in its own
/// form — the lowerCamel path with the rejected value echoed.
fn outside_the_pattern(name: &str) -> String {
    format!(
        "Value '{name}' at 'indexName' failed to satisfy constraint: Member must satisfy \
         regular expression pattern: {INDEX_NAME_PATTERN}"
    )
}

/// The envelope over `clauses`, counting them as AWS counts them.
fn envelope(clauses: &[String]) -> String {
    match clauses {
        [one] => format!("1 validation error detected: {one}"),
        many => format!(
            "{} validation errors detected: {}",
            many.len(),
            many.join("; ")
        ),
    }
}

/// A `Query` narrowed to `index`, with the key condition the operation requires.
fn query(index: &str) -> Value {
    json!({"TableName": "Music", "IndexName": index,
           "KeyConditionExpression": "Artist = :a",
           "ExpressionAttributeValues": {":a": {"S": "Acme"}}})
}

/// A `Scan` of the same index.
fn scan(index: &str) -> Value {
    json!({"TableName": "Music", "IndexName": index})
}

#[tokio::test]
async fn a_member_breaking_two_bounds_is_reported_by_one_clause() {
    let router = emulator();

    // `<name>!` is a value the expression excludes whatever its length; the lengths below
    // put it under the floor, inside the bound and past the ceiling in turn.
    let under_the_floor = "a;".to_string();
    let inside_the_bound = "bad name!".to_string();
    let past_the_bound = format!("{}!", "n".repeat(MAX_INDEX_NAME_LENGTH));
    let at_the_floor = "ab.".to_string();

    // (case, operation, request, the clauses the refusal states in order).
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "a keyed read's index name under the floor and outside the expression",
            "Query",
            query(&under_the_floor),
            vec![below_the_floor()],
        ),
        (
            "a table walk's index name under the floor and outside the expression",
            "Scan",
            scan(&under_the_floor),
            vec![below_the_floor()],
        ),
        (
            "an index name one past the ceiling and outside the expression",
            "Query",
            query(&past_the_bound),
            vec![past_the_ceiling()],
        ),
        (
            "an index name the floor turns down whose characters the expression admits",
            "Query",
            query("ab"),
            vec![below_the_floor()],
        ),
        (
            "an index name inside the bound whose characters the expression excludes",
            "Query",
            query(&inside_the_bound),
            vec![outside_the_pattern(&inside_the_bound)],
        ),
        (
            // TWO wrong members: the index name is still one clause, and the page size
            // below its own minimum is the second, so the envelope counts two.
            "an index name breaking both its bounds beside a page size below its minimum",
            "Query",
            {
                let mut request = query(&under_the_floor);
                request["Limit"] = json!(0);
                request
            },
            vec![
                below_the_floor(),
                "Value at 'Limit' failed to satisfy constraint: Member must have value greater \
                 than or equal to 1"
                    .to_string(),
            ],
        ),
    ];

    for (case, operation, request, clauses) in rows {
        let (status, answered) = call(&router, operation, request.clone()).await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?} ({operation}): expected 400 ValidationException, got {status} with \
             {answered}"
        );
        let stated = message(&answered);
        let expected = envelope(&clauses);
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected {expected:?}, got {stated:?}"
        );
    }

    // The control: a name AT the floor that the expression admits breaks no bound, so no
    // clause is stated about it — the request is answered by resolving the table it reads,
    // which this emulator holds none of.
    for (case, operation, request) in [
        (
            "a keyed read of an index name at the floor",
            "Query",
            query(&at_the_floor),
        ),
        (
            "a table walk of an index name at the floor",
            "Scan",
            scan(&at_the_floor),
        ),
    ] {
        let (status, answered) = call(&router, operation, request).await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?} ({operation}): expected the value to be admitted and the read to \
             resolve no table, got {status} with {answered}"
        );
    }
}
