// SPDX-License-Identifier: CC0-1.0

//! Which phrase a PartiQL statement that STOPS inside a clause it never finished earns, by
//! the kind of thing the position it stopped at required.
//!
//! RULE, in one sentence: where the text runs out at a position the grammar required a NAME,
//! a PATH or one PARTICULAR token at — a step into a document, a name an assignment states,
//! the `)` of a parenthesised predicate — the parser reports the path it was left looking for
//! (`Expected identifier for simple path`); where it runs out where any TERM of the language
//! would have done — a predicate, an operand, a value — it reports the term it has none of
//! (`Unexpected term`).
//!
//! The rows span what the rule generalises over: WHICH clause the text stops in, WHICH
//! statement kind carries it, and whether the position names something of the STORE (a table,
//! an index) or something of the ITEM (an attribute) — and each half is asserted against the
//! other, so what is read back is the distinction rather than one phrase for every statement
//! that stops. The `FROM` clause's own source is the one name position read back by
//! `partiql_from_source_is_a_term_position`, which owns it.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table every statement below addresses.
const TABLE: &str = "StoppedAtAName";

/// The fixed sentence a parse defect is stated with, over the parser's phrase for the
/// position the parse stopped at.
fn parse_failure(phrase: &str) -> String {
    format!("Statement wasn't well formed, can't be processed: {phrase}")
}

/// An emulator holding one active table with one item in it.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "the stopped-statement table", TABLE).await;
    ok(
        &router,
        "PutItem",
        json!({
            "TableName": TABLE,
            "Item": {"pk": {"S": "seed"}, "n": {"N": "1"}, "tags": {"L": [{"S": "one"}]}},
        }),
    )
    .await;
    router
}

/// Run one statement that must be refused and report the sentence it was refused with,
/// having checked the status and the code every PartiQL refusal carries.
async fn refused(router: &MultiServiceRouter, case: &str, statement: &str) -> String {
    let (status, answered) = call(router, "ExecuteStatement", json!({"Statement": statement})).await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "ValidationException"),
        "case {case:?} ({statement:?}): expected a 400 ValidationException, got {status} with \
         {answered}"
    );
    message(&answered)
}

#[tokio::test]
async fn a_statement_stopping_where_a_name_belongs_reports_the_path_it_awaited() {
    let router = seeded().await;
    let expected = parse_failure("Expected identifier for simple path");

    // The rows span the clause whose name is missing and the statement kind that carries it:
    // the source a read and a delete read from, the target a write names, and the attribute
    // a step into a document or an assignment names.
    let rows: Vec<(&str, String)> = vec![
        (
            "a write whose assignment states no attribute",
            format!("UPDATE \"{TABLE}\" SET"),
        ),
        (
            "a write whose removal states no attribute",
            format!("UPDATE \"{TABLE}\" REMOVE"),
        ),
        (
            "a predicate whose document step states no component",
            format!("SELECT * FROM \"{TABLE}\" WHERE tags."),
        ),
        (
            "a read whose source clause states nothing but a qualifier",
            "SELECT * FROM \"only\".".to_string(),
        ),
        (
            "a read whose parenthesised predicate is never closed",
            format!("SELECT * FROM \"{TABLE}\" WHERE (pk = 'seed'"),
        ),
        (
            "a read whose nested groups are never closed",
            format!("SELECT * FROM \"{TABLE}\" WHERE ((pk = 'seed' AND n = 1)"),
        ),
        (
            "a delete whose parenthesised predicate is never closed",
            format!("DELETE FROM \"{TABLE}\" WHERE (pk = 'seed'"),
        ),
        (
            "a step into a document whose index is never closed",
            format!("SELECT * FROM \"{TABLE}\" WHERE tags[0"),
        ),
        (
            "a tuple entry that stops after its name",
            format!("INSERT INTO \"{TABLE}\" VALUE {{'pk'"),
        ),
    ];

    for (case, statement) in rows {
        let stated = refused(&router, case, &statement).await;
        assert_eq!(
            stated, expected,
            "case {case:?} ({statement:?}): expected {expected:?}, got {stated:?}"
        );
    }
}

/// The CONTROL: a position that admitted any TERM of the language and ran out keeps the
/// term's own phrase, so the rows above are about the NAME the position required rather than
/// one phrase for every statement that stops.
#[tokio::test]
async fn a_statement_stopping_where_a_term_belongs_keeps_the_terms_own_phrase() {
    let router = seeded().await;
    let expected = parse_failure("Unexpected term");

    let rows: Vec<(&str, String)> = vec![
        (
            "a read whose predicate states nothing",
            format!("SELECT * FROM \"{TABLE}\" WHERE"),
        ),
        (
            "a delete whose predicate states nothing",
            format!("DELETE FROM \"{TABLE}\" WHERE"),
        ),
        (
            "a group opened with nothing inside it",
            format!("SELECT * FROM \"{TABLE}\" WHERE ("),
        ),
        (
            "an insert that stops after its target",
            format!("INSERT INTO \"{TABLE}\""),
        ),
    ];

    for (case, statement) in rows {
        let stated = refused(&router, case, &statement).await;
        assert_eq!(
            stated, expected,
            "case {case:?} ({statement:?}): expected {expected:?}, got {stated:?}"
        );
    }
}

/// The other CONTROL: each statement above, COMPLETED, is served — so a row is the defect
/// being reported rather than the surface refusing that shape of statement.
#[tokio::test]
async fn the_same_statements_completed_are_served() {
    let router = seeded().await;

    for (case, statement) in [
        (
            "a read whose source clause names the table",
            format!("SELECT * FROM \"{TABLE}\" WHERE pk = 'seed'"),
        ),
        (
            "a read whose document step names a component",
            format!("SELECT * FROM \"{TABLE}\" WHERE tags[0] = 'one'"),
        ),
        (
            "a read whose parenthesised predicate is closed",
            format!("SELECT * FROM \"{TABLE}\" WHERE (pk = 'seed')"),
        ),
        (
            "a read whose nested groups are closed",
            format!("SELECT * FROM \"{TABLE}\" WHERE ((pk = 'seed' AND n = 1))"),
        ),
        (
            "a write whose assignment names an attribute",
            format!("UPDATE \"{TABLE}\" SET n = 2 WHERE pk = 'seed'"),
        ),
    ] {
        let (status, answered) = call(
            &router,
            "ExecuteStatement",
            json!({"Statement": statement}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?} ({statement:?}): expected the completed statement to be served, got \
             {status} with {answered}"
        );
    }
}
