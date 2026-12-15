// SPDX-License-Identifier: CC0-1.0

//! The form a CAPPED LIST's refusal takes, over every list of this service that declares a
//! `@length` maximum, side by side in one test.
//!
//! A list member past that maximum is refused 400 `ValidationException` over one clause that
//! names the member by the path the request validator builds, states the bound it broke and
//! QUOTES THE REJECTED LIST in the object form this service renders a refused structure value
//! in:
//!
//! * the two transactional action lists quote their actions
//!   (`crate::transact_items_cap_refusal` drives that form over the shapes those actions come
//!   in);
//! * the PartiQL transaction's statement list quotes its statements
//!   (`crate::partiql_transaction_statement_cap` drives that form over the members a statement
//!   states).
//!
//! This suite is the one place those lists stand in the SAME test, over the same defect — one
//! element past a 100-element cap — beside the OTHER end of the same bound, where an empty
//! transactional list states the member and the bound with nothing of the request quoted. A
//! change that gave one of them a form of its own fails here instead of silently flipping a
//! message a client branches on.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message};
// The quoting form, and the statements it is driven over, are the sibling suite's to state
// ([`crate::partiql_transaction_statement_cap`] pins that form over the members a statement
// may carry), so this suite borrows them rather than keeping a second copy that could drift.
use crate::partiql_transaction_statement_cap::{
    coral_statement, quoted_cap_message, statement_text, statements,
};
// The transactional lists' own rendering is the other sibling's to state, over the shapes of
// the actions those lists carry.
use crate::transact_items_cap_refusal::expected_cap_message;

/// The cap all three lists declare (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#TransactGetItemList")`, `…#TransactWriteItemList` and
/// `ExecuteTransaction$TransactStatements` are each `@length{min:1,max:100}`).
const CAP: usize = 100;

/// The table the actions name — no table has to exist for a bound on the request's own shape.
const TABLE: &str = "CappedListForms";

/// `count` transactional read actions, each addressing a distinct key.
fn gets(count: usize) -> Vec<Value> {
    (0..count)
        .map(|which| {
            json!({"Get": {"TableName": TABLE, "Key": {"pk": {"S": format!("k{which}")}}}})
        })
        .collect()
}

/// `count` transactional write actions, each putting a distinct item.
fn puts(count: usize) -> Vec<Value> {
    (0..count)
        .map(|which| {
            json!({"Put": {"TableName": TABLE, "Item": {"pk": {"S": format!("k{which}")}}}})
        })
        .collect()
}

/// The statement list as the clause that quotes it renders it: one frame per statement, each
/// stating the two members the request left out as the unset fields they are.
fn quoted_statements(count: usize) -> String {
    let frames: Vec<String> = (0..count)
        .map(|which| coral_statement(&statement_text(which), None, None))
        .collect();
    quoted_cap_message(&frames)
}

#[tokio::test]
async fn every_capped_list_quotes_what_it_carried() {
    let router = emulator();

    // Each row: the case, the operation, the request one element past the cap, and the WHOLE
    // message it earns — the rejected list quoted at the validator's member path.
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a transactional read one past the cap",
            "TransactGetItems",
            json!({"TransactItems": gets(CAP + 1)}),
            expected_cap_message(&gets(CAP + 1)),
        ),
        (
            "a transactional write one past the same cap",
            "TransactWriteItems",
            json!({"TransactItems": puts(CAP + 1)}),
            expected_cap_message(&puts(CAP + 1)),
        ),
        (
            "a PartiQL transaction one past the same cap",
            "ExecuteTransaction",
            json!({"TransactStatements": statements(CAP + 1, &json!({}))}),
            quoted_statements(CAP + 1),
        ),
    ];

    for (case, operation, request, expected) in rows {
        let (status, body) = call(&router, operation, request).await;
        let (code, stated) = (error_code(&body), message(&body));
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?} ({operation}): expected 400 ValidationException, got {status} {code} \
             with {stated:?}"
        );
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected the message {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn the_other_end_of_the_same_bound_quotes_nothing_of_the_transactional_request() {
    let router = emulator();

    // Below the member's MINIMUM the transactional lists state the member as the API spells
    // it and the bound alone: the quoting rule above is the MAXIMUM's, so the two ends of one
    // bound stand side by side here too.
    for (case, operation) in [
        ("an empty transactional read", "TransactGetItems"),
        ("an empty transactional write", "TransactWriteItems"),
    ] {
        let (status, body) = call(&router, operation, json!({"TransactItems": []})).await;
        let (code, stated) = (error_code(&body), message(&body));
        assert_eq!(
            (status, code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} {code} with {stated:?}"
        );
        assert_eq!(
            stated,
            "1 validation error detected: Value at 'TransactItems' failed to satisfy \
             constraint: Member must have length greater than or equal to 1",
            "case {case:?}: expected the minimum's own clause, got {stated:?}"
        );
    }
}
