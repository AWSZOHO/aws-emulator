// SPDX-License-Identifier: CC0-1.0

//! What a TRANSACTION whose `TransactItems` list is past the 100-action cap is refused
//! with, driven end to end.
//!
//! RULE under test: a list member past the `@length` MAXIMUM the model declares for it is
//! refused 400 `ValidationException` whose message is the framework's constraint envelope
//! over ONE clause that NAMES THE MEMBER and states the bound it broke, with NO value
//! echoed — `1 validation error detected: Value at 'TransactItems' failed to satisfy
//! constraint: Member must have length less than or equal to 100`. The whole sentence is
//! fixed text; its only variable parts are the member path and the bound, both taken from
//! the violated model constraint. Nothing of the submitted request reaches it: not an
//! action, not a table name, not a key, and nothing the emulator counted about the list
//! either — so one short sentence answers a 101-action list and a 150-action list alike,
//! and the response does not grow with the request.
//!
//! Both transaction operations declare that bound on the same member
//! (`smithy_query(query="operation", operation="TransactGetItems,TransactWriteItems")`:
//! `TransactItems` is `@required`, and `smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#TransactGetItemList")` and `TransactWriteItemList` are both
//! `@length{min:1,max:100}`), so both state the same member and the same bound. The EMPTY
//! case is the OTHER end of that bound and states the same form with the minimum
//! (`tests/all/collection_cap_constraint_reports.rs` pins both ends). The one capped list
//! whose recorded refusal DOES quote what the request carried is the PartiQL transaction's
//! statement list (`tests/all/partiql_transaction_statement_cap.rs`).
//!
//! The rows differ along what the rule generalises over: the operation (the transactional
//! read and the transactional write), the ACTION its elements state (`Get`, `Put`, `Delete`,
//! `Update`, `ConditionCheck`, and a list mixing two of them), how far past the bound the
//! list went (one past it and half again as many), how many tables the actions name, and what
//! the items carry (a bare key, attributes of several datatypes). The bound itself is driven
//! AT the bound, where the call is served, and one past it.
//!
//! Every call goes over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<Operation>`) through the same `MultiServiceRouter` the
//! emulator's front doors use.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, ok};
use crate::table_items::create_active_table;

/// The tables the rows address, each keyed on one string attribute.
const TABLE: &str = "TransactCap";

/// The second table, so a list naming two tables earns the same sentence.
const OTHER: &str = "TransactCapOther";

/// That key attribute.
const KEY: &str = "pk";

/// The cap both transactional lists declare.
const CAP: usize = 100;

/// The member path a refusal of those lists names, as the served operation states it.
const MEMBER_PATH: &str = "TransactItems";

/// The WHOLE message a `TransactItems` list past the cap earns, on either transaction
/// operation: the envelope over one clause naming that member and stating the bound it
/// broke.
///
/// It takes no list, because the clause states none: every list past this member's cap earns
/// this one sentence, whatever it carried and however much of it.
///
/// Shared with the sibling suites that drive the same refusal from their own tables, so the
/// wording is stated once.
pub fn expected_cap_message() -> String {
    format!(
        "1 validation error detected: Value at '{MEMBER_PATH}' failed to satisfy constraint: \
         Member must have length less than or equal to {CAP}"
    )
}

/// The key of element `index` of this row's table, as a `Key` map.
fn key(index: usize) -> Value {
    json!({KEY: {"S": format!("k{index}")}})
}

/// The table element `index` names: every third one addresses the second table, so a list
/// spanning two tables is refused by the same clause.
fn table_of(index: usize) -> &'static str {
    if index.is_multiple_of(3) {
        OTHER
    } else {
        TABLE
    }
}

/// An item carrying the key of `index` and one further attribute.
fn item(index: usize) -> Value {
    json!({
        KEY: {"S": format!("k{index}")},
        "tally": {"N": index.to_string()},
    })
}

/// An item carrying attributes of several datatypes — far more of a request than one short
/// sentence could ever carry, which is the point of the row.
fn wide_item(index: usize) -> Value {
    json!({
        KEY: {"S": format!("k{index}")},
        "note": {"S": format!("note {index}")},
        "tally": {"N": index.to_string()},
        "flag": {"BOOL": index.is_multiple_of(2)},
        "tags": {"SS": ["a", "b"]},
        "scores": {"NS": ["1", "2"]},
        "doc": {"M": {"leaf": {"S": "deep"}}},
        "listed": {"L": [{"S": "one"}, {"N": "2"}]},
        "nothing": {"NULL": true},
    })
}

/// The action kinds a row's elements state, each as it builds element `index`.
#[derive(Clone, Copy)]
enum Action {
    Get,
    Put,
    WidePut,
    Delete,
    Update,
    ConditionCheck,
    /// A `Put` at an even position and a `Delete` at an odd one.
    PutAndDelete,
}

impl Action {
    /// Element `index` of a list of this kind.
    fn element(self, index: usize) -> Value {
        let table = table_of(index);
        match self {
            Self::Get => json!({"Get": {"TableName": table, "Key": key(index)}}),
            Self::Put => json!({"Put": {"TableName": table, "Item": item(index)}}),
            Self::WidePut => json!({"Put": {"TableName": table, "Item": wide_item(index)}}),
            Self::Delete => json!({"Delete": {"TableName": table, "Key": key(index)}}),
            Self::Update => json!({"Update": {
                "TableName": table,
                "Key": key(index),
                "UpdateExpression": "SET tally = :n",
                "ExpressionAttributeValues": {":n": {"N": index.to_string()}},
            }}),
            Self::ConditionCheck => json!({"ConditionCheck": {
                "TableName": table,
                "Key": key(index),
                "ConditionExpression": "attribute_not_exists(#n)",
                "ExpressionAttributeNames": {"#n": "note"},
            }}),
            Self::PutAndDelete => {
                if index.is_multiple_of(2) {
                    Self::Put.element(index)
                } else {
                    Self::Delete.element(index)
                }
            }
        }
    }

    /// `count` elements of this kind.
    fn elements(self, count: usize) -> Vec<Value> {
        (0..count).map(|index| self.element(index)).collect()
    }

    /// The operation a list of actions of this kind belongs to.
    fn operation(self) -> &'static str {
        match self {
            Self::Get => "TransactGetItems",
            _ => "TransactWriteItems",
        }
    }
}

/// The rows: the case, the action its elements state, and the element count.
fn rows() -> Vec<(String, Action, usize)> {
    let actions: [(&str, Action); 7] = [
        ("gets", Action::Get),
        ("puts", Action::Put),
        ("wide puts", Action::WidePut),
        ("deletes", Action::Delete),
        ("updates", Action::Update),
        ("condition checks", Action::ConditionCheck),
        ("puts and deletes", Action::PutAndDelete),
    ];
    let counts = [CAP + 1, CAP + CAP / 2];
    actions
        .into_iter()
        .flat_map(|(named, action)| {
            counts
                .into_iter()
                .map(move |count| (format!("{count} {named}"), action, count))
        })
        .collect()
}

#[tokio::test]
async fn a_transaction_past_the_action_cap_states_the_member_and_the_bound() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    for (case, action, count) in rows() {
        let operation = action.operation();
        let elements = action.elements(count);
        let (status, answered) = call(
            &router,
            operation,
            json!({"TransactItems": Value::Array(elements)}),
        )
        .await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?} ({operation}): expected 400 ValidationException, got {status} with \
             {answered}"
        );
        let expected = expected_cap_message();
        let stated = message(&answered);
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected the message {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn the_refusal_states_nothing_of_the_request_and_nothing_the_emulator_computed() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    // Neither half of the request may reach the message: not what it CARRIED — an action
    // frame, a table it named, a key or an attribute value — nor anything the emulator
    // counted about it: an element total, a byte total, or the operation that refused it.
    let withheld = [
        "TransactGetItem(",
        "TransactWriteItem(",
        "AttributeValue",
        TABLE,
        OTHER,
        "k0",
        "tally",
        " items",
        " entries",
        " bytes",
        "emulator",
        "TransactGetItems",
        "TransactWriteItems",
    ];
    for (case, action, count) in rows() {
        let operation = action.operation();
        let (_, answered) = call(
            &router,
            operation,
            json!({"TransactItems": Value::Array(action.elements(count))}),
        )
        .await;
        let stated = message(&answered);
        for leaked in withheld {
            assert!(
                !stated.contains(leaked),
                "case {case:?} ({operation}): the clause must not state {leaked:?}, got {stated:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_sentence_does_not_grow_with_the_request() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    // One sentence however much the rejected list carried: a list one past the cap of bare
    // keys, half again as many, and the same count of items carrying every datatype a write
    // can hold all earn a message of exactly the same length — which is what keeps one
    // request from amplifying into a response of its own choosing.
    let mut lengths: Vec<(String, usize)> = Vec::new();
    for (case, action, count) in [
        ("101 bare keys".to_string(), Action::Put, CAP + 1),
        ("150 bare keys".to_string(), Action::Put, CAP + CAP / 2),
        ("101 wide items".to_string(), Action::WidePut, CAP + 1),
        ("150 wide items".to_string(), Action::WidePut, CAP + CAP / 2),
    ] {
        let (status, answered) = call(
            &router,
            action.operation(),
            json!({"TransactItems": Value::Array(action.elements(count))}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the list past the cap refused, got {status} with {answered}"
        );
        lengths.push((case, message(&answered).len()));
    }
    let expected = expected_cap_message().len();
    for (case, length) in &lengths {
        assert_eq!(
            *length, expected,
            "case {case:?}: expected a {expected}-byte sentence whatever the request carried, \
             got {length}"
        );
    }
}

#[tokio::test]
async fn a_refused_transaction_writes_nothing_and_the_list_at_the_cap_is_applied() {
    let router = emulator();
    for table in [TABLE, OTHER] {
        create_active_table(&router, table, &[(KEY, "HASH", "S")]).await;
    }

    // One past the cap: refused, and no item of either table was written.
    let (status, answered) = call(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": Value::Array(Action::Put.elements(CAP + 1))}),
    )
    .await;
    assert_eq!(
        status, 400,
        "a list past the cap is refused, got {status} with {answered}"
    );
    for table in [TABLE, OTHER] {
        let scanned = ok(
            &router,
            "Scan",
            json!({"TableName": table, "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            scanned["Count"], json!(0),
            "the refused transaction must write nothing to {table}, got {scanned}"
        );
    }

    // AT the cap the transaction is served and applied in full, which is what makes the
    // rows above about the bound and not an off-by-one.
    ok(
        &router,
        "TransactWriteItems",
        json!({"TransactItems": Value::Array(Action::Put.elements(CAP))}),
    )
    .await;
    let mut written = 0_i64;
    for table in [TABLE, OTHER] {
        let scanned = ok(
            &router,
            "Scan",
            json!({"TableName": table, "ConsistentRead": true}),
        )
        .await;
        written += scanned["Count"].as_i64().unwrap_or_default();
    }
    assert_eq!(
        written,
        i64::try_from(CAP).unwrap_or_default(),
        "a transaction at the cap must apply every one of its actions, got {written} items"
    );

    // And the transactional READ at the cap is served too, over the items just written.
    let read = ok(
        &router,
        "TransactGetItems",
        json!({"TransactItems": Value::Array(Action::Get.elements(CAP))}),
    )
    .await;
    assert_eq!(
        read["Responses"].as_array().map(Vec::len),
        Some(CAP),
        "a read transaction at the cap reports one ItemResponse per element, got {read}"
    );
}
