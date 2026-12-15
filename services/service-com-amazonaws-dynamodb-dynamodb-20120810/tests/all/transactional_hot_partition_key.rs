// SPDX-License-Identifier: CC0-1.0

//! That a TRANSACTIONAL write is held to the per-partition-key ceiling the item API is held
//! to, and draws the same credit — driven end to end over the wire.
//!
//! RULE: "a single partition can support a maximum of 3,000 read capacity units or 1,000
//! write capacity units" (DynamoDB Developer Guide, "Designing partition keys to distribute
//! your workload evenly") and every item that shares a partition key value lives in one
//! partition, so the writes aimed at ONE partition key value are bounded by that partition
//! whatever capacity their table has — whichever surface they arrive on. A write past that
//! ceiling is refused 400 `ProvisionedThroughputExceededException` (a modelled error of
//! `TransactWriteItems` and `ExecuteTransaction`:
//! `smithy_query(query="operation",operation="TransactWriteItems")`) carrying one
//! `ThrottlingReasons` entry whose `reason` is `TableWriteKeyRangeThroughputExceeded` —
//! "the request rate directed at a specific partition key value has exceeded the internal
//! partition-level throughput limits" — and whose `resource` is that table's ARN
//! (`smithy_query(query="shape",shape="ThrottlingReason")`), and it leaves nothing behind.
//! The same load spread over distinct partition key values draws on a budget per key and is
//! admitted whole.
//!
//! `hot_partition_key_write_rate.rs` pins that rule on the item API's own surfaces. The rows
//! here span the TRANSACTIONAL surfaces — the item transaction and the PartiQL one — because
//! the ceiling belongs to the storage layer and not to the surface a write arrives on, and
//! each row ends by driving a single-item `PutItem` at the same key, which the transactional
//! writes must have drawn the credit of.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok, REGION};

/// The sentence a request past a ceiling nothing was provisioned away from is refused with:
/// the service is scaling to meet the offered rate, so the caller's answer is to retry and
/// to look at its key design.
const CURRENT_CAPACITY_EXCEEDED: &str = "Throughput exceeds the current capacity of your table \
                                        or index. DynamoDB is automatically scaling your table \
                                        or index so please try again shortly. If exceptions \
                                        persist, check if you have a hot key.";

/// The `ThrottlingReason$reason` the per-partition-key ceiling bounds with.
const KEY_RANGE: &str = "TableWriteKeyRangeThroughputExceeded";

/// The write units every table here is provisioned for: far more than any arm below offers,
/// so the ceiling that binds is the partition's and never the table's.
const WRITE_UNITS: i64 = 20_000;

/// The read capacity beside it, so the reads that check what landed meet no ceiling.
const READ_UNITS: i64 = 4_000;

/// How large each written item is. "One write request unit represents one write for an item
/// up to 1 KB in size", so one item of this size costs a few hundred of the thousand write
/// units a partition serves per second, and the actions of one call aimed at a single key
/// ask that partition for more than its whole credit.
const PAYLOAD_BYTES: usize = 300 * 1024;

/// How many items one call of an arm writes.
const ACTIONS: usize = 3;

/// How many calls the spread arm makes, each on partition key values of its own.
const SPREAD_CALLS: usize = 2;

/// How many calls the hot arm offers before it gives up waiting for the ceiling's refusal:
/// generous, because what is under test is that the arm ENDS on that refusal and not how
/// many calls the key's own credit covers first.
const HOT_CALLS: usize = 6;

/// The ARN a throttling reason names the table it bound on by.
fn arn_of(table: &str) -> String {
    engine::emulator_arn("dynamodb", REGION, &format!("table/{table}"))
}

/// One transactional surface: the operation and the body that writes `keys` through it.
type Surface = fn(&str, &[(String, String)], &str) -> (&'static str, Value);

/// The item API's transaction, one `Put` per key.
fn item_transaction(table: &str, keys: &[(String, String)], payload: &str) -> (&'static str, Value) {
    let actions: Vec<Value> = keys
        .iter()
        .map(|(partition, sort)| {
            json!({"Put": {"TableName": table, "Item": {
                "pk": {"S": partition},
                "sk": {"S": sort},
                "p": {"S": payload},
            }}})
        })
        .collect();
    ("TransactWriteItems", json!({"TransactItems": actions}))
}

/// The PartiQL transaction, one `INSERT` per key.
fn partiql_transaction(
    table: &str,
    keys: &[(String, String)],
    payload: &str,
) -> (&'static str, Value) {
    let statements: Vec<Value> = keys
        .iter()
        .map(|(partition, sort)| {
            json!({
                "Statement": format!(
                    "INSERT INTO \"{table}\" VALUE {{'pk': ?, 'sk': ?, 'p': ?}}"
                ),
                "Parameters": [{"S": partition}, {"S": sort}, {"S": payload}],
            })
        })
        .collect();
    (
        "ExecuteTransaction",
        json!({"TransactStatements": statements}),
    )
}

/// The rows: every surface a transactional write arrives on.
const SURFACES: &[(&str, Surface)] = &[
    ("the item API's transaction", item_transaction),
    ("the PartiQL transaction", partiql_transaction),
];

/// Create a table provisioned far above what the arms offer and poll out the `CREATING`
/// span the clock owes it.
async fn ample_table(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"},
                          {"AttributeName": "sk", "KeyType": "RANGE"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"},
                                     {"AttributeName": "sk", "AttributeType": "S"}],
            "BillingMode": "PROVISIONED",
            "ProvisionedThroughput": {"ReadCapacityUnits": READ_UNITS,
                                      "WriteCapacityUnits": WRITE_UNITS},
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
}

/// Whether a strongly consistent read finds an item at `key`.
async fn stored(router: &MultiServiceRouter, table: &str, key: &(String, String)) -> bool {
    let read = ok(
        router,
        "GetItem",
        json!({"TableName": table,
               "Key": {"pk": {"S": key.0}, "sk": {"S": key.1}},
               "ConsistentRead": true}),
    )
    .await;
    read.get("Item").is_some()
}

#[tokio::test]
async fn a_transaction_is_held_to_the_ceiling_of_the_partition_its_keys_live_in() {
    let payload = "x".repeat(PAYLOAD_BYTES);
    for (at, (case, surface)) in SURFACES.iter().enumerate() {
        let router = emulator();
        let table = format!("TxHotKey{at}");
        ample_table(&router, &table).await;

        // The SPREAD arm: the same load, every call on partition key values of its own,
        // each drawing on a budget of its own.
        for round in 0..SPREAD_CALLS {
            let keys: Vec<(String, String)> = (0..ACTIONS)
                .map(|slot| (format!("spread-{round}-{slot}"), "s0".to_string()))
                .collect();
            let (operation, request) = surface(&table, &keys, &payload);
            let (status, answered) = call(&router, operation, request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the load spread over distinct partition keys is admitted \
                 whole, got {status} with {answered} on call {round}"
            );
            for key in &keys {
                assert!(
                    stored(&router, &table, key).await,
                    "case {case:?}: every admitted write is stored, but {key:?} is not there"
                );
            }
        }

        // The HOT arm: the same load, every write aimed at ONE partition key value.
        let mut served = 0_usize;
        let mut refusal: Option<(u16, String, String, Value)> = None;
        let mut withheld: Vec<(String, String)> = Vec::new();
        for round in 0..HOT_CALLS {
            let keys: Vec<(String, String)> = (0..ACTIONS)
                .map(|slot| ("hot".to_string(), format!("r{round}x{slot}")))
                .collect();
            let (operation, request) = surface(&table, &keys, &payload);
            let (status, answered) = call(&router, operation, request).await;
            if status == 200 {
                served += 1;
                continue;
            }
            refusal = Some((
                status,
                error_code(&answered),
                message(&answered),
                answered["ThrottlingReasons"].clone(),
            ));
            withheld = keys;
            break;
        }
        assert!(
            served >= 1,
            "case {case:?}: the credit behind a key nothing has written to admits the first \
             call, got {served} served"
        );
        assert_eq!(
            refusal,
            Some((
                400,
                "ProvisionedThroughputExceededException".to_string(),
                CURRENT_CAPACITY_EXCEEDED.to_string(),
                json!([{"reason": KEY_RANGE, "resource": arn_of(&table)}]),
            )),
            "case {case:?}: the arm must end on the partition ceiling's refusal within \
             {HOT_CALLS} calls, got {served} served and {refusal:?}"
        );
        // A refused transaction did no work: not one of its actions landed.
        for key in &withheld {
            assert!(
                !stored(&router, &table, key).await,
                "case {case:?}: the refused transaction stored nothing, but {key:?} is there"
            );
        }

        // ...and the credit the transactional writes drew is the key's OWN, so the item
        // API's write at that key meets the same ceiling, while a key nothing has written
        // to is served from its own budget.
        let (status, refused) = call(
            &router,
            "PutItem",
            json!({"TableName": &table,
                   "Item": {"pk": {"S": "hot"}, "sk": {"S": "probe"}, "p": {"S": &payload}}}),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), refused["ThrottlingReasons"].clone()),
            (
                400,
                "ProvisionedThroughputExceededException".to_string(),
                json!([{"reason": KEY_RANGE, "resource": arn_of(&table)}]),
            ),
            "case {case:?}: a single-item write at the key the transactions ran down meets \
             that key's ceiling, got {status} with {refused}"
        );
        let (status, served_cold) = call(
            &router,
            "PutItem",
            json!({"TableName": &table,
                   "Item": {"pk": {"S": "cold"}, "sk": {"S": "probe"}, "p": {"S": &payload}}}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the same table serves a write at a key nothing has touched, got \
             {status} with {served_cold}"
        );
    }
}
