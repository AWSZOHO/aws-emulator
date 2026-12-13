// SPDX-License-Identifier: CC0-1.0

//! Which table an `UpdateTable` applies to, and what a request naming a table the catalog
//! does not hold is refused with.
//!
//! RULE: the table a catalog write applies to is the one its own definition NAMES — for
//! `UpdateTable` the `TableInput$Name` of "an updated `TableInput` object to define the
//! metadata table in the catalog" — so the request's optional `Name` is not required to
//! repeat it and decides nothing about the target; the write lands on the table
//! `TableInput` names, answers 200 with an empty body and advances that table's
//! `VersionId`, and a `TableInput` naming a table the database does not hold is refused as
//! the missing entity it is (400 `EntityNotFoundException`), never as invalid input.
//!
//! The rows differ along what the rule generalises over: whether the request carries a
//! `Name` at all, whether it repeats the input's name, names ANOTHER table the database
//! holds, names a table the database does not hold, or spells the input's name in another
//! casing — and, for the refusal, which of the two names is the absent one.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, error_code, error_message, ok};

/// The database every row below writes in.
const DATABASE: &str = "ledger_warehouse";

/// The table an `UpdateTable` of these rows targets through its `TableInput`.
const TARGET: &str = "ledger_dst";

/// Another table the same database holds, so a row can point the request's `Name` at a
/// table that exists and is NOT the one being updated.
const BYSTANDER: &str = "ledger_src";

/// The description each table carries before any update, so a row can tell the table the
/// write landed on from the one it left alone.
const AS_CREATED: &str = "as created";

/// A catalog holding [`TARGET`] and [`BYSTANDER`] in [`DATABASE`], each with
/// [`AS_CREATED`] as its description.
async fn given_two_tables(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    for table in [TARGET, BYSTANDER] {
        ok(
            router,
            "CreateTable",
            &json!({
                "DatabaseName": DATABASE,
                "TableInput": { "Name": table, "Description": AS_CREATED }
            }),
        )
        .await;
    }
}

/// The stored `Table` body `GetTable` reports for `name`.
async fn get_table(router: &MultiServiceRouter, name: &str) -> Value {
    let answer = ok(
        router,
        "GetTable",
        &json!({ "DatabaseName": DATABASE, "Name": name }),
    )
    .await;
    answer["Table"].clone()
}

/// The `VersionId` a read reports for a table, as the string the member carries.
fn version_id(table: &Value) -> String {
    table["VersionId"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The description a read reports for a table.
fn description(table: &Value) -> String {
    table["Description"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// One row of the targeting table: what the request spells at `Name` beside a `TableInput`
/// that always names [`TARGET`].
struct TargetCase {
    /// What this row varies, named in every assertion it drives.
    case: &'static str,
    /// The request's `Name`, or `None` where the row carries none.
    name: Option<&'static str>,
}

/// The rows: no `Name` at all, the input's own name, the name of another table the database
/// holds, a name the database holds no table under, and the input's name in another casing.
const TARGETS: &[TargetCase] = &[
    TargetCase {
        case: "no Name member at all",
        name: None,
    },
    TargetCase {
        case: "a Name repeating the input's name",
        name: Some(TARGET),
    },
    TargetCase {
        case: "a Name naming another table the database holds",
        name: Some(BYSTANDER),
    },
    TargetCase {
        case: "a Name naming a table the database does not hold",
        name: Some("ledger_absent"),
    },
    TargetCase {
        case: "a Name spelling the input's name in another casing",
        name: Some("LEDGER_DST"),
    },
];

/// Whatever the request's `Name` says, the write lands on the table its `TableInput` names:
/// that table reports the submitted definition and the next version, and every other table
/// of the database is left exactly as the create made it.
#[tokio::test]
async fn an_update_applies_to_the_table_its_table_input_names() {
    for row in TARGETS {
        let case = row.case;
        let router = emulator();
        given_two_tables(&router).await;
        let written = format!("written through the input name ({case})");

        let mut body = json!({
            "DatabaseName": DATABASE,
            "TableInput": { "Name": TARGET, "Description": written }
        });
        if let Some(name) = row.name {
            body["Name"] = json!(name);
        }

        let (status, answer) = call(&router, "UpdateTable", &body).await;
        assert_eq!(
            status, 200,
            "case {case}: the update must be served, got {status} with {answer}"
        );
        assert_eq!(
            answer,
            json!({}),
            "case {case}: the update answers an empty body, got {answer:?}"
        );

        let updated = get_table(&router, TARGET).await;
        assert_eq!(
            description(&updated),
            written,
            "case {case}: the table the input names must report the submitted description, \
             got {updated}"
        );
        assert_eq!(
            version_id(&updated),
            "1",
            "case {case}: a successful update advances the target's VersionId, got {updated}"
        );

        let bystander = get_table(&router, BYSTANDER).await;
        assert_eq!(
            description(&bystander),
            AS_CREATED,
            "case {case}: no other table may be written, got {bystander}"
        );
        assert_eq!(
            version_id(&bystander),
            "0",
            "case {case}: no other table may be versioned, got {bystander}"
        );
    }
}

/// Every successful update advances the table's `VersionId` by one, so a client reading the
/// table after each write sees the version the write produced.
#[tokio::test]
async fn each_successful_update_advances_the_version() {
    let router = emulator();
    given_two_tables(&router).await;

    // The version a freshly created table is under, then the version each successive update
    // produces: the counter advances by one per write, whichever name the request spells at
    // `Name` (here: none, the input's own name, another table's).
    let created = get_table(&router, TARGET).await;
    assert_eq!(
        version_id(&created),
        "0",
        "case a freshly created table: got {created}"
    );

    for (round, name) in [None, Some(TARGET), Some(BYSTANDER)].into_iter().enumerate() {
        let case = format!("update {} with Name {name:?}", round + 1);
        let mut body = json!({
            "DatabaseName": DATABASE,
            "TableInput": { "Name": TARGET, "Description": format!("round {round}") }
        });
        if let Some(name) = name {
            body["Name"] = json!(name);
        }
        let (status, answer) = call(&router, "UpdateTable", &body).await;
        assert_eq!(
            status, 200,
            "case {case}: the update must be served, got {status} with {answer}"
        );
        let read = get_table(&router, TARGET).await;
        assert_eq!(
            version_id(&read),
            (round + 1).to_string(),
            "case {case}: expected version {}, got {read}",
            round + 1
        );
    }
}

/// One row of the refusal table: the names the request spells, and the table the refusal
/// has to name.
struct MissCase {
    /// What this row varies, named in every assertion it drives.
    case: &'static str,
    /// The request's `Name`, or `None` where the row carries none.
    name: Option<&'static str>,
    /// The `TableInput$Name` the request submits — the table the write addresses.
    table_input_name: &'static str,
    /// The table the refusal names, as the catalog keys it (the Hive-compatible fold the
    /// model documents for `TableInput$Name`).
    missing: &'static str,
}

/// The rows: the input names an absent table while the request names none, names one the
/// database holds, names the absent one too, and spells the absent name in another casing.
const MISSES: &[MissCase] = &[
    MissCase {
        case: "an absent TableInput.Name and no Name at all",
        name: None,
        table_input_name: "ledger_absent",
        missing: "ledger_absent",
    },
    MissCase {
        case: "an absent TableInput.Name while Name holds a table that exists",
        name: Some(TARGET),
        table_input_name: "ledger_absent",
        missing: "ledger_absent",
    },
    MissCase {
        case: "an absent name at both members",
        name: Some("ledger_absent"),
        table_input_name: "ledger_absent",
        missing: "ledger_absent",
    },
    MissCase {
        case: "an absent TableInput.Name in another casing",
        name: Some(TARGET),
        table_input_name: "Ledger_Absent",
        missing: "ledger_absent",
    },
];

/// An update whose `TableInput` names a table the database does not hold is refused as the
/// missing entity it is — not as invalid input — and the refusal names that table, whatever
/// the request's `Name` says.
#[tokio::test]
async fn an_update_naming_a_table_the_database_does_not_hold_is_a_missing_entity() {
    for row in MISSES {
        let case = row.case;
        let router = emulator();
        given_two_tables(&router).await;

        let mut body = json!({
            "DatabaseName": DATABASE,
            "TableInput": { "Name": row.table_input_name, "Description": "never stored" }
        });
        if let Some(name) = row.name {
            body["Name"] = json!(name);
        }

        let (status, answer) = call(&router, "UpdateTable", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {answer}"
        );
        assert!(
            error_code(&answer).contains("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException, got {}",
            error_code(&answer)
        );
        assert_eq!(
            error_message(&answer),
            format!("Table {} not found.", row.missing),
            "case {case}: expected the catalog's sentence for a table it does not hold, got {}",
            error_message(&answer)
        );

        // The refusal wrote nothing: the tables the database does hold are as created.
        for table in [TARGET, BYSTANDER] {
            let read = get_table(&router, table).await;
            assert_eq!(
                description(&read),
                AS_CREATED,
                "case {case}: a refused update must leave {table} untouched, got {read}"
            );
            assert_eq!(
                version_id(&read),
                "0",
                "case {case}: a refused update must not version {table}, got {read}"
            );
        }
    }
}
