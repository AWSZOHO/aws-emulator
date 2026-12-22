// SPDX-License-Identifier: CC0-1.0

//! Where the SOURCE a PartiQL `FROM` clause names belongs, driven end to end over the wire.
//!
//! RULE under test: the source a `FROM` clause names is a SIMPLE PATH of the store — the
//! table a clause reads from and, for a read, one index of it — so a statement whose text
//! RUNS OUT where that path belongs spells no name at all and is refused
//! `400 ValidationException` with the fixed sentence
//! `Statement wasn't well formed, can't be processed: ` over the phrase a position needing a
//! name reports, `Expected identifier for simple path`. That the term NAME a table is this
//! dialect's own requirement and not the grammar's is why a term that IS there and is no name
//! is refused for the source it states rather than as a parse defect.
//!
//! The rows differ along what the rule generalises over: the VERB whose `FROM` clause states
//! the source (a read and a keyed delete), what the statement spells before the clause (a `*`,
//! one name, a name the item does not carry, several names), the case the clause word is
//! spelled in, and the whitespace the text ends with. The controls are the other side of the
//! same position: a source that IS there and is no name, and the same clauses with the source
//! they state nothing at, which are served. Which phrase every OTHER position reports is read
//! back by `partiql_statement_stops_mid_clause` and `partiql_unclosed_constructs`, which own
//! that half.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, ok};
use crate::probe::{probe_table, refusal, statement_parse_failure};

/// The table every statement below addresses, named in lower case so a statement can address
/// it unquoted as well as quoted.
const TABLE: &str = "fromsourceterm";

/// The phrase a position needing a NAME reports, the text having spelled none there.
const EXPECTED_IDENTIFIER: &str = "Expected identifier for simple path";

/// The sentence a source that IS there and names no table of this store earns.
const UNEXPECTED_FROM_SOURCE: &str = "Unexpected from source";

/// The emulator holding that table with one item in it, so the controls can be served.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    probe_table(&router, TABLE).await;
    ok(
        &router,
        "PutItem",
        json!({
            "TableName": TABLE,
            "Item": {"pk": {"S": "seed"}, "note": {"S": "kept"}},
        }),
    )
    .await;
    router
}

/// One statement that must be refused, over the status and wire code every refusal of this
/// surface carries ([`refusal`]).
async fn refused(router: &MultiServiceRouter, case: &str, statement: &str) -> String {
    refusal(
        router,
        case,
        "ExecuteStatement",
        json!({"Statement": statement}),
    )
    .await
}

#[tokio::test]
async fn a_from_clause_that_states_no_source_reports_the_name_it_awaited() {
    let router = seeded().await;

    for (case, statement) in [
        ("a read whose projection is a star", "SELECT * FROM".to_string()),
        (
            "a read naming one attribute in its projection",
            "SELECT note FROM".to_string(),
        ),
        (
            "a read naming an attribute the item does not carry",
            "SELECT nonsense FROM".to_string(),
        ),
        (
            "a read naming several attributes",
            "SELECT pk, note FROM".to_string(),
        ),
        ("a keyed delete", "DELETE FROM".to_string()),
        ("the clause word in lower case", "select * from".to_string()),
        (
            "the text ending in whitespace after the clause word",
            "SELECT * FROM   ".to_string(),
        ),
    ] {
        let answered = refused(&router, case, &statement).await;
        let expected = statement_parse_failure(EXPECTED_IDENTIFIER);
        assert_eq!(
            answered, expected,
            "case {case:?} ({statement:?}): expected {expected:?}, got {answered:?}"
        );
    }
}

#[tokio::test]
async fn a_source_that_is_there_and_is_no_name_is_refused_for_the_source_it_states() {
    let router = seeded().await;

    // The term IS there, so the statement parsed: what it is told is that the source it states
    // names no table, which is the sentence a stated source earns — not the phrase the position
    // reports when the text spells nothing at it at all.
    for (case, statement) in [
        (
            "a single-quoted table name in a read",
            format!("SELECT * FROM '{TABLE}'"),
        ),
        (
            "a single-quoted table name in a keyed delete",
            format!("DELETE FROM '{TABLE}' WHERE pk = 'seed'"),
        ),
        (
            "a numeric literal where the source belongs",
            "SELECT * FROM 7".to_string(),
        ),
    ] {
        let answered = refused(&router, case, &statement).await;
        assert_eq!(
            answered, UNEXPECTED_FROM_SOURCE,
            "case {case:?} ({statement:?}): expected {UNEXPECTED_FROM_SOURCE:?}, got {answered:?}"
        );
    }
}

#[tokio::test]
async fn the_same_clauses_naming_a_source_are_served() {
    let router = seeded().await;

    // The refusals above are the position the text stopped at and not the shape of the
    // statement: each clause, with the source it states nothing at, is served.
    for (case, statement) in [
        (
            "the read its clause names a table in",
            format!("SELECT * FROM \"{TABLE}\" WHERE pk = 'seed'"),
        ),
        (
            "the read naming an attribute in its projection",
            format!("SELECT note FROM \"{TABLE}\" WHERE pk = 'seed'"),
        ),
        (
            "the read naming several attributes",
            format!("SELECT pk, note FROM \"{TABLE}\" WHERE pk = 'seed'"),
        ),
        (
            "the delete its clause names a table in",
            format!("DELETE FROM \"{TABLE}\" WHERE pk = 'seed'"),
        ),
    ] {
        let (status, answered) =
            call(&router, "ExecuteStatement", json!({"Statement": &statement})).await;
        assert_eq!(
            status, 200,
            "case {case:?} ({statement:?}): expected the completed statement to be served, got \
             {status} with {answered}"
        );
    }
}
