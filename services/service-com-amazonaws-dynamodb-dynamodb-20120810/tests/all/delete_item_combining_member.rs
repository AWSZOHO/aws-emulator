// SPDX-License-Identifier: CC0-1.0

//! What the legacy combining member of a single-item DELETE publishes when it refuses a value
//! of the wrong CASE, and what it does with the values it admits.
//!
//! Two rules are pinned here, each over a table spanning what it generalises over rather than
//! over one recorded request:
//!
//! * the member's enum is CASE-SENSITIVE, so a declared value written in any other case is a
//!   value outside the set: it is refused before the condition beside it is evaluated, the
//!   clause this operation states names the value set of THAT member's own enum, and the
//!   delete it guarded removes nothing. The rows vary which declared value was miscased and
//!   how (lower-cased, capitalised). What is driven ELSEWHERE, and so is not the subject here:
//!   `legacy_conditional_operator_refusals.rs` drives this operation's whole-message assertion
//!   for the lower-cased first value as well, beside the values of no enum and of other enums
//!   of this service (which is why those two classes are not repeated here), and
//!   `conditional_operator_stated_set.rs` reads the stated set back on all five carriers. What
//!   these rows add on top of both: the other declared value and the capitalised forms, and the
//!   store read back after every refusal. WHICH set each clause FORM states is recorded per
//!   form in `crate::service` and asserted off each form's own recorded refusal, never derived
//!   here: these rows are about the form this operation states, which names the member path and
//!   the value it refused, and they word it through the clause builder this crate's probe
//!   module keeps for that form.
//! * a value the member's enum does declare is read as the combination it names: `AND` — the
//!   default when the member is absent — needs every entry of the legacy `Expected` map beside
//!   it to hold, `OR` needs at least one, and the delete runs only when the combination holds.
//!   A delete that runs reports the item as it stood before it (`ReturnValues=ALL_OLD`) and
//!   leaves the key empty; one that does not is `ConditionalCheckFailedException` and leaves
//!   the item exactly where it was. The rows vary the combination and which of the two entries
//!   hold. `item_write_vocabularies.rs` reads the same combination back on the single-item
//!   UPDATE; this is the DELETE, together with the image it reports.
//!
//! Everything is driven over the wire, so nothing is asserted that a client could not observe.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok, validation_envelope};
use crate::probe::{enum_value_set_clause, probe_table, refusal, refusal_coded};

/// The table every row below addresses.
const TABLE: &str = "DeleteCombiningMember";

/// The values the combining member's own enum DECLARES — the whole set the clause this
/// operation states may name, in the order it states them. Source: `smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#ConditionalOperator")` gives `AND OR`.
const DECLARED: [&str; 2] = ["AND", "OR"];

/// The sentence an evaluated condition that does not hold earns.
const CONDITION_FAILED: &str = "The conditional request failed";

/// The member path the request validator reports the combining member under, which the clause
/// this operation states names.
const MEMBER_PATH: &str = "conditionalOperator";

/// The item one row seeds under `key`: the text and the number its `Expected` entries compare
/// against.
fn item(key: &str) -> Value {
    json!({"pk": {"S": key}, "colour": {"S": "teal"}, "size": {"N": "4"}})
}

/// The two-entry `Expected` map a row states — two entries because the combining member needs
/// more than one to combine — each entry comparing one stored attribute with either the value
/// the item holds (the entry holds) or another one (it does not).
fn expected(colour_holds: bool, size_holds: bool) -> Value {
    json!({
        "colour": {
            "ComparisonOperator": "EQ",
            "AttributeValueList": [{"S": if colour_holds { "teal" } else { "mauve" }}],
        },
        "size": {
            "ComparisonOperator": "EQ",
            "AttributeValueList": [{"N": if size_holds { "4" } else { "9" }}],
        },
    })
}

/// The whole `DeleteItem` request one row sends: the key it addresses, the legacy map it
/// states its condition through, the combining member where the row carries one, and the ask
/// for the item as it stood before the delete.
fn delete(key: &str, operator: Option<&str>, condition: Value) -> Value {
    let mut body = json!({
        "TableName": TABLE,
        "Key": {"pk": {"S": key}},
        "Expected": condition,
        "ReturnValues": "ALL_OLD",
    });
    if let Some(operator) = operator {
        body["ConditionalOperator"] = json!(operator);
    }
    body
}

/// The emulator with [`TABLE`] ready to serve — the one-partition-key table
/// [`crate::probe::probe_table`] already spells, which is all a row that addresses one item
/// needs.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    probe_table(&router, TABLE).await;
    router
}

/// Put the row's item under `key`, so each row is driven against an item of its own and a
/// served row cannot decide a later one.
async fn seed(router: &MultiServiceRouter, key: &str) {
    ok(
        router,
        "PutItem",
        json!({"TableName": TABLE, "Item": item(key)}),
    )
    .await;
}

/// The item stored under `key` as it stands right now, or `Null` where the key holds none.
async fn stored(router: &MultiServiceRouter, key: &str) -> Value {
    ok(
        router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": key}}}),
    )
    .await
    .get("Item")
    .cloned()
    .unwrap_or(Value::Null)
}

/// RULE: the combining member's enum is case-sensitive, so a declared value in another case is
/// refused with the clause this operation states over the set that member's enum declares, and
/// the delete it guarded removes nothing.
#[tokio::test]
async fn a_declared_value_in_another_case_states_that_members_own_value_set() {
    let router = seeded().await;

    // One row per declared value and per case it was written in: each is a value the set does
    // not hold, however close it reads to one it does.
    let rows = [
        ("the first declared value lower-cased", "and"),
        ("the second declared value lower-cased", "or"),
        ("the first declared value capitalised", "And"),
        ("the second declared value capitalised", "Or"),
    ];

    for (index, (case, value)) in rows.iter().enumerate() {
        let key = format!("refused-{index}");
        seed(&router, &key).await;
        let stated = refusal(
            &router,
            case,
            "DeleteItem",
            delete(&key, Some(value), expected(true, true)),
        )
        .await;
        let wanted =
            validation_envelope(&[enum_value_set_clause(value, MEMBER_PATH, &DECLARED)]);
        assert_eq!(
            stated, wanted,
            "case {case:?}: expected {wanted:?}, got {stated:?}"
        );
        // The condition was never evaluated: the item the refused delete addressed is still
        // there, unchanged.
        let after = stored(&router, &key).await;
        assert_eq!(
            after,
            item(&key),
            "case {case:?}: the refused delete must remove nothing, got {after:?}"
        );
    }
}

/// RULE: a value the member's enum declares is read as the combination it names — `AND`, the
/// default, needs every `Expected` entry to hold and `OR` needs at least one — and the delete
/// runs only when the combination holds, reporting the item as it stood and emptying the key;
/// otherwise it is refused and the item stays.
#[tokio::test]
async fn the_combining_member_decides_which_expected_entries_must_hold() {
    let router = seeded().await;

    // (case, the combining member the row carries, whether each entry holds, whether the
    // delete runs). The rows vary the combination — absent, and each declared value — and
    // which of the two entries hold, both of them, either one alone, and neither.
    let rows: Vec<(&str, Option<&str>, bool, bool, bool)> = vec![
        ("the default combination, both entries holding", None, true, true, true),
        ("the default combination, the first entry alone", None, true, false, false),
        ("the default combination, neither entry holding", None, false, false, false),
        ("AND with both entries holding", Some("AND"), true, true, true),
        ("AND with the first entry alone", Some("AND"), true, false, false),
        ("AND with the second entry alone", Some("AND"), false, true, false),
        ("AND with neither entry holding", Some("AND"), false, false, false),
        ("OR with both entries holding", Some("OR"), true, true, true),
        ("OR with the first entry alone", Some("OR"), true, false, true),
        ("OR with the second entry alone", Some("OR"), false, true, true),
        ("OR with neither entry holding", Some("OR"), false, false, false),
    ];

    for (index, (case, operator, colour_holds, size_holds, runs)) in rows.iter().enumerate() {
        let key = format!("combined-{index}");
        seed(&router, &key).await;
        let request = delete(&key, *operator, expected(*colour_holds, *size_holds));
        if *runs {
            let answered = ok(&router, "DeleteItem", request).await;
            // The delete reports the item as it stood BEFORE it, which is the ask the request
            // carried ...
            assert_eq!(
                answered.get("Attributes").cloned().unwrap_or(Value::Null),
                item(&key),
                "case {case:?}: expected the item as it stood reported back, got {answered}"
            );
            // ... and the key it addressed holds nothing afterwards.
            let after = stored(&router, &key).await;
            assert_eq!(
                after,
                Value::Null,
                "case {case:?}: expected the item deleted, got {after:?}"
            );
        } else {
            let stated = refusal_coded(
                &router,
                case,
                "DeleteItem",
                request,
                "ConditionalCheckFailedException",
            )
            .await;
            assert_eq!(
                stated, CONDITION_FAILED,
                "case {case:?}: expected {CONDITION_FAILED:?}, got {stated:?}"
            );
            let after = stored(&router, &key).await;
            assert_eq!(
                after,
                item(&key),
                "case {case:?}: the refused delete must remove nothing, got {after:?}"
            );
        }
    }
}
