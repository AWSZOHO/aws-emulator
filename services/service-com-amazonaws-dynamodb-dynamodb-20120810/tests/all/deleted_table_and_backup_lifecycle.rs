// SPDX-License-Identifier: CC0-1.0

//! The END of the two lifecycles a client WAITS on: a deleted table, and a backup it means to
//! restore from.
//!
//! RULE pinned here: **a transition the clock owes is materialised by the next request that
//! reads the resource, so an accepted `DeleteTable` really removes the table — `DescribeTable`
//! then answers `ResourceNotFoundException`, item calls on the name are refused and the name
//! is absent from `ListTables` — and a `CreateBackup` really settles, so `DescribeBackup` and
//! `ListBackups` both report `AVAILABLE` and the backup can be restored from.** Both are
//! waited for by POLLING the reader under a generous deadline, never by sleeping a fixed time:
//! what the rule is about is that the wait ENDS, which is what every SDK waiter
//! (`table_not_exists`, a backup-available poll) needs.

use serde_json::{json, Value};

use crate::emulator::{
    call, describe_when_active, emulator, error_code, ok, ACTIVE_DEADLINE, POLL_INTERVAL,
};

/// The item every row of the deleted-table test stores before the delete, so the table the
/// delete removes is one that held data.
fn item() -> Value {
    json!({"pk": {"S": "stored"}, "v": {"S": "held"}})
}

/// Create one table — with a global secondary index where `indexed` — and wait for it to
/// serve.
async fn active_table(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    name: &str,
    indexed: bool,
) {
    let mut request = json!({
        "TableName": name,
        "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
        "AttributeDefinitions": [
            {"AttributeName": "pk", "AttributeType": "S"},
            {"AttributeName": "region", "AttributeType": "S"},
        ],
        "BillingMode": "PAY_PER_REQUEST",
    });
    if indexed {
        request["GlobalSecondaryIndexes"] = json!([{
            "IndexName": "by-region",
            "KeySchema": [{"AttributeName": "region", "KeyType": "HASH"}],
            "Projection": {"ProjectionType": "ALL"},
        }]);
    } else {
        request["AttributeDefinitions"] = json!([{"AttributeName": "pk", "AttributeType": "S"}]);
    }
    ok(router, "CreateTable", request).await;
    describe_when_active(router, case, name).await;
}

#[tokio::test]
async fn an_accepted_delete_removes_the_table_its_items_and_its_name() {
    let router = emulator();

    // The rows differ in what the deleted table carried: a plain table, and one with a
    // secondary index over it — "when you delete a table, any indexes on that table are also
    // deleted".
    for (case, name, indexed) in [
        ("a plain table", "DeletedPlain", false),
        ("a table with a secondary index", "DeletedIndexed", true),
    ] {
        active_table(&router, case, name, indexed).await;
        let mut stored = item();
        if indexed {
            stored["region"] = json!({"S": "eu"});
        }
        ok(
            &router,
            "PutItem",
            json!({"TableName": name, "Item": stored}),
        )
        .await;

        let accepted = ok(&router, "DeleteTable", json!({"TableName": name})).await;
        assert_eq!(
            accepted["TableDescription"]["TableStatus"],
            json!("DELETING"),
            "case {case:?}: the accepted delete reports the table DELETING, got {accepted}"
        );

        // The wait a client's `table_not_exists` waiter runs: look again until the table is
        // gone, bounded by a generous deadline rather than by a fixed sleep.
        let started = std::time::Instant::now();
        let mut last = Value::Null;
        let gone = loop {
            let (status, body) = call(&router, "DescribeTable", json!({"TableName": name})).await;
            if error_code(&body) == "ResourceNotFoundException" {
                break true;
            }
            assert_eq!(
                status, 200,
                "case {case:?}: a table still being deleted is described, got {status} with {body}"
            );
            if started.elapsed() >= ACTIVE_DEADLINE {
                break false;
            }
            last = body;
            tokio::time::sleep(POLL_INTERVAL).await;
        };
        assert!(
            gone,
            "case {case:?}: the accepted delete must complete within {ACTIVE_DEADLINE:?}, last \
             {last}"
        );

        // ...and the name really holds nothing: an item call on it is refused, and the
        // listing no longer carries it.
        let (status, refused) = call(
            &router,
            "GetItem",
            json!({"TableName": name, "Key": {"pk": {"S": "stored"}}, "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: an item call on the deleted name is refused, got {status} with \
             {refused}"
        );
        let listed = ok(&router, "ListTables", json!({})).await;
        let names: Vec<String> = listed["TableNames"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|held| held.as_str().unwrap_or_default().to_string())
            .collect();
        assert!(
            !names.contains(&name.to_string()),
            "case {case:?}: the deleted name is absent from the listing, got {names:?}"
        );
    }
}

#[tokio::test]
async fn a_created_backup_settles_available_for_both_of_its_readers() {
    let router = emulator();
    let name = "BackedUpTable";
    active_table(&router, "the backed-up table", name, false).await;
    ok(
        &router,
        "PutItem",
        json!({"TableName": name, "Item": item()}),
    )
    .await;
    let created = ok(
        &router,
        "CreateBackup",
        json!({"TableName": name, "BackupName": "SettlingBackup"}),
    )
    .await;
    let arn = created["BackupDetails"]["BackupArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateBackup mints a BackupArn, got {created}"))
        .to_string();
    assert_eq!(
        created["BackupDetails"]["BackupStatus"],
        json!("CREATING"),
        "the accepted create reports the backup being taken, got {created}"
    );

    // The wait a client runs before restoring: look again until the backup can be restored
    // from, bounded by a generous deadline.
    let started = std::time::Instant::now();
    let mut last = Value::Null;
    let available = loop {
        let described = ok(&router, "DescribeBackup", json!({"BackupArn": arn.clone()})).await;
        if described["BackupDescription"]["BackupDetails"]["BackupStatus"] == json!("AVAILABLE") {
            break Some(described);
        }
        if started.elapsed() >= ACTIVE_DEADLINE {
            break None;
        }
        last = described;
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    let available = available.unwrap_or_else(|| {
        panic!("the backup must become AVAILABLE within {ACTIVE_DEADLINE:?}, last {last}")
    });
    let details = &available["BackupDescription"]["BackupDetails"];
    assert!(
        details["BackupSizeBytes"].as_i64().is_some()
            && details["BackupCreationDateTime"].as_f64().is_some(),
        "the settled backup reports its size and the instant it was requested, got {available}"
    );

    // Both readers report the same settled status, so a client filtering a listing for
    // restorable backups finds this one...
    let listed = ok(&router, "ListBackups", json!({"TableName": name})).await;
    let listed_status = listed["BackupSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .find(|summary| summary["BackupArn"].as_str() == Some(arn.as_str()))
        .map(|summary| summary["BackupStatus"].clone())
        .unwrap_or(Value::Null);
    assert_eq!(
        listed_status,
        json!("AVAILABLE"),
        "the listing reports the same settled status, got {listed}"
    );

    // ...and it really can be restored from: the restored table holds the item the source
    // table held when the backup was taken.
    ok(
        &router,
        "RestoreTableFromBackup",
        json!({"TargetTableName": "RestoredFromSettled", "BackupArn": arn}),
    )
    .await;
    describe_when_active(&router, "the restored table", "RestoredFromSettled").await;
    let read = ok(
        &router,
        "GetItem",
        json!({
            "TableName": "RestoredFromSettled",
            "Key": {"pk": {"S": "stored"}},
            "ConsistentRead": true,
        }),
    )
    .await;
    assert_eq!(
        read["Item"]["v"],
        json!({"S": "held"}),
        "the restored table holds the backup's item, got {read}"
    );
}
