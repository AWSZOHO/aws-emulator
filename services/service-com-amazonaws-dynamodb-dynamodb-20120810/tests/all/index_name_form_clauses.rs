// SPDX-License-Identifier: CC0-1.0

//! EVERY rule of the form a secondary INDEX name takes that a submitted value breaks is one
//! clause of the counted refusal, driven end to end over this service's wire protocol.
//!
//! RULE under test: the member that names a secondary index is held to the form that shape
//! declares — `@length` 3..255 and `@pattern ^[a-zA-Z0-9_.-]+$`
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#IndexName")`), the same form
//! the member naming a TABLE is held to — and a name is a name wherever a request states
//! one: a refusal of such a value states ONE clause per rule of the form it broke, counted
//! by the envelope, rather than the first rule alone. So a name below the floor whose
//! characters the expression does not admit either earns the floor clause AND the pattern
//! clause, while a name that breaks one rule earns one clause and a name the form admits
//! earns none at all.
//!
//! The rows differ along what the rule generalises over: WHICH rules of the form the value
//! breaks (the floor alone, the expression alone, both, neither), and which list the index
//! is declared in — the LOCAL secondary indexes and the GLOBAL ones, whose clauses are
//! stated in the order this service states those two lists in. The names span a value one
//! character under the floor, a value two characters under it that the expression also turns
//! down, a long value carrying a character the expression excludes, and a name the form
//! admits.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, validation_envelope};

/// The form the model declares on the shape a secondary index name targets
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#IndexName")`: `@length`
/// 3..255 and `@pattern ^[a-zA-Z0-9_.-]+$`, which a clause states without its anchors).
const MIN_NAME_LENGTH: usize = 3;
const NAME_PATTERN: &str = "[a-zA-Z0-9_.-]+";

/// The clause the form's FLOOR earns for `name`, at the member path `member`.
fn below_the_floor(member: &str, name: &str) -> String {
    format!(
        "Value '{name}' at '{member}' failed to satisfy constraint: Member must have length \
         greater than or equal to {MIN_NAME_LENGTH}"
    )
}

/// The clause the form's EXPRESSION earns for `name`, at the same path.
fn outside_the_pattern(member: &str, name: &str) -> String {
    format!(
        "Value '{name}' at '{member}' failed to satisfy constraint: Member must satisfy regular \
         expression pattern: {NAME_PATTERN}"
    )
}

/// Which rules of the form one row's name breaks.
#[derive(Clone, Copy)]
struct Broken {
    floor: bool,
    pattern: bool,
}

/// The names this suite spans, each with the rules of the form it breaks.
const NAMES: &[(&str, &str, Broken)] = &[
    (
        "one character under the floor, spelled as the form admits",
        "ab",
        Broken {
            floor: true,
            pattern: false,
        },
    ),
    (
        "under the floor and spelled with a character the form excludes",
        "h;",
        Broken {
            floor: true,
            pattern: true,
        },
    ),
    (
        "long enough, spelled with a character the form excludes",
        "by rank!",
        Broken {
            floor: false,
            pattern: true,
        },
    ),
    (
        "a name the form admits",
        "by-rank.9_x",
        Broken {
            floor: false,
            pattern: false,
        },
    ),
];

/// The clauses a name breaking `broken` earns at `member`, in the order the walk runs the
/// shape's traits: the floor before the expression.
fn clauses_for(member: &str, name: &str, broken: Broken) -> Vec<String> {
    let mut clauses = Vec::new();
    if broken.floor {
        clauses.push(below_the_floor(member, name));
    }
    if broken.pattern {
        clauses.push(outside_the_pattern(member, name));
    }
    clauses
}

/// A `CreateTable` body for `table` whose local secondary index is named `local` and whose
/// global one is named `global`, otherwise a declaration the service accepts: a composite
/// primary key, a local index over the table's partition key and a global one of its own.
fn create_table(table: &str, local: &str, global: &str) -> Value {
    json!({
        "TableName": table,
        "BillingMode": "PAY_PER_REQUEST",
        "KeySchema": [
            {"AttributeName": "pk", "KeyType": "HASH"},
            {"AttributeName": "sk", "KeyType": "RANGE"},
        ],
        "AttributeDefinitions": [
            {"AttributeName": "pk", "AttributeType": "S"},
            {"AttributeName": "sk", "AttributeType": "S"},
            {"AttributeName": "rank", "AttributeType": "N"},
        ],
        "LocalSecondaryIndexes": [{
            "IndexName": local,
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "rank", "KeyType": "RANGE"},
            ],
            "Projection": {"ProjectionType": "KEYS_ONLY"},
        }],
        "GlobalSecondaryIndexes": [{
            "IndexName": global,
            "KeySchema": [{"AttributeName": "rank", "KeyType": "HASH"}],
            "Projection": {"ProjectionType": "KEYS_ONLY"},
        }],
    })
}

/// The member path the request validator reports the only element of each index list under:
/// the list member, the element's position (counted from one) and the `member` segment that
/// path uses for what a collection holds, then the leaf.
const LOCAL_PATH: &str = "localSecondaryIndexes.1.member.indexName";
const GLOBAL_PATH: &str = "globalSecondaryIndexes.1.member.indexName";

/// A name every row can put in the list it is not testing, so the clauses a row reads are
/// about its own list alone.
const ADMITTED: &str = "admitted-name";

/// RULE: a secondary index name outside the form its shape declares earns one clause per rule
/// of that form it broke, counted by the envelope — in the LOCAL index list.
#[tokio::test]
async fn a_local_index_name_states_one_clause_per_rule_it_breaks() {
    let router = emulator();
    for (index, (case, name, broken)) in NAMES.iter().enumerate() {
        let table = format!("LocalIndexForm{index}");
        let expected = clauses_for(LOCAL_PATH, name, *broken);
        let (status, body) = call(
            &router,
            "CreateTable",
            create_table(&table, name, ADMITTED),
        )
        .await;
        if expected.is_empty() {
            assert_eq!(
                status, 200,
                "case {case:?}: a name the form admits is accepted, got {status} with {body}"
            );
            continue;
        }
        let stated = validation_envelope(&expected);
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body)),
            (400, "ValidationException", stated.clone()),
            "case {case:?}: expected {stated:?}, got {status} with {body}"
        );
    }
}

/// RULE: the same form, and the same one-clause-per-rule counting, for a name declared in the
/// GLOBAL index list — a name is a name wherever a request states one.
#[tokio::test]
async fn a_global_index_name_states_one_clause_per_rule_it_breaks() {
    let router = emulator();
    for (index, (case, name, broken)) in NAMES.iter().enumerate() {
        let table = format!("GlobalIndexForm{index}");
        let expected = clauses_for(GLOBAL_PATH, name, *broken);
        let (status, body) = call(
            &router,
            "CreateTable",
            create_table(&table, ADMITTED, name),
        )
        .await;
        if expected.is_empty() {
            assert_eq!(
                status, 200,
                "case {case:?}: a name the form admits is accepted, got {status} with {body}"
            );
            continue;
        }
        let stated = validation_envelope(&expected);
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body)),
            (400, "ValidationException", stated.clone()),
            "case {case:?}: expected {stated:?}, got {status} with {body}"
        );
    }
}

/// RULE (what the counting is over): one request whose BOTH index lists carry a name breaking
/// both rules of the form earns four clauses, counted as four, with the global list's stated
/// ahead of the local list's — the order this service states those two lists in.
#[tokio::test]
async fn both_index_lists_are_counted_in_one_envelope() {
    let router = emulator();
    let name = "h;";
    let (status, body) = call(
        &router,
        "CreateTable",
        create_table("BothIndexForms", name, name),
    )
    .await;
    let stated = validation_envelope(&[
        below_the_floor(GLOBAL_PATH, name),
        outside_the_pattern(GLOBAL_PATH, name),
        below_the_floor(LOCAL_PATH, name),
        outside_the_pattern(LOCAL_PATH, name),
    ]);
    assert_eq!(
        (status, error_code(&body).as_str(), message(&body)),
        (400, "ValidationException", stated.clone()),
        "case \"both lists\": expected {stated:?}, got {status} with {body}"
    );
}
