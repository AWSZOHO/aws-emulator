// SPDX-License-Identifier: CC0-1.0

//! The unique rules a definition DEFERS the check of to the commit, over the real wire: the
//! constraint characteristics PostgreSQL's `CREATE TABLE` and `ALTER TABLE` take, when the
//! rule they govern is checked, and what a commit that finds a duplicate answers.
//!
//! Every call goes through the router, so routing, restJson1 deserialization, the handler and
//! serialization are all exercised; the client harness is the one `sql_data_api` builds.

use serde_json::json;

use crate::sql_data_api::{error_code, parameter, DataApi};

/// How the database states that a unique rule does not hold: its own sentence, naming the
/// constraint, under the SQLSTATE of a unique violation.
fn duplicate_key(constraint: &str) -> String {
    format!(
        "ERROR: duplicate key value violates unique constraint \"{constraint}\"; SQLState: 23505"
    )
}

/// Store the entry `entry_id` with the note `note` in the table under test, inside
/// `transaction` where one is given.
async fn store(api: &DataApi, transaction: Option<&str>, entry_id: i64, note: &str) -> (u16, serde_json::Value) {
    let mut members = json!({
        "sql": "INSERT INTO ledger_entries (entry_id, note) VALUES (:entry_id, :note)",
        "parameters": [
            parameter("entry_id", json!({"longValue": entry_id})),
            parameter("note", json!({"stringValue": note})),
        ],
    });
    if let Some(transaction) = transaction {
        members["transactionId"] = json!(transaction);
    }
    api.execute(members).await
}

/// How many entries the COMMITTED table holds.
async fn committed_entries(api: &DataApi) -> i64 {
    let counted = api
        .run(json!({"sql": "SELECT count(*) AS stored FROM ledger_entries"}))
        .await;
    counted["records"][0][0]["longValue"]
        .as_i64()
        .unwrap_or_else(|| panic!("the count is a number: {counted}"))
}

/// RULE: a unique rule declared `DEFERRABLE INITIALLY DEFERRED` has its check DEFERRED to the
/// end of the transaction, so a statement inside that transaction may leave a duplicate for a
/// later statement of it to take away, and the COMMIT is what checks it — failing with the
/// database's own duplicate-key error, naming the constraint, and leaving nothing of the
/// transaction persisted. Every other spelling of the characteristics clause leaves the check
/// where it was: after each statement.
///
/// The rows span the forms the rule is declared in — a named table constraint, an unnamed one
/// (reported under the name the database gives an unnamed key), one declared on the column
/// itself, and a primary key — and the three spellings whose check is IMMEDIATE: deferrable
/// but initially immediate, not deferrable, and no characteristics clause at all.
#[tokio::test]
async fn a_unique_rule_declared_deferred_is_checked_at_the_commit() {
    // (case, the table's definition, the name the violated rule is reported under, whether the
    //  definition defers the check to the commit)
    let rows: &[(&str, &str, &str, bool)] = &[
        (
            "a named rule deferred to the commit",
            "CREATE TABLE \"ledger_entries\" (\"entry_id\" INTEGER NOT NULL, \
             \"note\" TEXT NOT NULL, \
             CONSTRAINT ledger_entry_once UNIQUE (\"entry_id\") DEFERRABLE INITIALLY DEFERRED)",
            "ledger_entry_once",
            true,
        ),
        (
            "an unnamed rule deferred to the commit",
            "CREATE TABLE ledger_entries (entry_id INTEGER NOT NULL, note TEXT NOT NULL, \
             UNIQUE (entry_id) DEFERRABLE INITIALLY DEFERRED)",
            "ledger_entries_entry_id_key",
            true,
        ),
        (
            "a rule declared on the column itself",
            "CREATE TABLE ledger_entries (\
             entry_id INTEGER NOT NULL UNIQUE DEFERRABLE INITIALLY DEFERRED, \
             note TEXT NOT NULL)",
            "ledger_entries_entry_id_key",
            true,
        ),
        (
            "a primary key whose check is deferred",
            "CREATE TABLE ledger_entries (entry_id INTEGER, note TEXT NOT NULL, \
             CONSTRAINT ledger_entries_pkey PRIMARY KEY (entry_id) \
             DEFERRABLE INITIALLY DEFERRED)",
            "ledger_entries_pkey",
            true,
        ),
        (
            "a deferrable rule whose check starts immediate",
            "CREATE TABLE ledger_entries (entry_id INTEGER NOT NULL, note TEXT NOT NULL, \
             CONSTRAINT ledger_entry_once UNIQUE (entry_id) DEFERRABLE INITIALLY IMMEDIATE)",
            "ledger_entry_once",
            false,
        ),
        (
            "a rule declared not deferrable",
            "CREATE TABLE ledger_entries (entry_id INTEGER NOT NULL, note TEXT NOT NULL, \
             CONSTRAINT ledger_entry_once UNIQUE (entry_id) NOT DEFERRABLE)",
            "ledger_entry_once",
            false,
        ),
        (
            "a rule with no characteristics clause at all",
            "CREATE TABLE ledger_entries (entry_id INTEGER NOT NULL, note TEXT NOT NULL, \
             UNIQUE (entry_id))",
            "ledger_entries_entry_id_key",
            false,
        ),
    ];
    for (case, definition, constraint, defers) in rows {
        let api = DataApi::new();
        let (status, created) = api.execute(json!({"sql": definition})).await;
        assert_eq!(
            status, 200,
            "case {case}: the definition must be accepted, got {status} {created}"
        );

        let transaction = api.begin_transaction(None).await;
        let (status, first) = store(&api, Some(&transaction), 1, "first").await;
        assert_eq!(
            status, 200,
            "case {case}: the first entry must be stored, got {status} {first}"
        );
        let (status, second) = store(&api, Some(&transaction), 1, "second").await;
        if *defers {
            assert_eq!(
                status, 200,
                "case {case}: a duplicate inside the transaction must stand until the commit, \
                 got {status} {second}"
            );
            // Both rows are there for the transaction's own statements, which is what the
            // deferral is for.
            let inside = api
                .run(json!({
                    "transactionId": transaction,
                    "sql": "SELECT count(*) AS held FROM ledger_entries",
                }))
                .await;
            assert_eq!(
                inside["records"],
                json!([[{"longValue": 2}]]),
                "case {case}: the transaction must see both of its rows, got {inside}"
            );
            let (status, committed) = api.commit(&transaction).await;
            assert_eq!(
                (status, error_code(&committed), committed["message"].clone()),
                (400, "DatabaseErrorException", json!(duplicate_key(constraint))),
                "case {case}: expected 400 DatabaseErrorException and {:?}, got {status} \
                 {committed}",
                duplicate_key(constraint)
            );
        } else {
            assert_eq!(
                (status, error_code(&second)),
                (400, "DatabaseErrorException"),
                "case {case}: a rule checked after each statement must refuse the duplicate \
                 statement itself, got {status} {second}"
            );
            // A statement of the transaction failed, so the commit ends it and discards what
            // it wrote, which is the behaviour `refusal_classes` pins.
            let (status, committed) = api.commit(&transaction).await;
            assert_eq!(
                status, 200,
                "case {case}: the commit of a failed transaction ends it, got {status} \
                 {committed}"
            );
        }

        // Either way, nothing of the transaction persisted.
        let stored = committed_entries(&api).await;
        assert_eq!(
            stored, 0,
            "case {case}: nothing of the refused transaction may persist, got {stored} rows"
        );
    }
}

/// RULE: a transaction whose statements no longer leave a duplicate when it ENDS satisfies the
/// deferred rule, so its commit installs its writes — the deferral is what lets a client hold
/// a transient duplicate, not a rule that stops holding.
#[tokio::test]
async fn a_transaction_that_takes_the_duplicate_away_commits() {
    let api = DataApi::new();
    api.run(json!({
        "sql": "CREATE TABLE ledger_entries (entry_id INTEGER NOT NULL, note TEXT NOT NULL, \
                CONSTRAINT ledger_entry_once UNIQUE (entry_id) DEFERRABLE INITIALLY DEFERRED)",
    }))
    .await;

    let transaction = api.begin_transaction(None).await;
    for note in ["first", "second"] {
        let (status, stored) = store(&api, Some(&transaction), 1, note).await;
        assert_eq!(
            status, 200,
            "case a transient duplicate: {note} must be stored, got {status} {stored}"
        );
    }
    // The transaction takes the duplicate away before it ends, which is the whole point of a
    // rule whose check is deferred.
    api.run(json!({
        "transactionId": transaction,
        "sql": "UPDATE ledger_entries SET entry_id = 2 WHERE note = :note",
        "parameters": [parameter("note", json!({"stringValue": "second"}))],
    }))
    .await;
    let (status, committed) = api.commit(&transaction).await;
    assert_eq!(
        status, 200,
        "case a transient duplicate: the commit must be served, got {status} {committed}"
    );
    let stored = committed_entries(&api).await;
    assert_eq!(
        stored, 2,
        "case a transient duplicate: both rows must persist, got {stored} rows"
    );
}

/// RULE: a statement nothing wrapped in a transaction commits at its own end, so a deferred
/// rule falls due THERE: the statement is refused with the same duplicate-key error and leaves
/// nothing behind, while the rows committed before it stay.
#[tokio::test]
async fn a_statement_of_its_own_checks_the_deferred_rule_at_its_end() {
    let api = DataApi::new();
    api.run(json!({
        "sql": "CREATE TABLE ledger_entries (entry_id INTEGER NOT NULL, note TEXT NOT NULL, \
                CONSTRAINT ledger_entry_once UNIQUE (entry_id) DEFERRABLE INITIALLY DEFERRED)",
    }))
    .await;

    let (status, first) = store(&api, None, 1, "first").await;
    assert_eq!(
        status, 200,
        "case a statement of its own: the first entry must be stored, got {status} {first}"
    );
    let (status, duplicate) = store(&api, None, 1, "second").await;
    assert_eq!(
        (
            status,
            error_code(&duplicate),
            duplicate["message"].clone()
        ),
        (
            400,
            "DatabaseErrorException",
            json!(duplicate_key("ledger_entry_once"))
        ),
        "case a statement of its own: expected 400 DatabaseErrorException and {:?}, got \
         {status} {duplicate}",
        duplicate_key("ledger_entry_once")
    );
    let stored = committed_entries(&api).await;
    assert_eq!(
        stored, 1,
        "case a statement of its own: only the row committed before it may stay, got {stored} \
         rows"
    );

    // A row the rule admits is stored afterwards, the refusal having left the table usable.
    let (status, other) = store(&api, None, 2, "other").await;
    assert_eq!(
        status, 200,
        "case a statement after the refusal: it must be served, got {status} {other}"
    );
    let stored = committed_entries(&api).await;
    assert_eq!(
        stored, 2,
        "case a statement after the refusal: both rows must be there, got {stored} rows"
    );
}
