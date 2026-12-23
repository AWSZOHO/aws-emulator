// SPDX-License-Identifier: CC0-1.0

//! What a request that reaches an item a TRANSACTION is committing is answered.
//!
//! The rule: a transactional write takes the items it is going to write for the length of
//! its commit, and a request that reaches one of them while it is in flight is refused for
//! that — a single-item write with `TransactionConflictException`, "operation was rejected
//! because there is an ongoing transaction for the item", and another transaction with
//! `TransactionCanceledException`, since "there is an ongoing TransactWriteItems operation
//! that conflicts with a concurrent TransactWriteItems request. In this case the
//! TransactWriteItems operation fails with a TransactionCanceledException" (that error's own
//! doc). A cancelled transaction applies NOTHING: its `CancellationReasons` name the held
//! item with the documented `TransactionConflict` code and every other action with the null
//! code, and the items it would have written are exactly as they were.
//!
//! Asserted over the surfaces a write arrives on — the item API's put, update and delete,
//! the classic transaction and the PartiQL one — and over an item NO transaction is
//! committing, which is served. The two calls of each row are driven CONCURRENTLY against
//! one emulator (`tokio::join!`), which is what puts the second one inside the first's
//! commit; nothing here measures the wall clock.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

use service_com_amazonaws_dynamodb_dynamodb_20120810::state::TRANSACTION_ONGOING_MESSAGE;

/// The table every case writes to, waited for the way a client waits.
async fn conflict_table(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
}

/// The transaction every row races: one `Put` of `key`, which is the item it holds.
fn transaction(table: &str, key: &str, value: &str) -> Value {
    json!({
        "TransactItems": [{
            "Put": {
                "TableName": table,
                "Item": {"pk": {"S": key}, "v": {"S": value}},
            },
        }],
    })
}

/// The item stored at `key`, or `Value::Null` where the key holds none.
async fn stored(router: &MultiServiceRouter, table: &str, key: &str) -> Value {
    ok(
        router,
        "GetItem",
        json!({
            "TableName": table,
            "Key": {"pk": {"S": key}},
            "ConsistentRead": true,
        }),
    )
    .await["Item"]
        .clone()
}

#[tokio::test]
async fn a_single_item_write_racing_a_transaction_is_refused_for_the_ongoing_transaction() {
    let router = emulator();
    let table = "RacedItems";
    conflict_table(&router, table).await;

    // Rows: the single-item write that races the transaction, over the three verbs the item
    // API writes with, each held to the same rule — and the same write aimed at ANOTHER
    // item, which no transaction is committing and which is therefore served.
    let rows: [(&str, &str, Value); 3] = [
        (
            "a put racing the transaction",
            "PutItem",
            json!({"Item": {"pk": {"S": "held"}, "v": {"S": "racer"}}}),
        ),
        (
            "an update racing the transaction",
            "UpdateItem",
            json!({
                "Key": {"pk": {"S": "held"}},
                "UpdateExpression": "SET #v = :v",
                "ExpressionAttributeNames": {"#v": "v"},
                "ExpressionAttributeValues": {":v": {"S": "racer"}},
            }),
        ),
        (
            "a delete racing the transaction",
            "DeleteItem",
            json!({"Key": {"pk": {"S": "held"}}}),
        ),
    ];

    for (case, operation, body) in rows {
        let mut racing = body.clone();
        racing["TableName"] = json!(table);
        // The transaction and the racing write go out together: the transaction takes the
        // item, and the write reaches it while the transaction is still committing.
        let (committed, raced) = tokio::join!(
            call(&router, "TransactWriteItems", transaction(table, "held", case)),
            call(&router, operation, racing),
        );
        assert_eq!(
            committed.0, 200,
            "case {case:?}: the transaction itself commits, got {} with {}",
            committed.0, committed.1
        );
        assert_eq!(
            (raced.0, error_code(&raced.1).as_str(), message(&raced.1)),
            (
                400,
                "TransactionConflictException",
                TRANSACTION_ONGOING_MESSAGE.to_string()
            ),
            "case {case:?}: a write that reaches an item a transaction is committing is \
             refused for that transaction, got {} with {}",
            raced.0,
            raced.1
        );
        // The transaction's own write is what stands at the key: the refused racer did
        // nothing at all.
        assert_eq!(
            stored(&router, table, "held").await,
            json!({"pk": {"S": "held"}, "v": {"S": case}}),
            "case {case:?}: the item carries what the transaction wrote, not the racer's value"
        );

        // ...and the same write aimed at an item the transaction never names is served while
        // that transaction is in flight: what is refused is the ITEM being held, not writing
        // at all.
        let mut elsewhere = body.clone();
        elsewhere["TableName"] = json!(table);
        elsewhere["Key"] = json!({"pk": {"S": "free"}});
        if elsewhere.get("Item").is_some() {
            elsewhere["Item"] = json!({"pk": {"S": "free"}, "v": {"S": "racer"}});
            elsewhere.as_object_mut().map(|body| body.remove("Key"));
        }
        let (_, free) = tokio::join!(
            call(&router, "TransactWriteItems", transaction(table, "held", case)),
            call(&router, operation, elsewhere),
        );
        assert_eq!(
            free.0, 200,
            "case {case:?}: a write of an item no transaction is committing is served, got {} \
             with {}",
            free.0, free.1
        );
    }
}

#[tokio::test]
async fn a_transaction_losing_to_a_concurrent_one_writes_none_of_its_actions() {
    let router = emulator();
    let table = "RacedTransactions";
    conflict_table(&router, table).await;

    // Two transactions over the same item, sent together. One commits; the other is
    // cancelled for the item the first is holding, and the second action it carries — an
    // item nothing else touches — is not written either, because a cancelled transaction
    // applies nothing.
    let losing = json!({
        "TransactItems": [
            {"Put": {"TableName": table, "Item": {"pk": {"S": "shared"}, "v": {"S": "loser"}}}},
            {"Put": {"TableName": table, "Item": {"pk": {"S": "bystander"}, "v": {"S": "loser"}}}},
        ],
    });
    let (first, second) = tokio::join!(
        call(&router, "TransactWriteItems", transaction(table, "shared", "winner")),
        call(&router, "TransactWriteItems", losing),
    );
    assert_eq!(
        first.0, 200,
        "case \"two transactions over one item\": the first commits, got {} with {}",
        first.0, first.1
    );
    assert_eq!(
        (second.0, error_code(&second.1).as_str()),
        (400, "TransactionCanceledException"),
        "case \"two transactions over one item\": the second is cancelled for the ongoing \
         transaction, got {} with {}",
        second.0,
        second.1
    );
    let reasons: Vec<(String, String)> = second.1["CancellationReasons"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|reason| {
            (
                reason["Code"].as_str().unwrap_or_default().to_string(),
                reason["Message"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    assert_eq!(
        reasons,
        vec![
            (
                "TransactionConflict".to_string(),
                TRANSACTION_ONGOING_MESSAGE.to_string()
            ),
            (String::from("None"), String::new()),
        ],
        "case \"two transactions over one item\": the held item's action reports the conflict \
         and the other reports the null code, got {reasons:?} from {}",
        second.1
    );
    assert_eq!(
        message(&second.1),
        "Transaction cancelled, please refer cancellation reasons for specific reasons \
         [TransactionConflict, None]",
        "case \"two transactions over one item\": the message lists the reason codes in \
         request order, got {}",
        message(&second.1)
    );
    // Nothing of the cancelled transaction landed: the shared item carries the winner's
    // value and the bystander was never written at all.
    assert_eq!(
        stored(&router, table, "shared").await,
        json!({"pk": {"S": "shared"}, "v": {"S": "winner"}}),
        "case \"two transactions over one item\": the committing transaction's value stands"
    );
    assert_eq!(
        stored(&router, table, "bystander").await,
        Value::Null,
        "case \"two transactions over one item\": a cancelled transaction writes none of its \
         actions, so the bystander item does not exist"
    );
}

#[tokio::test]
async fn a_partiql_transaction_losing_to_a_concurrent_one_writes_none_of_its_statements() {
    let router = emulator();
    let table = "RacedStatements";
    conflict_table(&router, table).await;

    // The same rule over the PartiQL surface: `ExecuteTransaction` is a transactional write
    // like any other, so the one that reaches an item another transaction is committing is
    // cancelled and writes nothing.
    let winner = json!({
        "TransactStatements": [{
            "Statement": format!("INSERT INTO \"{table}\" VALUE {{'pk': 'shared', 'v': 'winner'}}"),
        }],
    });
    let loser = json!({
        "TransactStatements": [
            {
                "Statement": format!(
                    "INSERT INTO \"{table}\" VALUE {{'pk': 'shared', 'v': 'loser'}}"
                ),
            },
            {
                "Statement": format!(
                    "INSERT INTO \"{table}\" VALUE {{'pk': 'bystander', 'v': 'loser'}}"
                ),
            },
        ],
    });
    let (first, second) = tokio::join!(
        call(&router, "ExecuteTransaction", winner),
        call(&router, "ExecuteTransaction", loser),
    );
    assert_eq!(
        first.0, 200,
        "case \"two PartiQL transactions over one item\": the first commits, got {} with {}",
        first.0, first.1
    );
    assert_eq!(
        (second.0, error_code(&second.1).as_str()),
        (400, "TransactionCanceledException"),
        "case \"two PartiQL transactions over one item\": the second is cancelled for the \
         ongoing transaction, got {} with {}",
        second.0,
        second.1
    );
    assert_eq!(
        second.1["CancellationReasons"][0]["Code"],
        json!("TransactionConflict"),
        "case \"two PartiQL transactions over one item\": the statement that reached the held \
         item reports the conflict, got {}",
        second.1
    );
    assert_eq!(
        stored(&router, table, "bystander").await,
        Value::Null,
        "case \"two PartiQL transactions over one item\": none of the cancelled transaction's \
         statements is applied"
    );
}
