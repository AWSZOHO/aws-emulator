// SPDX-License-Identifier: CC0-1.0

//! WHICH envelope a refusal about a legacy condition map is reported in, driven end to end over
//! every member one can arrive in.
//!
//! The rule under test: the CLAUSE a legacy condition earns belongs to the condition and is one
//! sentence wherever the condition arrived, and WHICH envelope it is reported in follows the
//! MEMBER the request states its intent through and, on the single-item DELETE, what the clause
//! is about. A clause about a VALUE the member carried — the documented nesting depth of a value
//! compared against — is what the request VALIDATOR reports about the members a request states
//! its intent through, so it is counted in the `<N> validation error(s) detected: ` envelope on
//! every write that guards itself with the `Expected` map, exactly as that write's
//! `ConditionExpression` is, and stated bare in the legacy filters a read narrows its result
//! with (`ScanFilter`, `QueryFilter`). A clause about the SHAPE of an entry — the members it
//! states its condition through, the comparison it names and the operands it names it over — is
//! the write's own refusal of the parameter values that entry carried, and the DELETE was
//! observed stating it bare.
//!
//! The rows span what the rule generalises over:
//!
//! * the MEMBER the condition arrived in — `Expected`, `ScanFilter` and `QueryFilter` — and so
//!   both sides of the rule, read side by side in one emulator;
//! * the OPERATION carrying it: all three single-item writes and both table walks;
//! * the CLAUSE FAMILY, over four rules a legacy condition can break that every one of those
//!   members is held to — the operand list's one type, a `BETWEEN` stated low-first, the operand
//!   count a comparison takes, and the documented nesting depth of a value it compares against —
//!   plus the `ConditionalOperator` that combines the map's entries, whose request carries no
//!   entry at all;
//! * and the CONTROL: an entry this service CAN read states a condition that is evaluated on a
//!   read and on a write alike, so the rows above are about how a refusal is reported rather
//!   than about carrying a legacy map at all.
//!
//! Nothing is written back: the seeded item is read after every table to show a refused write
//! stored nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::table_items::create_active_table;

/// The table every row addresses: one string partition key, so a legacy condition on `doc` is
/// always a condition on a non-key attribute.
const TABLE: &str = "LegacyConditionEnvelope";

/// The clause every refusal of a parameter value opens with.
const INVALID: &str = "One or more parameter values were invalid";

/// The envelope a refusal about a member a request states its INTENT through is counted in.
const ENVELOPE: &str = "1 validation error detected: ";

/// The documented depth a value may nest to, read off the store so the deep row cannot drift
/// from the ceiling the service holds.
const MAX_ATTRIBUTE_DEPTH: usize =
    service_com_amazonaws_dynamodb_dynamodb_20120810::state::MAX_ATTRIBUTE_DEPTH;

/// The one seeded item's key, which every write row addresses.
fn key() -> Value {
    json!({"pk": {"S": "k1"}})
}

/// The emulator with [`TABLE`] holding one item carrying text and a number, so a readable
/// condition has something to compare against.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": TABLE,
               "Item": {"pk": {"S": "k1"}, "doc": {"S": "beta"}, "n": {"N": "3"}}}),
    )
    .await;
    router
}

/// The seeded item as it stands right now, for the assertion that a refused write stored
/// nothing.
async fn stored(router: &MultiServiceRouter) -> Value {
    ok(router, "GetItem", json!({"TableName": TABLE, "Key": key()}))
        .await
        .get("Item")
        .cloned()
        .unwrap_or(Value::Null)
}

/// A value nesting `levels` deep, counting the value itself: `levels - 1` one-element lists
/// around a scalar leaf.
fn nested(levels: usize) -> Value {
    let mut value = json!({"S": "leaf"});
    for _ in 1..levels {
        value = json!({"L": [value]});
    }
    value
}

/// Whether the member `operation` carries a legacy condition in is one it states its INTENT
/// through — the `Expected` map of a single-item write — rather than one it narrows a result
/// with.
fn states_an_intent(operation: &str) -> bool {
    matches!(operation, "PutItem" | "UpdateItem" | "DeleteItem")
}

/// Which check a family's clause comes from, which is what decides the FORM the single-item
/// DELETE states it in: a refusal about the ENTRY's own shape is that write's own parameter
/// refusal, stated bare, while a refusal about a VALUE the entry carried is counted in the
/// envelope on every write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clause {
    /// The shape of the entry: the comparison it names and the operands it names it over.
    EntryShape,
    /// A rule of the value the entry compares against.
    ValueRule,
}

/// The whole message a row earns for `clause`: counted in the envelope on the writes — except
/// on the DELETE, which states an entry-shape clause bare — and bare on the reads.
fn stated_by(operation: &str, clause: &str, kind: Clause) -> String {
    if !states_an_intent(operation) {
        return clause.to_string();
    }
    if operation == "DeleteItem" && kind == Clause::EntryShape {
        return clause.to_string();
    }
    format!("{ENVELOPE}{clause}")
}

/// Every request that carries ONE legacy condition `entry` on `doc`, by the operation that
/// carries it and the member it arrives in: the three writes state it through `Expected`, the
/// scan through `ScanFilter` and the query through `QueryFilter`.
///
/// The three writes each carry the payload their own model requires beside the condition —
/// `Expected` and the expression members cannot be used in one request, so the update states
/// its write the legacy way too.
fn surfaces(entry: &Value) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "a put guarding its item with the Expected map",
            "PutItem",
            json!({"TableName": TABLE, "Item": {"pk": {"S": "k1"}, "doc": {"S": "written"}},
                   "Expected": {"doc": entry}}),
        ),
        (
            "an update guarding its legacy update with the Expected map",
            "UpdateItem",
            json!({"TableName": TABLE, "Key": key(),
                   "AttributeUpdates": {"doc": {"Action": "PUT", "Value": {"S": "gamma"}}},
                   "Expected": {"doc": entry}}),
        ),
        (
            "a delete guarding the addressed key with the Expected map",
            "DeleteItem",
            json!({"TableName": TABLE, "Key": key(), "Expected": {"doc": entry}}),
        ),
        (
            "a scan narrowing its result with ScanFilter",
            "Scan",
            json!({"TableName": TABLE, "ScanFilter": {"doc": entry}}),
        ),
        (
            "a query narrowing its result with QueryFilter",
            "Query",
            json!({"TableName": TABLE,
                   "KeyConditions": {
                       "pk": {"ComparisonOperator": "EQ", "AttributeValueList": [{"S": "k1"}]},
                   },
                   "QueryFilter": {"doc": entry}}),
        ),
    ]
}

/// RULE: one legacy condition entry earns ONE clause whichever member carried it, and the
/// envelope around it follows the member and, on the delete, the clause's own subject.
#[tokio::test]
async fn one_clause_is_stated_in_the_envelope_its_subject_follows() {
    let router = seeded().await;
    let before = stored(&router).await;

    // Each family: the case, the entry every surface carries, and the CLAUSE it earns. The
    // families differ along the rule the entry breaks — the list's one type, the order a
    // BETWEEN states its bounds in, how many operands the comparison takes, and the documented
    // nesting depth of a value compared against.
    let families: Vec<(&str, Value, String, Clause)> = vec![
        (
            "an operand list of two datatypes",
            json!({"ComparisonOperator": "IN",
                   "AttributeValueList": [{"S": "beta"}, {"N": "3"}]}),
            format!("{INVALID}: AttributeValues inside AttributeValueList must be of same type"),
            Clause::EntryShape,
        ),
        (
            "a BETWEEN whose bounds run the wrong way round",
            json!({"ComparisonOperator": "BETWEEN",
                   "AttributeValueList": [{"S": "c"}, {"S": "b"}]}),
            format!(
                "{INVALID}: The BETWEEN condition was provided a range where the lower bound is \
                 greater than the upper bound"
            ),
            Clause::EntryShape,
        ),
        (
            "a BETWEEN given one operand",
            json!({"ComparisonOperator": "BETWEEN", "AttributeValueList": [{"S": "b"}]}),
            format!("{INVALID}: Invalid number of argument(s) for the BETWEEN ComparisonOperator"),
            Clause::EntryShape,
        ),
        (
            "an operand one level past the documented nesting depth",
            json!({"ComparisonOperator": "EQ",
                   "AttributeValueList": [nested(MAX_ATTRIBUTE_DEPTH + 1)]}),
            "Nesting Levels have exceeded supported limits: Attributes in the item have nested \
             levels beyond supported limit"
                .to_string(),
            Clause::ValueRule,
        ),
    ];

    for (family, entry, clause, kind) in families {
        for (surface, operation, request) in surfaces(&entry) {
            let case = format!("{family} through {surface}");
            let expected = stated_by(operation, &clause, kind);
            let stated = crate::probe::refusal(&router, &case, operation, request).await;
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    let after = stored(&router).await;
    assert_eq!(
        after, before,
        "case the seeded item: a refused write must store nothing, expected {before:?}, got \
         {after:?}"
    );
}

/// The same rule for the member that COMBINES the map's entries rather than stating one: a
/// `ConditionalOperator` sent with no map to combine earns one fixed sentence, counted in the
/// envelope on the writes and stated bare on the reads.
#[tokio::test]
async fn the_combining_member_is_reported_in_the_envelope_of_the_member_it_combines() {
    let router = seeded().await;
    let before = stored(&router).await;
    let clause = "ConditionalOperator cannot be used without Filter or Expected";

    // One row per operation that declares the member, each carrying the payload its own model
    // requires and no legacy map at all.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a put",
            "PutItem",
            json!({"TableName": TABLE, "Item": {"pk": {"S": "k1"}},
                   "ConditionalOperator": "AND"}),
        ),
        (
            "an update",
            "UpdateItem",
            json!({"TableName": TABLE, "Key": key(),
                   "AttributeUpdates": {"doc": {"Action": "PUT", "Value": {"S": "gamma"}}},
                   "ConditionalOperator": "OR"}),
        ),
        (
            "a delete",
            "DeleteItem",
            json!({"TableName": TABLE, "Key": key(), "ConditionalOperator": "AND"}),
        ),
        (
            "a scan",
            "Scan",
            json!({"TableName": TABLE, "ConditionalOperator": "OR"}),
        ),
        (
            "a query",
            "Query",
            json!({"TableName": TABLE,
                   "KeyConditions": {
                       "pk": {"ComparisonOperator": "EQ", "AttributeValueList": [{"S": "k1"}]},
                   },
                   "ConditionalOperator": "AND"}),
        ),
    ];

    for (case, operation, request) in rows {
        // The member that COMBINES the entries is the request's own, not one entry's, so it
        // keeps the envelope on every write.
        let expected = stated_by(operation, clause, Clause::ValueRule);
        let stated = crate::probe::refusal(&router, case, operation, request).await;
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    let after = stored(&router).await;
    assert_eq!(
        after, before,
        "case the seeded item: a refused write must store nothing, expected {before:?}, got \
         {after:?}"
    );
}

/// The CONTROL: an entry this service CAN read states a condition that is EVALUATED on both
/// sides of the rule — so the rows above are about how a refusal is reported and not about
/// carrying a legacy condition at all.
#[tokio::test]
async fn a_readable_legacy_condition_is_evaluated_on_a_read_and_on_a_write() {
    let router = seeded().await;

    // On the read: the filter selects the seeded item.
    let answered = ok(
        &router,
        "Scan",
        json!({"TableName": TABLE,
               "ScanFilter": {"doc": {"ComparisonOperator": "EQ",
                                      "AttributeValueList": [{"S": "beta"}]}}}),
    )
    .await;
    assert_eq!(
        answered["Count"],
        json!(1),
        "case a readable ScanFilter: expected the seeded item, got {answered}"
    );

    // On the write: a condition the item does NOT satisfy is the evaluated refusal, a different
    // error class from every row above, and the item stays where it was.
    let stated = crate::probe::refusal_coded(
        &router,
        "a readable Expected entry the item does not satisfy",
        "DeleteItem",
        json!({"TableName": TABLE, "Key": key(),
               "Expected": {"doc": {"Value": {"S": "not-what-is-stored"}}}}),
        "ConditionalCheckFailedException",
    )
    .await;
    assert_eq!(
        stated, "The conditional request failed",
        "case a readable Expected entry the item does not satisfy: expected the evaluated \
         refusal, got {stated:?}"
    );
    assert!(
        stored(&router).await.is_object(),
        "case the seeded item: the refused delete must remove nothing"
    );
}
