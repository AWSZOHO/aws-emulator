// SPDX-License-Identifier: CC0-1.0

//! The mgn inventory EXPORT flow driven from a client's FIRST calls, end to end over HTTP.
//!
//! THE RULE UNDER TEST: the account this emulator SERVES — the account it stands in for — is
//! onboarded from the moment its store exists, so every operation whose model declares
//! `UninitializedAccountException` answers that account by its OWN contract on a store nothing
//! has called. For `StartExport` that own contract is the modelled 202 with the task echoing the
//! destination it was pointed at, which settles `SUCCEEDED` with the sheet in the object store;
//! for the bulk control plane behind it, the creates and listings an export reads. A `s3Key`
//! outside the model's own pattern is the front end's value refusal WHATEVER the account's
//! record says — value validation is answered ahead of the account gate — and an account this
//! service holds no record of is still the modelled account refusal, which `InitializeService`
//! opens again.
//!
//! The rows differ along what the rule generalises over: the destination key (the shortest the
//! pattern allows, a prefixed one, one at the modelled maximum length), which optional members
//! the request carries (none, tags, the bucket owner), whether the account holds records to
//! export at all, and — for the refusals — the FORM of the rejected key and the account's
//! record.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and what an export delivered is read
//! back out of the object store itself. What this suite adds to `inventory_export.rs` is the
//! PRECONDITION: every emulator here starts as a store nothing has called, with no onboarding
//! call ahead of the export. The harness (`Imports`) is the one `inventory_import.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, EMULATOR_ACCOUNT};
use crate::inventory_export::{
    is_export_id, settled, start_export, RUNNING_STATUSES, TEMPLATE_HEADER,
};
use crate::inventory_import::{counts, Imports, BUCKET};

/// The modelled refusal of an account this service holds no initialization of, the status the
/// model states for it (`smithy_query(query="operation",operation="StartExport")`:
/// `UninitializedAccountException`, `httpError` 400) and the one sentence it carries, which
/// names no request value.
const UNINITIALIZED: &str = "UninitializedAccountException";
const UNINITIALIZED_STATUS: u16 = 400;
const UNINITIALIZED_MESSAGE: &str = "Account not initialized";

/// The code MGN's REST front end refuses a body failing the model's member value constraints
/// with, and the status it answers (`tests/all/request_body_validation.rs` states the rule).
const BAD_REQUEST: &str = "BadRequestException";
const BAD_REQUEST_STATUS: u16 = 400;

/// The status the model states for a started export
/// (`smithy_query(query="operation",operation="StartExport")`: `http.code` 202).
const STARTED_STATUS: u16 = 202;

/// The key a seeded row stages its inventory sheet under.
const SEED_KEY: &str = "inventory/seed.csv";

/// One first-call case: the destination the export is pointed at, the members the request
/// carries beside `s3Bucket`/`s3Key`, the sheet the account is seeded from (or `None` for an
/// account nothing has placed anything in), and what the task's summary must then report.
struct FirstExport {
    case: &'static str,
    key: String,
    extra: Value,
    seed: Option<&'static str>,
    /// `(wavesCount, applicationsCount, serversCount)`.
    summary: (i64, i64, i64),
    /// How many DATA rows the exported sheet carries beneath its header: one per record a row
    /// of the sheet can name on its own, an application sitting in the row of the wave it
    /// belongs to (`inventory_export.rs` states that layout over its own rows).
    rows: usize,
    /// Values the exported sheet's data rows together must carry, so the sheet is read as the
    /// account's own records rather than only counted.
    carries: Vec<&'static str>,
}

/// The first calls this suite spans. Each row is a different destination and a different
/// request, so what is asserted is the contract rather than one object's answer.
///
/// The accepted keys are stated by the model's `S3Key` pattern and length
/// (`smithy_query(query="shape",shape="S3Key")`: `^[^\x00]{1,1020}\.csv$`), so the last row is
/// the longest destination a request may name.
fn first_exports() -> Vec<FirstExport> {
    vec![
        FirstExport {
            case: "the shortest key the pattern allows, no optional members",
            key: "a.csv".to_string(),
            extra: json!({}),
            seed: None,
            summary: (0, 0, 0),
            rows: 0,
            carries: vec![],
        },
        FirstExport {
            case: "a prefixed key and tags, an account holding a wave and an application",
            key: "exports/plan.csv".to_string(),
            extra: json!({"tags": {"team": "migration"}}),
            seed: Some(
                "mgn:wave:name,mgn:app:name,mgn:app:description\n\
                 cutover-wave,billing,the billing application\n",
            ),
            summary: (1, 1, 0),
            rows: 1,
            carries: vec!["cutover-wave", "billing", "the billing application"],
        },
        FirstExport {
            case: "the caller's own account named as the destination's owner, two waves",
            key: "reports/2026/inventory.csv".to_string(),
            extra: json!({"s3BucketOwner": EMULATOR_ACCOUNT}),
            seed: Some("mgn:wave:name\nfirst-wave\nsecond-wave\n"),
            summary: (2, 0, 0),
            rows: 2,
            carries: vec!["first-wave", "second-wave"],
        },
        FirstExport {
            case: "a key at the modelled maximum length before the suffix",
            key: format!("{}.csv", "x".repeat(1020)),
            extra: json!({}),
            seed: None,
            summary: (0, 0, 0),
            rows: 0,
            carries: vec![],
        },
    ]
}

/// RULE: the FIRST `StartExport` a client makes to a store nothing has called IS the export —
/// the account this emulator serves needs no onboarding call ahead of it — answering the
/// modelled 202 with a task that echoes the destination, settling `SUCCEEDED`, reporting the
/// counts of the records it carried, and leaving in the object store a sheet that opens with
/// the import template's header and carries the account's own records.
#[tokio::test]
async fn the_export_flow_runs_from_a_clients_first_call() {
    for FirstExport {
        case,
        key,
        extra,
        seed,
        summary,
        rows: expected_rows,
        carries,
    } in first_exports()
    {
        // A store nothing has called: the export below is driven from a client's very first
        // requests, with no onboarding call ahead of them.
        let emulator = Imports::fresh().await;
        if let Some(sheet) = seed {
            emulator.stage(SEED_KEY, sheet).await;
            let placed = emulator.started(case, SEED_KEY, json!({})).await;
            assert_eq!(
                counts(&placed["summary"], "waves"),
                (summary.0, 0),
                "case {case:?}: the seeding import must place the account's waves, got {placed:?}"
            );
        }

        let (status, answer) = start_export(&emulator, &key, extra).await;
        assert_eq!(
            status, STARTED_STATUS,
            "case {case:?}: the first request of a store nothing has called must start the \
             export, got {status} with {answer:?}"
        );
        assert_ne!(
            error_code(&answer),
            UNINITIALIZED,
            "case {case:?}: the account this emulator serves must never be told to onboard \
             itself, got {answer:?}"
        );

        let task = answer["exportTask"].clone();
        let export_id = task["exportID"].as_str().unwrap_or_default().to_string();
        assert!(
            is_export_id(&export_id),
            "case {case:?}: expected an exportID matching ^export-[0-9a-zA-Z]{{17}}$, got \
             {export_id:?}"
        );
        assert_eq!(
            (task["s3Bucket"].as_str(), task["s3Key"].as_str()),
            (Some(BUCKET), Some(key.as_str())),
            "case {case:?}: the task must echo the destination it was pointed at, got {task:?}"
        );
        assert!(
            RUNNING_STATUSES.contains(&task["status"].as_str().unwrap_or_default()),
            "case {case:?}: a task read straight after starting it is still running, got {:?}",
            task["status"]
        );

        let settled_task = settled(&emulator, case, &export_id).await;
        assert_eq!(
            settled_task["status"].as_str(),
            Some("SUCCEEDED"),
            "case {case:?}: an export the store took settles SUCCEEDED, got {settled_task:?}"
        );
        let reported = (
            settled_task["summary"]["wavesCount"].as_i64().unwrap_or(-1),
            settled_task["summary"]["applicationsCount"]
                .as_i64()
                .unwrap_or(-1),
            settled_task["summary"]["serversCount"].as_i64().unwrap_or(-1),
        );
        assert_eq!(
            reported, summary,
            "case {case:?}: expected the summary {summary:?}, got {reported:?} in {settled_task:?}"
        );

        // What the export delivered is read back out of the object store that holds it.
        let (status, sheet) = emulator.object(&key).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the exported object must be served, got {status} with {sheet:?}"
        );
        let mut lines = sheet.lines().filter(|line| !line.is_empty());
        assert_eq!(
            lines.next(),
            Some(TEMPLATE_HEADER),
            "case {case:?}: the sheet opens with the template's header row, got {sheet:?}"
        );
        let rows: Vec<&str> = lines.collect();
        assert_eq!(
            rows.len(),
            expected_rows,
            "case {case:?}: expected {expected_rows} data rows, got {rows:?}"
        );
        for value in &carries {
            assert!(
                rows.iter().any(|row| row.contains(value)),
                "case {case:?}: the sheet must carry {value:?}, got {rows:?}"
            );
        }
    }
}

/// The destination keys the model's `S3Key` pattern (`^[^\x00]{1,1020}\.csv$`) rejects: the
/// recorded non-`.csv` key among them, each differing in HOW it falls outside the pattern.
fn refused_keys() -> Vec<(&'static str, String)> {
    vec![
        ("a key with another suffix", "reports/inventory.txt".to_string()),
        ("the suffix in upper case", "reports/inventory.CSV".to_string()),
        ("the suffix inside the key", "reports/inventory.csv.gz".to_string()),
        ("an empty key", String::new()),
        (
            "one character past the modelled maximum before the suffix",
            format!("{}.csv", "x".repeat(1021)),
        ),
    ]
}

/// RULE: a `s3Key` outside the model's own pattern never reaches the operation — the front end
/// refuses the value — so the same refusal is answered whether the account has a record or not,
/// and nothing is recorded or written for it. On the same preconditions a WELL-FORMED
/// destination is the export itself for the account this emulator serves, and the modelled
/// account refusal for an account this service holds no record of.
#[tokio::test]
async fn a_key_outside_the_modelled_pattern_is_refused_whatever_the_accounts_record() {
    // (the precondition, whether the account's record is taken out) — the gate's two states,
    // read by the same requests.
    for (precondition, withdrawn) in [
        ("a store nothing has called", false),
        ("the account's record taken out", true),
    ] {
        let emulator = Imports::fresh().await;
        if withdrawn {
            emulator.withdraw_initialization();
        }

        for (case, key) in refused_keys() {
            let (status, answer) = start_export(&emulator, &key, json!({})).await;
            assert_eq!(
                (status, error_code(&answer)),
                (BAD_REQUEST_STATUS, BAD_REQUEST),
                "case {case:?} ({precondition}): a key outside the modelled pattern is the value \
                 refusal, got {status} with {answer:?}"
            );
            let state = emulator.store();
            let store = state.lock();
            assert!(
                store.exports_of(EMULATOR_ACCOUNT).is_empty(),
                "case {case:?} ({precondition}): a refused key records no export, got {:?}",
                store.exports_of(EMULATOR_ACCOUNT).len()
            );
        }

        let case = "a well-formed destination";
        let key = "exports/well-formed.csv";
        let (status, answer) = start_export(&emulator, key, json!({})).await;
        if withdrawn {
            assert_eq!(
                (status, error_code(&answer)),
                (UNINITIALIZED_STATUS, UNINITIALIZED),
                "case {case:?} ({precondition}): an account this service holds no record of must \
                 be refused, got {status} with {answer:?}"
            );
            assert_eq!(
                answer["message"].as_str(),
                Some(UNINITIALIZED_MESSAGE),
                "case {case:?} ({precondition}): expected this service's fixed sentence, got {:?}",
                answer["message"]
            );
            let (status, served) = emulator.object(key).await;
            assert_eq!(
                status, 404,
                "case {case:?} ({precondition}): a refused export writes no object, got {status} \
                 with {served:?}"
            );

            // And the onboarding call records the account again, so the export runs.
            let (status, initialized) = emulator.call("InitializeService", &json!({})).await;
            assert_eq!(
                status, 204,
                "case {case:?} ({precondition}): InitializeService expected 204, got {status} \
                 with {initialized:?}"
            );
            let (status, reopened) = start_export(&emulator, key, json!({})).await;
            assert_eq!(
                status, STARTED_STATUS,
                "case {case:?} ({precondition}): a re-onboarded account must be served, got \
                 {status} with {reopened:?}"
            );
        } else {
            assert_eq!(
                status, STARTED_STATUS,
                "case {case:?} ({precondition}): the account this emulator serves must be served \
                 its own contract, got {status} with {answer:?}"
            );
        }
    }
}
