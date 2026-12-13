// SPDX-License-Identifier: CC0-1.0

//! The two forms a CAPPED LIST's refusal takes, side by side in one test.
//!
//! A list member past the `@length` maximum the model declares for it is refused 400
//! `ValidationException` over one clause naming that member and the bound it broke — and
//! whether that clause also QUOTES the rejected list is a property of the MEMBER, not of the
//! class of refusal:
//!
//! * the two transactional action lists state the member and the bound ALONE, with nothing of
//!   the request echoed (`crate::transact_items_cap_refusal` drives that form over the shapes
//!   those actions come in);
//! * the PartiQL transaction's statement list QUOTES the rejected list, in the object form
//!   this service renders a refused structure value in
//!   (`crate::partiql_transaction_statement_cap` drives that form over the members a statement
//!   states).
//!
//! This suite is the one place the two forms stand in the SAME test, over the same defect —
//! one element past a 100-element cap — so a change that gave one member the other's form
//! fails here instead of silently flipping a message a client branches on.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message};
// The quoting form, and the statements it is driven over, are the sibling suite's to state
// ([`crate::partiql_transaction_statement_cap`] pins that form over the members a statement
// may carry), so this suite borrows them rather than keeping a second copy that could drift.
use crate::partiql_transaction_statement_cap::{
    coral_statement, quoted_cap_message, statement_text, statements,
};
// The value-less form is the other sibling's to state, over the shapes of the actions those
// lists carry.
use crate::transact_items_cap_refusal::expected_cap_message;

/// The cap all three lists declare (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#TransactGetItemList")`, `…#TransactWriteItemList` and
/// `ExecuteTransaction$TransactStatements` are each `@length{min:1,max:100}`).
const CAP: usize = 100;

/// The table the actions name — no table has to exist for a bound on the request's own shape.
const TABLE: &str = "CappedListForms";

/// `count` transactional read actions, each addressing a distinct key.
fn gets(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|which| {
                json!({"Get": {"TableName": TABLE, "Key": {"pk": {"S": format!("k{which}")}}}})
            })
            .collect(),
    )
}

/// `count` transactional write actions, each putting a distinct item.
fn puts(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|which| {
                json!({"Put": {"TableName": TABLE, "Item": {"pk": {"S": format!("k{which}")}}}})
            })
            .collect(),
    )
}

/// The statement list as the clause that QUOTES it renders it: one frame per statement, each
/// stating the two members the request left out as the unset fields they are.
fn quoted_statements(count: usize) -> String {
    let frames: Vec<String> = (0..count)
        .map(|which| coral_statement(&statement_text(which), None, None))
        .collect();
    quoted_cap_message(&frames)
}

#[tokio::test]
async fn one_capped_list_quotes_what_it_carried_and_the_transactional_ones_do_not() {
    let router = emulator();

    // Each row: the case, the operation, the request one element past the cap, and the WHOLE
    // message it earns — the value-less form for the two transactional action lists and the
    // quoting form for the statement list.
    let rows: Vec<(&str, &str, Value, String)> = vec![
        (
            "a transactional read one past the cap",
            "TransactGetItems",
            json!({"TransactItems": gets(CAP + 1)}),
            expected_cap_message(),
        ),
        (
            "a transactional write one past the same cap",
            "TransactWriteItems",
            json!({"TransactItems": puts(CAP + 1)}),
            expected_cap_message(),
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
