// SPDX-License-Identifier: CC0-1.0

//! `CreatePartitionIndex` over the IDENTITY an index of a table has: its `IndexName`, and
//! the keys it indexes.
//!
//! RULE: a registration whose index the table ALREADY holds is refused with 400
//! `AlreadyExistsException` naming the index that is already there and which of the two
//! things the collision is on — the submitted name (`already exists with the same name.`) or
//! the submitted keys under another name (`already exists with the same keys.`) — and
//! nothing is registered for it, so a later `GetPartitionIndexes` reports only the index the
//! table had.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, and the table is
//! staged and read back through the same helpers the other partition-index suites use
//! ([`crate::partition_indexes`]), so what is asserted is HTTP behaviour over one read.
//!
//! The rows differ along what the rule generalises over: which of the two collisions the
//! registration is refused for, how many keys the held index carries, whether the held index
//! was registered with the table or on the stored table, and — for a registration the table
//! CAN take — a key list that differs from a held one by its order alone.

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::service::partition_indexes::messages as index_messages;
use smithy_server_runtime::MultiServiceRouter;

use crate::partition_indexes::{create_indexed_table, get_indexes, reported, ReportedIndex};
use crate::wire::{call, emulator, error_code, error_message, ACCOUNT_ID};

/// The partition keys every table in this suite declares, which is what the key lists below
/// index.
fn partition_keys() -> Value {
    json!([
        { "Name": "region", "Type": "string" },
        { "Name": "dt", "Type": "string" },
        { "Name": "shard", "Type": "int" }
    ])
}

/// Register one index on `table`, answering the HTTP status and body.
async fn register(
    router: &MultiServiceRouter,
    database: &str,
    index_name: &str,
    keys: &[&str],
) -> (u16, Value) {
    call(
        router,
        "CreatePartitionIndex",
        &json!({
            "CatalogId": ACCOUNT_ID,
            "DatabaseName": database,
            "TableName": "events",
            "PartitionIndex": { "IndexName": index_name, "Keys": keys }
        }),
    )
    .await
}

/// One row of the collision table.
struct Collision {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// The index the table is CREATED with, as `CreateTable$PartitionIndexes`, or `None`
    /// when the held index is registered on the stored table instead.
    with_table: Option<Value>,
    /// The index the table holds: its name and the keys it indexes.
    held: (&'static str, &'static [&'static str]),
    /// The name and keys the second registration submits.
    submitted: (&'static str, &'static [&'static str]),
    /// The `Message` the refusal must carry, built from the index the table holds and the
    /// one the request named.
    expected: fn(held: &str, submitted: &str) -> String,
}

/// The table of collisions: a name the table already holds an index under, and a key list it
/// already holds one over.
fn collisions() -> Vec<Collision> {
    vec![
        Collision {
            case: "the submitted name, over the same keys",
            with_table: None,
            held: ("by_region_code", &["region"]),
            submitted: ("by_region_code", &["region"]),
            expected: |_held, submitted| index_messages::index_name_already_exists(submitted),
        },
        Collision {
            case: "the submitted name, over other keys",
            with_table: None,
            held: ("by_region_code", &["region"]),
            submitted: ("by_region_code", &["dt"]),
            expected: |_held, submitted| index_messages::index_name_already_exists(submitted),
        },
        Collision {
            case: "the submitted name of an index the table's own create registered",
            with_table: Some(json!([ { "IndexName": "by_region_code", "Keys": [ "region" ] } ])),
            held: ("by_region_code", &["region"]),
            submitted: ("by_region_code", &["region", "dt"]),
            expected: |_held, submitted| index_messages::index_name_already_exists(submitted),
        },
        Collision {
            case: "a new name over the keys of a held single-key index",
            with_table: None,
            held: ("by_region_code", &["region"]),
            submitted: ("by_region", &["region"]),
            expected: |held, _submitted| index_messages::index_keys_already_exists(held),
        },
        Collision {
            case: "a new name over the keys of a held two-key index",
            with_table: None,
            held: ("by_region_and_day", &["region", "dt"]),
            submitted: ("by_day_in_region", &["region", "dt"]),
            expected: |held, _submitted| index_messages::index_keys_already_exists(held),
        },
        Collision {
            case: "a new name over the keys of an index the table's own create registered",
            with_table: Some(json!([
                { "IndexName": "by_shard_in_region", "Keys": [ "region", "shard" ] }
            ])),
            held: ("by_shard_in_region", &["region", "shard"]),
            submitted: ("by_region_shard", &["region", "shard"]),
            expected: |held, _submitted| index_messages::index_keys_already_exists(held),
        },
    ]
}

/// The rule: each collision is refused with `AlreadyExistsException` naming the index the
/// table already holds, and the table is left holding exactly that one index.
#[tokio::test]
async fn a_registration_of_an_index_the_table_already_holds_is_refused() {
    let router = emulator();
    for (row, case) in collisions().iter().enumerate() {
        let database = format!("dup_identity_db_{row}");
        let label = case.case;
        let (status, body) = create_indexed_table(
            &router,
            &database,
            "events",
            &partition_keys(),
            case.with_table.as_ref(),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {label}: the table must be created, got {status} with {body}"
        );
        if case.with_table.is_none() {
            let (status, body) = register(&router, &database, case.held.0, case.held.1).await;
            assert_eq!(
                status, 200,
                "case {label}: the first registration must be served, got {status} with {body}"
            );
        }

        let (status, body) = register(&router, &database, case.submitted.0, case.submitted.1).await;
        assert_eq!(
            status, 400,
            "case {label}: the colliding registration must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("AlreadyExistsException"),
            "case {label}: expected AlreadyExistsException, got {} in {body}",
            error_code(&body)
        );
        let expected = (case.expected)(case.held.0, case.submitted.0);
        assert_eq!(
            error_message(&body),
            expected,
            "case {label}: expected {expected:?}, got {:?}",
            error_message(&body)
        );

        // The refused registration wrote nothing: the read reports the one index the table
        // held, with the keys THAT index names.
        let (status, read) = get_indexes(&router, &database, "events", None).await;
        assert_eq!(
            status, 200,
            "case {label}: the read must be served, got {status} with {read}"
        );
        let names: Vec<String> = reported(&read)
            .into_iter()
            .map(|(name, _, _): ReportedIndex| name)
            .collect();
        assert_eq!(
            names,
            vec![case.held.0.to_string()],
            "case {label}: the table must hold only the index it had, got {read}"
        );
        let keys: Vec<String> = reported(&read)
            .into_iter()
            .flat_map(|(_, keys, _)| keys.into_iter().map(|(name, _)| name))
            .collect();
        assert_eq!(
            keys,
            case.held
                .1
                .iter()
                .map(|key| (*key).to_string())
                .collect::<Vec<String>>(),
            "case {label}: the held index must keep its own keys, got {read}"
        );
    }
}

/// The other half of the rule: keys are an index's identity as the SEQUENCE they are, so a
/// registration over the same keys in another order is an index of its own and is served —
/// and both indexes are then reported.
#[tokio::test]
async fn an_index_over_the_same_keys_in_another_order_is_another_index() {
    let router = emulator();
    let (status, body) =
        create_indexed_table(&router, "key_order_db", "events", &partition_keys(), None).await;
    assert_eq!(
        status, 200,
        "the table must be created, got {status} with {body}"
    );

    let (status, body) = register(&router, "key_order_db", "region_then_day", &["region", "dt"]).await;
    assert_eq!(
        status, 200,
        "the first registration must be served, got {status} with {body}"
    );
    let (status, body) = register(&router, "key_order_db", "day_then_region", &["dt", "region"]).await;
    assert_eq!(
        status, 200,
        "an index over the same keys in another order must be served, got {status} with {body}"
    );

    let (status, read) = get_indexes(&router, "key_order_db", "events", None).await;
    assert_eq!(
        status, 200,
        "the read must be served, got {status} with {read}"
    );
    let reported_keys: Vec<(String, Vec<String>)> = reported(&read)
        .into_iter()
        .map(|(name, keys, _)| (name, keys.into_iter().map(|(key, _)| key).collect()))
        .collect();
    assert_eq!(
        reported_keys,
        vec![
            (
                "day_then_region".to_string(),
                vec!["dt".to_string(), "region".to_string()]
            ),
            (
                "region_then_day".to_string(),
                vec!["region".to_string(), "dt".to_string()]
            ),
        ],
        "both indexes must be reported, each with its own key order, got {read}"
    );
}
