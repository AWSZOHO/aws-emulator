// SPDX-License-Identifier: CC0-1.0

//! When a PartiQL `WHERE` clause whose branches are each a read of their own asks for
//! OVERLAPPING ranges of the source's range key, driven end to end over the wire.
//!
//! The rule under test: a disjunction whose every branch states the partition-key equality
//! that makes it a read of its own is served as the UNION of those reads, and the statement
//! is refused when two of those reads would walk overlapping ranges of the source's range
//! key — which is what a branch that states a key condition on that range key asks for
//! beside a branch that does not constrain the range key at all, because the second branch
//! walks the whole range of its partition and so covers whatever the first narrowed. A
//! branch that NAMES the range key states a range of its own, in whichever form it names it
//! (an equality, a range, `begins_with`, a negation, an inequality, a membership test), so a
//! disjunction whose every branch names it stays the union of its branches.
//!
//! The table spans what the rule generalises over: which branch carries the key condition,
//! the FORM that condition takes, how many branches the disjunction has, whether the
//! branches pin one partition or two, and whether the source is the table or one of its
//! secondary indexes (whose OWN range key is the one that counts). The controls beside it
//! differ along the form the other branch names the range key in, and include a disjunction
//! over an attribute that is no key of the source at all.
//!
//! Every statement goes over the wire (`POST /` with `X-Amz-Target:
//! DynamoDB_20120810.ExecuteStatement`) through the same `MultiServiceRouter` the emulator's
//! front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table every row reads: a partition and a sort key, plus one global secondary index
/// keyed by its own attributes, so a row can read a source whose range key is not the
/// table's.
const TABLE: &str = "PartiqlRangeOverlap";

/// The global secondary index over `gpk`/`gsk`, projecting everything so no row is refused
/// for what it reports.
const GSI: &str = "overlap-gsi";

/// AWS's fixed sentence for a clause asking for more than one range of the source's range
/// key: no variable part.
const OVERLAPPING_RANGE_KEYS: &str =
    "Overlapping conditions with range keys are not supported in where clause";

/// The emulator holding that table, with three items in each of two partitions.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "S"},
                {"AttributeName": "gpk", "AttributeType": "S"},
                {"AttributeName": "gsk", "AttributeType": "S"},
            ],
            "GlobalSecondaryIndexes": [{
                "IndexName": GSI,
                "KeySchema": [
                    {"AttributeName": "gpk", "KeyType": "HASH"},
                    {"AttributeName": "gsk", "KeyType": "RANGE"},
                ],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    describe_when_active(&router, "the overlap table", TABLE).await;
    for pk in ["p", "q"] {
        for sk in ["1", "2", "3"] {
            ok(
                &router,
                "PutItem",
                json!({"TableName": TABLE, "Item": {
                    "pk": {"S": pk},
                    "sk": {"S": sk},
                    "gpk": {"S": format!("g-{pk}")},
                    "gsk": {"S": format!("g{sk}")},
                    "hue": {"S": if sk == "2" { "red" } else { "blue" }},
                }}),
            )
            .await;
        }
    }
    router
}

/// The values the reported items carry under `attribute`, sorted, so a union's membership is
/// compared and not the order the reads were walked in.
fn sorted_values(items: &[Value], attribute: &str) -> Vec<String> {
    let mut values: Vec<String> = items
        .iter()
        .map(|item| item[attribute]["S"].as_str().unwrap_or_default().to_string())
        .collect();
    values.sort();
    values
}

#[tokio::test]
async fn a_branch_leaving_the_range_key_unconstrained_beside_a_narrowed_one_is_refused() {
    let router = seeded().await;

    for (case, statement) in [
        (
            "the key condition in the second branch of two",
            format!("SELECT * FROM \"{TABLE}\" WHERE pk = 'p' AND hue = 'red' OR pk = 'p' AND sk = '2'"),
        ),
        (
            "the key condition in the first branch of two",
            format!("SELECT * FROM \"{TABLE}\" WHERE pk = 'p' AND sk = '2' OR pk = 'p' AND hue = 'red'"),
        ),
        (
            "a range rather than an equality as the key condition",
            format!("SELECT * FROM \"{TABLE}\" WHERE pk = 'p' AND sk > '1' OR pk = 'p' AND hue = 'red'"),
        ),
        (
            "a BETWEEN as the key condition",
            format!(
                "SELECT * FROM \"{TABLE}\" WHERE pk = 'p' AND sk BETWEEN '1' AND '2' OR pk = 'p' \
                 AND hue = 'red'"
            ),
        ),
        (
            "a begins_with as the key condition",
            format!(
                "SELECT * FROM \"{TABLE}\" WHERE pk = 'p' AND begins_with(sk, '2') OR pk = 'p' \
                 AND hue = 'red'"
            ),
        ),
        (
            "an unconstrained branch among three, two of which narrow",
            format!(
                "SELECT * FROM \"{TABLE}\" WHERE pk = 'p' AND sk = '1' OR pk = 'p' AND sk = '3' \
                 OR pk = 'p' AND hue = 'red'"
            ),
        ),
        (
            "branches that pin two partitions",
            format!("SELECT * FROM \"{TABLE}\" WHERE pk = 'p' AND sk = '2' OR pk = 'q' AND hue = 'red'"),
        ),
        (
            "a branch that pins the partition and nothing else",
            format!("SELECT * FROM \"{TABLE}\" WHERE pk = 'p' AND sk = '2' OR pk = 'p'"),
        ),
        (
            "the INDEX's own range key, the table's named nowhere",
            format!(
                "SELECT * FROM \"{TABLE}\".\"{GSI}\" WHERE gpk = 'g-p' AND gsk = 'g2' OR gpk = \
                 'g-p' AND hue = 'red'"
            ),
        ),
    ] {
        let (status, body) = call(
            &router,
            "ExecuteStatement",
            json!({"Statement": statement.clone()}),
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body)),
            (
                400,
                "ValidationException",
                OVERLAPPING_RANGE_KEYS.to_string()
            ),
            "case {case:?} ({statement}): expected the overlap refusal, got {status} with {body}"
        );
    }
}

#[tokio::test]
async fn a_disjunction_whose_every_branch_names_the_range_key_stays_a_union() {
    let router = seeded().await;

    // The controls: every branch names the range key, so each states a range of its own and
    // the statement is the union of those reads. The rows differ along the form the second
    // branch names it in — two key conditions, a negation, an inequality, a membership test,
    // a `begins_with` under a negation — and the last two rows name the range key in NO
    // branch at all, which asks for one range and is served with the disjunction as a filter.
    for (case, statement, expected) in [
        (
            "two equalities, each its own read",
            format!("SELECT sk FROM \"{TABLE}\" WHERE pk = 'p' AND sk = '1' OR pk = 'p' AND sk = '3'"),
            vec!["1", "3"],
        ),
        (
            "a negated equality beside an equality",
            format!(
                "SELECT sk FROM \"{TABLE}\" WHERE pk = 'p' AND NOT sk = '1' OR pk = 'p' AND sk = \
                 '2'"
            ),
            vec!["2", "3"],
        ),
        (
            "an inequality beside an equality",
            format!(
                "SELECT sk FROM \"{TABLE}\" WHERE pk = 'p' AND sk <> '1' OR pk = 'p' AND sk = '2'"
            ),
            vec!["2", "3"],
        ),
        (
            "a negated membership test beside an equality",
            format!(
                "SELECT sk FROM \"{TABLE}\" WHERE pk = 'p' AND NOT sk IN ['1'] OR pk = 'p' AND \
                 sk = '2'"
            ),
            vec!["2", "3"],
        ),
        (
            "a negated begins_with beside an equality",
            format!(
                "SELECT sk FROM \"{TABLE}\" WHERE pk = 'p' AND NOT begins_with(sk, '1') OR pk = \
                 'p' AND sk = '2'"
            ),
            vec!["2", "3"],
        ),
        (
            "two partitions, each branch naming the range key",
            format!("SELECT sk FROM \"{TABLE}\" WHERE pk = 'p' AND sk = '1' OR pk = 'q' AND sk = '2'"),
            vec!["1", "2"],
        ),
        (
            "a disjunction naming no key of the source at all",
            format!(
                "SELECT sk FROM \"{TABLE}\" WHERE pk = 'p' AND (hue = 'red' OR hue = 'nothing')"
            ),
            vec!["2"],
        ),
        (
            "the range key pinned in the conjunction beside such a disjunction",
            format!(
                "SELECT sk FROM \"{TABLE}\" WHERE pk = 'p' AND sk = '2' AND (hue = 'red' OR hue \
                 = 'nothing')"
            ),
            vec!["2"],
        ),
    ] {
        let (status, body) = call(
            &router,
            "ExecuteStatement",
            json!({"Statement": statement.clone()}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?} ({statement}): expected the union served, got {status} with {body}"
        );
        let items = body["Items"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            sorted_values(&items, "sk"),
            expected,
            "case {case:?} ({statement}): expected the union {expected:?}, got {body}"
        );
    }
}
