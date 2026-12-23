// SPDX-License-Identifier: CC0-1.0

//! The two lifecycle polls a client makes against the emulator a customer STARTS: the
//! deleted table, and the backup it means to restore from.
//!
//! RULE (the service crate's
//! `tests/all/polled_transitions_settle_for_the_reader.rs` owns it and spans the shapes):
//! **the reporting operation a client polls answers once the transition the clock already
//! owes has fallen due**, so a client that sends its next probe straight away still observes
//! the terminal state — `DescribeTable` the `ResourceNotFoundException` a completed delete is
//! observed by, and `DescribeBackup` the `AVAILABLE` a restore needs.
//!
//! What is this suite's own is the PROCESS: the built binary on its own port, with request
//! authentication on, reached over TLS with SigV4-signed calls, where the wait the reader
//! makes is a real one on the server's own runtime rather than an in-process await. The waits
//! are on the CONDITION, never on the wall clock.

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::Started;

/// The table this suite creates, deletes and backs up.
const TABLE: &str = "started-polled-lifecycle-table";

/// One DynamoDB call over the started emulator's TLS endpoint, as its status and the JSON it
/// answered.
fn dynamodb(emulator: &Started, operation: &str, body: &Value) -> (u16, Value) {
    let (status, answered) = emulator.rpc(
        "dynamodb",
        &format!("DynamoDB_20120810.{operation}"),
        "application/x-amz-json-1.0",
        body,
    );
    let parsed = serde_json::from_str(&answered).unwrap_or(Value::Null);
    (status, parsed)
}

/// The same call, which must be served.
fn served(emulator: &Started, operation: &str, body: &Value) -> Value {
    let (status, answered) = dynamodb(emulator, operation, body);
    assert_eq!(
        status, 200,
        "{operation} must be served, got HTTP {status} with {answered}; the emulator's log:\n{}",
        emulator.log()
    );
    answered
}

#[test]
fn a_started_emulator_answers_the_delete_and_the_backup_polls_once_they_are_due() {
    let emulator = Started::start();
    let create = json!({
        "TableName": TABLE,
        "KeySchema": [{ "AttributeName": "id", "KeyType": "HASH" }],
        "AttributeDefinitions": [{ "AttributeName": "id", "AttributeType": "S" }],
        "BillingMode": "PAY_PER_REQUEST",
    });
    served(&emulator, "CreateTable", &create);
    let settled = served(&emulator, "DescribeTable", &json!({ "TableName": TABLE }));
    assert_eq!(
        settled["Table"]["TableStatus"],
        json!("ACTIVE"),
        "the first poll after the create must report the table ACTIVE, got {settled}"
    );
    served(
        &emulator,
        "PutItem",
        &json!({ "TableName": TABLE, "Item": { "id": { "S": "held" } } }),
    );

    // The backup a client takes before tearing the table down: the create reports it being
    // taken, and the first poll reports it available to restore from.
    let created = served(
        &emulator,
        "CreateBackup",
        &json!({ "TableName": TABLE, "BackupName": "started-polled-backup" }),
    );
    let arn = created["BackupDetails"]["BackupArn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateBackup mints a BackupArn, got {created}"))
        .to_string();
    assert_eq!(
        created["BackupDetails"]["BackupStatus"],
        json!("CREATING"),
        "the accepted create reports the backup being taken, got {created}"
    );
    let described = served(&emulator, "DescribeBackup", &json!({ "BackupArn": arn }));
    assert_eq!(
        described["BackupDescription"]["BackupDetails"]["BackupStatus"],
        json!("AVAILABLE"),
        "the first poll after the create must report the backup AVAILABLE, got {described}; the \
         emulator's log:\n{}",
        emulator.log()
    );

    // ...and the teardown a `table_not_exists` waiter runs: the accepted delete reports the
    // table DELETING, and the first poll after it reports the table gone.
    let accepted = served(&emulator, "DeleteTable", &json!({ "TableName": TABLE }));
    assert_eq!(
        accepted["TableDescription"]["TableStatus"],
        json!("DELETING"),
        "the accepted delete reports the table DELETING, got {accepted}"
    );
    let (status, polled) = dynamodb(&emulator, "DescribeTable", &json!({ "TableName": TABLE }));
    assert_eq!(
        (
            status,
            polled["__type"].as_str().unwrap_or_default().to_string(),
            polled["message"].as_str().unwrap_or_default().to_string(),
        ),
        (
            400,
            "com.amazonaws.dynamodb.v20120810#ResourceNotFoundException".to_string(),
            format!("Requested resource not found: Table: {TABLE} not found"),
        ),
        "the first poll after the delete must report the table gone, got HTTP {status} with \
         {polled}; the emulator's log:\n{}",
        emulator.log()
    );
}
