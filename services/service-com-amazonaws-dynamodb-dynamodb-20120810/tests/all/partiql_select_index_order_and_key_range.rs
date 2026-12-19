// SPDX-License-Identifier: CC0-1.0

//! What ORDER a PartiQL `SELECT` reports the rows of a SECONDARY INDEX in, what its
//! `LastEvaluatedKey` addresses them by, and WHAT the plan serving it reads — driven end to
//! end over the wire.
//!
//! Three rules, each asserted over the class it generalises over rather than over one
//! statement:
//!
//! * a read of a secondary index reports its entries in THAT INDEX's own key order — each
//!   index partition contiguous, the entries of one in index sort-key order with the table's
//!   primary key breaking the tie — which is the order the `Scan` and the `Query` of the same
//!   index report, and not the order the table holds its items in. `ExecuteStatementOutput`
//!   declares `Items` as a plain `ItemList`
//!   (`smithy_query(query="operation",operation="ExecuteStatement")`), so the order is the
//!   source's and the statement's `ORDER BY` is what reverses it;
//! * a page that stopped early reports its `LastEvaluatedKey` as the key that ADDRESSES one
//!   row of the source it read: the table's primary key for a read of the table, and the
//!   index's own key attributes TOGETHER with the table's for a read of an index, since an
//!   index key addresses no single entry on its own;
//! * what the plan READS of the partition it addresses is the RANGE of it the clause bounds
//!   ("You can optionally narrow the scope of the Query operation by specifying a sort key
//!   value and a comparison operator" —
//!   `smithy_query(query="doc",shape="QueryInput",member="KeyConditionExpression")`), so an
//!   entry outside that bound is neither evaluated nor charged for, while a bound on any
//!   OTHER attribute, or stated in a form no key condition takes, leaves the whole partition
//!   read and only then judged.
//!
//! Every statement goes over the wire (`POST /` with `X-Amz-Target:
//! DynamoDB_20120810.ExecuteStatement`) through the same `MultiServiceRouter` the emulator's
//! front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, ok, ok_case};

/// The table every row reads: a partition and a sort key, with three indexes whose orders
/// each disagree with the table's and with each other.
const TABLE: &str = "PartiqlIndexOrder";

/// The local secondary index whose sort key is a NUMBER, and which projects one non-key
/// attribute.
const BY_SCORE: &str = "by-score";

/// A second local secondary index of the same table, keyed on a STRING and projecting only
/// the keys — so an attribute named through it is fetched from the parent table.
const BY_LABEL: &str = "by-label";

/// The global secondary index, keyed on attributes that are neither of the table's.
const BY_GROUP: &str = "by-group";

/// The one partition every seeded item sits in, so what differs between the orders below is
/// the SORT key of each source and nothing else.
const PARTITION: &str = "p";

/// The `grp` value every seeded item carries, which is the partition of [`BY_GROUP`].
const GROUP: &str = "g";

/// One read capacity unit covers 4 KB of a strongly consistent read of an item, and "one
/// read capacity unit represents ... two eventually consistent reads per second, for an item
/// up to 4 KB" ("Read/write capacity mode", Amazon DynamoDB Developer Guide). Every item this
/// table stores is far inside one unit, so a per-item fetch costs exactly this.
const READ_STRONG: f64 = 1.0;

/// The same read, eventually consistent.
const READ_EVENTUAL: f64 = 0.5;

/// One seeded item: its table sort key, and the key values that place it in each index.
struct Seed {
    sk: &'static str,
    score: i64,
    label: &'static str,
    rank: i64,
}

/// The items the table holds, PUT in the table's own key order — so the order the store
/// holds them in is `a, b, c, d, e` and every index order below differs from it. Two of them
/// share one `score`, which is what the tie-break is read on.
const SEEDS: [Seed; 5] = [
    Seed {
        sk: "a",
        score: 30,
        label: "xa",
        rank: 4,
    },
    Seed {
        sk: "b",
        score: 10,
        label: "xb",
        rank: 3,
    },
    Seed {
        sk: "c",
        score: 20,
        label: "yc",
        rank: 2,
    },
    Seed {
        sk: "d",
        score: 40,
        label: "yd",
        rank: 1,
    },
    Seed {
        sk: "e",
        score: 10,
        label: "xe",
        rank: 5,
    },
];

/// The emulator holding that table, seeded.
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
                {"AttributeName": "score", "AttributeType": "N"},
                {"AttributeName": "label", "AttributeType": "S"},
                {"AttributeName": "grp", "AttributeType": "S"},
                {"AttributeName": "rank", "AttributeType": "N"},
            ],
            "LocalSecondaryIndexes": [
                {
                    "IndexName": BY_SCORE,
                    "KeySchema": [
                        {"AttributeName": "pk", "KeyType": "HASH"},
                        {"AttributeName": "score", "KeyType": "RANGE"},
                    ],
                    "Projection": {
                        "ProjectionType": "INCLUDE",
                        "NonKeyAttributes": ["name"],
                    },
                },
                {
                    "IndexName": BY_LABEL,
                    "KeySchema": [
                        {"AttributeName": "pk", "KeyType": "HASH"},
                        {"AttributeName": "label", "KeyType": "RANGE"},
                    ],
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                },
            ],
            "GlobalSecondaryIndexes": [{
                "IndexName": BY_GROUP,
                "KeySchema": [
                    {"AttributeName": "grp", "KeyType": "HASH"},
                    {"AttributeName": "rank", "KeyType": "RANGE"},
                ],
                "Projection": {
                    "ProjectionType": "INCLUDE",
                    "NonKeyAttributes": ["name"],
                },
            }],
        }),
    )
    .await;
    describe_when_active(&router, "the index-order table", TABLE).await;
    for seed in &SEEDS {
        ok(
            &router,
            "PutItem",
            json!({"TableName": TABLE, "Item": {
                "pk": {"S": PARTITION},
                "sk": {"S": seed.sk},
                "score": {"N": seed.score.to_string()},
                "label": {"S": seed.label},
                "grp": {"S": GROUP},
                "rank": {"N": seed.rank.to_string()},
                "name": {"S": format!("n{}", seed.sk)},
                "extra": {"S": format!("e{}", seed.sk)},
            }}),
        )
        .await;
    }
    router
}

/// The `sk` of each reported item, in the order the statement reported them.
fn reported_keys(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .map(|item| item["sk"]["S"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The `Items` a served statement reported, with `case` naming the row.
async fn served(router: &MultiServiceRouter, case: &str, statement: &str) -> Vec<Value> {
    let body = ok_case(
        router,
        case,
        "ExecuteStatement",
        json!({"Statement": statement}),
    )
    .await;
    body["Items"].as_array().cloned().unwrap_or_default()
}

#[tokio::test]
async fn a_select_reports_the_rows_of_its_source_in_that_sources_own_key_order() {
    let router = seeded().await;

    // The rows differ along the SOURCE read (the table, two local indexes, a global one), the
    // TYPE of that source's sort key (`N` and `S`), whether the clause pins the source's
    // partition key at all, the direction asked for, and how much of the order one page
    // carries.
    for (case, statement, expected) in [
        (
            "a local index whose number sort key disagrees with the table's order",
            format!("SELECT * FROM \"{TABLE}\".\"{BY_SCORE}\" WHERE pk = '{PARTITION}'"),
            vec!["b", "e", "c", "a", "d"],
        ),
        (
            "a walk of that whole index, pinning no partition",
            format!("SELECT * FROM \"{TABLE}\".\"{BY_SCORE}\""),
            vec!["b", "e", "c", "a", "d"],
        ),
        (
            "a second local index of the same table, keyed on a string",
            format!("SELECT * FROM \"{TABLE}\".\"{BY_LABEL}\" WHERE pk = '{PARTITION}'"),
            vec!["a", "b", "e", "c", "d"],
        ),
        (
            "a global index, whose key is neither of the table's",
            format!("SELECT * FROM \"{TABLE}\".\"{BY_GROUP}\" WHERE grp = '{GROUP}'"),
            vec!["d", "c", "b", "a", "e"],
        ),
        (
            "the table itself, which keeps its own key order",
            format!("SELECT * FROM \"{TABLE}\" WHERE pk = '{PARTITION}'"),
            vec!["a", "b", "c", "d", "e"],
        ),
        (
            "that index order reversed by ORDER BY DESC",
            format!(
                "SELECT * FROM \"{TABLE}\".\"{BY_SCORE}\" WHERE pk = '{PARTITION}' ORDER BY \
                 score DESC"
            ),
            vec!["d", "a", "c", "b", "e"],
        ),
        (
            "one page of that index, which is its own prefix",
            format!("SELECT * FROM \"{TABLE}\".\"{BY_SCORE}\" WHERE pk = '{PARTITION}'"),
            vec!["b", "e", "c", "a", "d"],
        ),
    ] {
        let items = served(&router, case, &statement).await;
        assert_eq!(
            reported_keys(&items),
            expected,
            "case {case:?} ({statement}): expected {expected:?} in that order, got {items:?}"
        );
    }

    // The two items that share one `score` are ordered by the TABLE's primary key, which is
    // what tells two entries of one index key apart: `b` before `e`, whichever order the
    // store holds them in.
    let tied = served(
        &router,
        "two entries sharing one index key",
        &format!(
            "SELECT * FROM \"{TABLE}\".\"{BY_SCORE}\" WHERE pk = '{PARTITION}' AND score = 10"
        ),
    )
    .await;
    assert_eq!(
        reported_keys(&tied),
        vec!["b", "e"],
        "case the tie-break: the table's primary key orders two entries of one index key, got \
         {tied:?}"
    );
}

#[tokio::test]
async fn a_paged_select_addresses_where_it_stopped_by_the_whole_key_of_its_source() {
    let router = seeded().await;

    // The rows differ along the source paged, how far into its order the page reaches, and
    // therefore which key attributes address the row it stopped on: an index read reports the
    // index's own key beside the table's, a table read the table's alone.
    for (case, source, limit, page, stopped_on) in [
        (
            "a local index keyed on a number",
            format!("\"{TABLE}\".\"{BY_SCORE}\" WHERE pk = '{PARTITION}'"),
            2,
            vec!["b", "e"],
            json!({"pk": {"S": PARTITION}, "score": {"N": "10"}, "sk": {"S": "e"}}),
        ),
        (
            "a local index keyed on a string",
            format!("\"{TABLE}\".\"{BY_LABEL}\" WHERE pk = '{PARTITION}'"),
            3,
            vec!["a", "b", "e"],
            json!({"pk": {"S": PARTITION}, "label": {"S": "xe"}, "sk": {"S": "e"}}),
        ),
        (
            "a global index, whose key schema is neither of the table's",
            format!("\"{TABLE}\".\"{BY_GROUP}\" WHERE grp = '{GROUP}'"),
            2,
            vec!["d", "c"],
            json!({
                "grp": {"S": GROUP},
                "rank": {"N": "2"},
                "pk": {"S": PARTITION},
                "sk": {"S": "c"},
            }),
        ),
        (
            "the table itself, addressed by its primary key alone",
            format!("\"{TABLE}\" WHERE pk = '{PARTITION}'"),
            2,
            vec!["a", "b"],
            json!({"pk": {"S": PARTITION}, "sk": {"S": "b"}}),
        ),
    ] {
        let statement = format!("SELECT * FROM {source}");
        let answered = ok_case(
            &router,
            case,
            "ExecuteStatement",
            json!({"Statement": statement, "Limit": limit}),
        )
        .await;
        let items = answered["Items"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            reported_keys(&items),
            page,
            "case {case:?}: a page of {limit} carries the source's own prefix {page:?}, got \
             {answered}"
        );
        assert_eq!(
            answered["LastEvaluatedKey"], stopped_on,
            "case {case:?}: the page reports where it stopped by the whole key of its source, \
             expected {stopped_on}, got {answered}"
        );

        // The pages a client walks carry that same order, once each: the statement is driven
        // to the end through its `NextToken`.
        let mut walked: Vec<String> = Vec::new();
        let mut token = answered["NextToken"].as_str().map(str::to_string);
        walked.extend(reported_keys(&items));
        while let Some(next) = token {
            let page = ok_case(
                &router,
                case,
                "ExecuteStatement",
                json!({"Statement": statement, "Limit": limit, "NextToken": next}),
            )
            .await;
            walked.extend(reported_keys(
                &page["Items"].as_array().cloned().unwrap_or_default(),
            ));
            token = page["NextToken"].as_str().map(str::to_string);
        }
        let whole = served(&router, case, &statement).await;
        assert_eq!(
            walked,
            reported_keys(&whole),
            "case {case:?}: the pages walk the source's order once each, expected {:?}, got \
             {walked:?}",
            reported_keys(&whole)
        );
    }
}

/// One row of the plan table: the bound the clause states, which rows the statement reports,
/// how many entries the plan READ, and the consistency it asked for.
struct PlanRow {
    case: &'static str,
    statement: String,
    reported: Vec<&'static str>,
    entries_read: usize,
    consistent_read: bool,
}

/// A statement that reads `index`, reporting an attribute the index does not project — so
/// each entry the plan READS is a fetch of that item on the table's own arm, which is what
/// makes the number of entries read observable.
fn fetching(index: &str, clause: &str) -> String {
    format!("SELECT sk, extra FROM \"{TABLE}\".\"{index}\" {clause}")
}

/// The rows differ along the FORM of the bound (every sort-key key-condition form, a bound on
/// a non-key attribute, a form no key condition takes, a bound with no partition pinned), the
/// index read, the type of its sort key, and the rate the read asked for.
fn plan_table() -> Vec<PlanRow> {
    vec![
        PlanRow {
            case: "no bound at all, which reads the whole partition",
            statement: fetching(BY_SCORE, &format!("WHERE pk = '{PARTITION}'")),
            reported: vec!["b", "e", "c", "a", "d"],
            entries_read: 5,
            consistent_read: false,
        },
        PlanRow {
            case: "a strict lower bound on the index's sort key",
            statement: fetching(BY_SCORE, &format!("WHERE pk = '{PARTITION}' AND score > 10")),
            reported: vec!["c", "a", "d"],
            entries_read: 3,
            consistent_read: false,
        },
        PlanRow {
            case: "the same bound, read strongly consistently",
            statement: fetching(BY_SCORE, &format!("WHERE pk = '{PARTITION}' AND score > 10")),
            reported: vec!["c", "a", "d"],
            entries_read: 3,
            consistent_read: true,
        },
        PlanRow {
            case: "an inclusive lower bound",
            statement: fetching(BY_SCORE, &format!("WHERE pk = '{PARTITION}' AND score >= 20")),
            reported: vec!["c", "a", "d"],
            entries_read: 3,
            consistent_read: false,
        },
        PlanRow {
            case: "a strict upper bound",
            statement: fetching(BY_SCORE, &format!("WHERE pk = '{PARTITION}' AND score < 20")),
            reported: vec!["b", "e"],
            entries_read: 2,
            consistent_read: false,
        },
        PlanRow {
            case: "an inclusive upper bound",
            statement: fetching(BY_SCORE, &format!("WHERE pk = '{PARTITION}' AND score <= 20")),
            reported: vec!["b", "e", "c"],
            entries_read: 3,
            consistent_read: false,
        },
        PlanRow {
            case: "an equality on the sort key, which two entries share",
            statement: fetching(BY_SCORE, &format!("WHERE pk = '{PARTITION}' AND score = 10")),
            reported: vec!["b", "e"],
            entries_read: 2,
            consistent_read: false,
        },
        PlanRow {
            case: "a BETWEEN over it",
            statement: fetching(
                BY_SCORE,
                &format!("WHERE pk = '{PARTITION}' AND score BETWEEN 10 AND 20"),
            ),
            reported: vec!["b", "e", "c"],
            entries_read: 3,
            consistent_read: false,
        },
        PlanRow {
            case: "a begins_with over a string sort key",
            statement: fetching(
                BY_LABEL,
                &format!("WHERE pk = '{PARTITION}' AND begins_with(label, 'x')"),
            ),
            reported: vec!["a", "b", "e"],
            entries_read: 3,
            consistent_read: false,
        },
        PlanRow {
            case: "a lower bound on that string sort key",
            statement: fetching(BY_LABEL, &format!("WHERE pk = '{PARTITION}' AND label > 'xb'")),
            reported: vec!["e", "c", "d"],
            entries_read: 3,
            consistent_read: false,
        },
        PlanRow {
            // A predicate on an attribute that is no key of the source bounds no range of it:
            // every entry of the partition is read, and only then judged.
            case: "a bound on a non-key attribute, which narrows no read",
            statement: fetching(
                BY_SCORE,
                &format!("WHERE pk = '{PARTITION}' AND name = 'nc'"),
            ),
            reported: vec!["c"],
            entries_read: 5,
            consistent_read: false,
        },
        PlanRow {
            // `<>` is no key condition, so this states the same rows as the strict lower
            // bound above and is charged for the whole partition instead.
            case: "the sort key in a form no key condition takes",
            statement: fetching(
                BY_SCORE,
                &format!("WHERE pk = '{PARTITION}' AND score <> 10"),
            ),
            reported: vec!["c", "a", "d"],
            entries_read: 5,
            consistent_read: false,
        },
        PlanRow {
            // A bound narrows a PARTITION; with none pinned the plan walks the whole index,
            // so the bound is a predicate over everything it read.
            case: "a bound with no partition of the source pinned",
            statement: fetching(BY_SCORE, "WHERE score > 10"),
            reported: vec!["c", "a", "d"],
            entries_read: 5,
            consistent_read: false,
        },
    ]
}

#[tokio::test]
async fn a_select_reads_and_is_charged_for_the_range_of_its_source_its_clause_bounds() {
    let router = seeded().await;

    for row in plan_table() {
        let case = row.case;
        let rate = if row.consistent_read {
            READ_STRONG
        } else {
            READ_EVENTUAL
        };
        let answered = ok_case(
            &router,
            case,
            "ExecuteStatement",
            json!({
                "Statement": row.statement,
                "ConsistentRead": row.consistent_read,
                "ReturnConsumedCapacity": "INDEXES",
            }),
        )
        .await;
        let items = answered["Items"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            reported_keys(&items),
            row.reported,
            "case {case:?} ({}): expected the rows {:?}, got {answered}",
            row.statement,
            row.reported
        );
        // Each entry the plan read is fetched from the parent table for the attribute the
        // index does not project, and each fetch is a read of that item in its own right — so
        // the table's arm counts the entries the plan READ, whatever the predicate then kept.
        let expected_arm = row.entries_read as f64 * rate;
        assert_eq!(
            answered["ConsumedCapacity"]["Table"]["CapacityUnits"].as_f64(),
            Some(expected_arm),
            "case {case:?} ({}): the plan reads {} entries, so the table's arm carries \
             {expected_arm}, got {}",
            row.statement,
            row.entries_read,
            answered["ConsumedCapacity"]
        );
    }
}

#[tokio::test]
async fn a_bound_on_the_sources_key_changes_nothing_the_statement_reports() {
    let router = seeded().await;

    // Narrowing what the plan READS may not narrow what the statement ANSWERS: the bound is
    // part of the predicate every reported row satisfies either way, so the rows a bounded
    // read reports are exactly the rows the same predicate reports over the whole partition.
    for (case, bounded, unbounded) in [
        (
            "a strict lower bound against the same predicate over the whole partition",
            format!(
                "SELECT sk FROM \"{TABLE}\".\"{BY_SCORE}\" WHERE pk = '{PARTITION}' AND score > \
                 10"
            ),
            format!(
                "SELECT sk FROM \"{TABLE}\".\"{BY_SCORE}\" WHERE pk = '{PARTITION}' AND score \
                 <> 10"
            ),
        ),
        (
            "a BETWEEN against the pair of bounds it states",
            format!(
                "SELECT sk FROM \"{TABLE}\".\"{BY_SCORE}\" WHERE pk = '{PARTITION}' AND score \
                 BETWEEN 10 AND 20"
            ),
            format!(
                "SELECT sk FROM \"{TABLE}\".\"{BY_SCORE}\" WHERE pk = '{PARTITION}' AND NOT \
                 score > 20"
            ),
        ),
    ] {
        let narrowed = served(&router, case, &bounded).await;
        let whole = served(&router, case, &unbounded).await;
        assert_eq!(
            reported_keys(&narrowed),
            reported_keys(&whole),
            "case {case:?}: a bounded read answers the rows the predicate holds for, expected \
             {:?}, got {:?}",
            reported_keys(&whole),
            reported_keys(&narrowed)
        );
    }

    // Nothing above narrowed what the store holds: the stored item still carries every
    // attribute, the ones no index projects included.
    let (status, whole) = call(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": PARTITION}, "sk": {"S": "a"}}}),
    )
    .await;
    assert_eq!(
        (status, &whole["Item"]["extra"]),
        (200, &json!({"S": "ea"})),
        "case the stored item: an index read leaves it whole, got {status} with {whole}"
    );
}
