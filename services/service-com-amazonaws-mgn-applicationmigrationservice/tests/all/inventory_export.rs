// SPDX-License-Identifier: CC0-1.0

//! The mgn inventory EXPORT flow, end to end over HTTP: `StartExport` into the emulator's
//! own Amazon S3.
//!
//! RULE under test. An export is a bulk READ of the migration plan written into one Amazon S3
//! object: every wave, application and source server the account holds is carried by the
//! sheet exactly once, in the import template's own columns (`mgn:wave:name`,
//! `mgn:app:description`, `mgn:server:id`) and in a row that also names the records it
//! belongs to — by their own ids (`mgn:wave:id`, `mgn:app:id`) as well as their properties,
//! so the sheet an export writes is a sheet an import reads back as the records it came from
//! and an edited copy of it changes those records in place. The task the call answers (HTTP
//! 202) echoes the object it was pointed at,
//! reports how many waves, applications and servers the sheet carried, and settles from
//! `STARTED` to `SUCCEEDED`; a destination the object store would not take the sheet into
//! settles `FAILED` and leaves no object. A `s3Key` outside the modelled
//! `^[^\x00]{1,1020}\.csv$` pattern never reaches the operation at all: MGN's front end
//! refuses it, and the recorded non-`.csv` key is one row of that table.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and the object store is MOUNTED
//! beside this service on one engine — what the assembled emulator does — so what an export
//! delivered is read back out of Amazon S3 itself rather than from anything this service
//! claims.
//!
//! The task is read BACK through `ListExports`, which pages and filters the account's
//! exports; what a failed export recorded about WHY is read here through this service's store,
//! and `export_error_listing.rs` is the suite that reads the same record through
//! `ListExportErrors`.
//!
//! The harness is the one `inventory_import.rs` defines (`Imports`), which is this target's
//! one assembly of this service beside the object store.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, EMULATOR_ACCOUNT, OTHER_ACCOUNT, REGION};
use crate::inventory_import::{by_name, counts, Imports, BUCKET};

/// The `ExportStatus` values of an export that has not settled yet, from the model's
/// `ExportStatus` (`PENDING`, `STARTED`, `FAILED`, `SUCCEEDED`).
///
/// `pub(crate)` with the settle helpers below: the sibling `export_error_listing.rs` reads what
/// an export RAN INTO through `ListExportErrors`, so the value set, the deadline and the poll
/// are stated once and the two suites cannot drift on them.
pub(crate) const RUNNING_STATUSES: &[&str] = &["PENDING", "STARTED"];

/// The header row the import template publishes, in the order it lays its columns out: the
/// one every exported sheet opens with, and the one `StartImport` reads back. The row's own
/// columns — the account holding its records and the Region they live in — come first, and
/// every entity then carries its own ID column beside its properties, which is what names
/// the records a row came from.
///
/// `pub(crate)` with the start helper below: the sibling `export_runs_without_onboarding.rs`
/// drives the same exports from a client's first call, so the header is stated once.
pub(crate) const TEMPLATE_HEADER: &str = "mgn:account-id,mgn:region,mgn:wave:id,mgn:wave:name,\
                              mgn:wave:description,mgn:app:id,mgn:app:name,\
                              mgn:app:description,mgn:server:id";

/// The key the one-sheet cases stage the inventory they seed the account from under.
const SEED_KEY: &str = "inventory/seed.csv";

/// The key the exports below deliver to. `.csv`, as the modelled `S3Key` pattern requires.
pub(crate) const EXPORT_KEY: &str = "exports/plan.csv";

/// A well-formed `SourceServerID` (`^s-[0-9a-zA-Z]{17}$`), as an agent installation would
/// have registered one.
const SOURCE_SERVER: &str = "s-0123456789abcdefg";

/// How long a settlement may take before these cases give up: generously more than the span
/// the emulator settles an export after, so a loaded host still passes.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long to wait between two looks at an export's status.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The code MGN's REST front end refuses a body that fails the model's member value
/// constraints with (`tests/all/request_body_validation.rs` states the rule it belongs to).
const BAD_REQUEST: &str = "BadRequestException";

/// The modelled account-state error an mgn operation raises for an uninitialized account.
const UNINITIALIZED: &str = "UninitializedAccountException";

/// An emulator with this service AND the object store mounted on one engine, the account
/// initialized and the destination bucket held.
///
/// `pub(crate)` beside the start and settle helpers: the sibling `export_error_listing.rs`
/// drives the same exports, and an export is a gated operation, so both suites onboard the
/// account the one way.
pub(crate) async fn emulator() -> Imports {
    let emulator = Imports::fresh().await;
    let (status, body) = emulator.call("InitializeService", &json!({})).await;
    assert_eq!(
        status, 204,
        "InitializeService: expected 204, got {status} with {body:?}"
    );
    emulator
}

/// `StartExport` to `key`, with `extra` merged into the request.
///
/// `pub(crate)` with the settle helpers: the sibling `export_runs_without_onboarding.rs` drives
/// the same request, so what one is made of is stated once.
pub(crate) async fn start_export(emulator: &Imports, key: &str, extra: Value) -> (u16, Value) {
    let mut body = json!({"s3Bucket": BUCKET, "s3Key": key});
    if let Some(members) = extra.as_object() {
        for (name, value) in members {
            body[name] = value.clone();
        }
    }
    emulator.call("StartExport", &body).await
}

/// `StartExport`, asserting the modelled success status and answering the task.
pub(crate) async fn started(emulator: &Imports, case: &str, key: &str, extra: Value) -> Value {
    let (status, body) = start_export(emulator, key, extra).await;
    assert_eq!(
        status, 202,
        "case {case:?}: StartExport expected 202, got {status} with {body:?}"
    );
    body["exportTask"].clone()
}

/// `ListExports` with `request`, asserting 200.
async fn list_exports(emulator: &Imports, request: &Value) -> Value {
    let (status, body) = emulator.call("ListExports", request).await;
    assert_eq!(
        status, 200,
        "ListExports expected 200, got {status} with {body:?}"
    );
    body
}

/// The export `export_id` names, as `ListExports` reports it right now.
pub(crate) async fn export(emulator: &Imports, case: &str, export_id: &str) -> Value {
    let listed = list_exports(emulator, &json!({"filters": {"exportIDs": [export_id]}})).await;
    let items = listed["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: ListExports answered no items: {listed:?}"));
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: ListExports filtered to {export_id} must report exactly that export, \
         got {items:?}"
    );
    items[0].clone()
}

/// The export `export_id` names once it has SETTLED, as `ListExports` reports it: looked at
/// again until its status is no longer a running one, or a generous deadline passes.
pub(crate) async fn settled(emulator: &Imports, case: &str, export_id: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let task = export(emulator, case, export_id).await;
        let status = task["status"].as_str().unwrap_or_default().to_string();
        if !RUNNING_STATUSES.contains(&status.as_str()) {
            return task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the export never settled, last seen {task:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The sentences the export `export_id` records about what it ran into, read through this
/// service's store; that `ListExportErrors` reports the same record to a client is
/// `export_error_listing.rs`.
pub(crate) fn recorded_errors(emulator: &Imports, case: &str, export_id: &str) -> Vec<String> {
    let state = emulator.store();
    let store = state.lock();
    let export = store
        .export_of(EMULATOR_ACCOUNT, export_id)
        .unwrap_or_else(|| panic!("case {case:?}: {export_id} must be a stored export"));
    export
        .error_shapes(SystemTime::now())
        .into_iter()
        .filter_map(|error| error.error_data.and_then(|data| data.raw_error))
        .collect()
}

/// The sheet's header row and its data lines, sorted: the ROWS an exported object carries,
/// whatever order the store walked its records in.
///
/// A `waveID` and an `applicationID` are minted per record, so a field carrying one is read
/// as the token for its kind ([`normalized_row`]): the rows the cases below state name the
/// ids by their modelled FORM rather than by one run's values.
fn header_and_rows(sheet: &str) -> (&str, Vec<String>) {
    let mut lines = sheet.lines();
    let header = lines.next().unwrap_or_default();
    let mut rows: Vec<String> = lines
        .filter(|line| !line.is_empty())
        .map(normalized_row)
        .collect();
    rows.sort_unstable();
    (header, rows)
}

/// The token a field carrying a minted `waveID` is read as, and the one for an
/// `applicationID`.
const WAVE_ID_TOKEN: &str = "<waveID>";
const APPLICATION_ID_TOKEN: &str = "<applicationID>";

/// `row` with every field carrying a minted id replaced by the token for its kind. No
/// replaced field carries the separator, so the line is rejoined exactly as it came.
fn normalized_row(row: &str) -> String {
    row.split(',')
        .map(|field| {
            if is_minted_id(field, "wave-", 22) {
                WAVE_ID_TOKEN.to_string()
            } else if is_minted_id(field, "app-", 21) {
                APPLICATION_ID_TOKEN.to_string()
            } else {
                field.to_string()
            }
        })
        .collect::<Vec<String>>()
        .join(",")
}

/// Whether `field` is an id of `prefix` in the modelled form — the model's `WaveID`
/// (`^wave-[0-9a-zA-Z]{17}$`, length 22..22) and `ApplicationID` (`^app-[0-9a-zA-Z]{17}$`,
/// length 21..21).
fn is_minted_id(field: &str, prefix: &str, len: usize) -> bool {
    field.len() == len
        && field.starts_with(prefix)
        && field[prefix.len()..]
            .chars()
            .all(|c| c.is_ascii_alphanumeric())
}

/// `^export-[0-9a-zA-Z]{17}$` — the model's `ExportID` pattern (length 24..24).
///
/// `pub(crate)`: the sibling `export_runs_without_onboarding.rs` reads the same minted id.
pub(crate) fn is_export_id(value: &str) -> bool {
    value.len() == 24
        && value.starts_with("export-")
        && value[7..].chars().all(|c| c.is_ascii_alphanumeric())
}

/// What one case holds in the account before it exports, and what the exported sheet must
/// then carry.
struct Exported {
    /// The inventory sheet the case seeds the account from, or `None` to export an account
    /// nothing has placed anything in.
    seed: Option<&'static str>,
    /// Whether the case registers [`SOURCE_SERVER`] before it seeds.
    registers_a_source_server: bool,
    /// `(wavesCount, applicationsCount, serversCount)` the task's summary must report.
    summary: (i64, i64, i64),
    /// The data lines the exported sheet must carry, in no particular order, WITHOUT the
    /// account and Region columns every row of one account's export carries, and with a
    /// minted id read as the token for its kind ([`normalized_row`]).
    rows: Vec<&'static str>,
}

/// The class an export spans: how much the account holds (nothing, waves alone, a wave with
/// an application, an application with a source server, a source server in no application),
/// and what a value carrying the separator does to the file.
fn export_cases() -> Vec<(&'static str, Exported)> {
    vec![
        (
            "an account nothing has placed anything in",
            Exported {
                seed: None,
                registers_a_source_server: false,
                summary: (0, 0, 0),
                rows: vec![],
            },
        ),
        (
            "waves and one application",
            Exported {
                seed: Some(
                    "mgn:wave:name,mgn:app:name,mgn:app:description\n\
                     wave-one,billing,the billing app\n\
                     wave-two,,\n",
                ),
                registers_a_source_server: false,
                summary: (2, 1, 0),
                rows: vec![
                    "<waveID>,wave-one,,<applicationID>,billing,the billing app,",
                    "<waveID>,wave-two,,,,,",
                ],
            },
        ),
        (
            "a source server mapped into an application in a wave",
            Exported {
                seed: Some(
                    "mgn:wave:name,mgn:wave:description,mgn:app:name,mgn:server:id\n\
                     wave-one,the first wave,billing,s-0123456789abcdefg\n",
                ),
                registers_a_source_server: true,
                summary: (1, 1, 1),
                rows: vec![
                    "<waveID>,wave-one,the first wave,<applicationID>,billing,,\
                     s-0123456789abcdefg",
                ],
            },
        ),
        (
            "a source server no application holds",
            Exported {
                seed: None,
                registers_a_source_server: true,
                summary: (0, 0, 1),
                rows: vec![",,,,,,s-0123456789abcdefg"],
            },
        ),
        (
            "a description carrying the separator",
            Exported {
                seed: Some(
                    "mgn:wave:name,mgn:app:name,mgn:app:description\n\
                     wave-one,billing,\"first, second\"\n",
                ),
                registers_a_source_server: false,
                summary: (1, 1, 0),
                rows: vec!["<waveID>,wave-one,,<applicationID>,billing,\"first, second\","],
            },
        ),
    ]
}

/// An export carries every record of the account into the object it names, in the import
/// template's own columns, and reports what it carried.
#[tokio::test]
async fn an_export_writes_the_accounts_records_into_the_object_it_names() {
    for (case, expected) in export_cases() {
        let emulator = emulator().await;
        if expected.registers_a_source_server {
            emulator.register_source_server(SOURCE_SERVER);
        }
        if let Some(seed) = expected.seed {
            emulator.stage(SEED_KEY, seed).await;
            let task = emulator.started(case, SEED_KEY, json!({})).await;
            assert!(
                task["importID"].as_str().is_some(),
                "case {case:?}: the seeding import must answer a task, got {task:?}"
            );
        }

        let task = started(&emulator, case, EXPORT_KEY, json!({})).await;
        let export_id = task["exportID"].as_str().unwrap_or_default().to_string();
        assert!(
            is_export_id(&export_id),
            "case {case:?}: expected an ExportID of the modelled form, got {export_id:?}"
        );
        assert_eq!(
            task["arn"].as_str(),
            Some(format!("arn:aws:mgn:{REGION}:{EMULATOR_ACCOUNT}:export/{export_id}").as_str()),
            "case {case:?}: the task's ARN names this export in the request's Region, got {:?}",
            task["arn"]
        );
        assert_eq!(
            (task["s3Bucket"].as_str(), task["s3Key"].as_str()),
            (Some(BUCKET), Some(EXPORT_KEY)),
            "case {case:?}: the task echoes the object it was pointed at, got {task:?}"
        );
        let status = task["status"].as_str().unwrap_or_default();
        assert!(
            RUNNING_STATUSES.contains(&status),
            "case {case:?}: a just-started export is still running, got {status:?}"
        );
        assert!(
            task["endDateTime"].is_null(),
            "case {case:?}: a running export reports no end instant, got {:?}",
            task["endDateTime"]
        );
        let summary = &task["summary"];
        let reported = (
            summary["wavesCount"].as_i64().unwrap_or(-1),
            summary["applicationsCount"].as_i64().unwrap_or(-1),
            summary["serversCount"].as_i64().unwrap_or(-1),
        );
        assert_eq!(
            reported, expected.summary,
            "case {case:?}: expected the summary {:?}, got {reported:?} in {task:?}",
            expected.summary
        );

        let task = settled(&emulator, case, &export_id).await;
        assert_eq!(
            task["status"].as_str(),
            Some("SUCCEEDED"),
            "case {case:?}: an export the store took settles SUCCEEDED, got {task:?}"
        );
        assert!(
            task["endDateTime"].as_str().is_some(),
            "case {case:?}: a settled export reports when it ended, got {task:?}"
        );
        let errors = recorded_errors(&emulator, case, &export_id);
        assert!(
            errors.is_empty(),
            "case {case:?}: an export the store took records nothing, got {errors:?}"
        );
        let settled_summary = &task["summary"];
        let settled_counts = (
            settled_summary["wavesCount"].as_i64().unwrap_or(-1),
            settled_summary["applicationsCount"].as_i64().unwrap_or(-1),
            settled_summary["serversCount"].as_i64().unwrap_or(-1),
        );
        assert_eq!(
            settled_counts, expected.summary,
            "case {case:?}: the listed task reports the same summary, got {settled_counts:?} in \
             {task:?}"
        );

        // What the export delivered is read back out of the object store that holds it.
        let (status, sheet) = emulator.object(EXPORT_KEY).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the exported object must be served, got {status} with {sheet:?}"
        );
        let (header, rows) = header_and_rows(&sheet);
        assert_eq!(
            header, TEMPLATE_HEADER,
            "case {case:?}: the sheet opens with the template's header row, got {header:?}"
        );
        let mut wanted: Vec<String> = expected
            .rows
            .iter()
            // Every row of this account's export is scoped by that account and by the Region
            // its records were created in, so the cases above state only the per-entity
            // columns that follow.
            .map(|row| format!("{EMULATOR_ACCOUNT},{REGION},{row}"))
            .collect();
        wanted.sort_unstable();
        assert_eq!(
            rows, wanted,
            "case {case:?}: expected the rows {wanted:?}, got {rows:?} in {sheet:?}"
        );

        // And it is a sheet this service reads back as the records it came from: importing
        // it again creates nothing and changes nothing, because every record is already
        // there.
        let reimported = emulator.started(case, EXPORT_KEY, json!({})).await;
        let summary = &reimported["summary"];
        for part in ["waves", "applications", "servers"] {
            assert_eq!(
                counts(summary, part),
                (0, 0),
                "case {case:?}: re-importing the exported sheet places no {part}, got \
                 {reimported:?}"
            );
        }
    }
}

/// The key the edited export below is staged back under.
const EDITED_KEY: &str = "exports/plan-edited.csv";

/// The one data row of `sheet`, by the heading of each of its columns — the way a client's
/// own comma-separated reader takes it.
pub(crate) fn row_by_heading(
    case: &str,
    sheet: &str,
) -> std::collections::BTreeMap<String, String> {
    let mut lines = sheet.lines().filter(|line| !line.is_empty());
    let header = lines
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the sheet must carry a header row: {sheet:?}"));
    let row = lines
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the sheet must carry one data row: {sheet:?}"));
    assert!(
        lines.next().is_none(),
        "case {case:?}: the sheet must carry exactly one data row, got {sheet:?}"
    );
    header
        .split(',')
        .map(str::to_string)
        .zip(row.split(',').map(str::to_string))
        .collect()
}

/// Every row of an exported sheet names the records it carries BY THEIR OWN IDS, so a caller
/// can edit that sheet and import it again to change those records in place — the documented
/// export, edit and re-import workflow — rather than placing second copies of them.
#[tokio::test]
async fn an_exported_sheet_is_reimported_onto_the_records_its_ids_name() {
    let case = "an exported sheet edited and imported again";
    let emulator = emulator().await;
    emulator
        .stage(
            SEED_KEY,
            "mgn:wave:name,mgn:app:name,mgn:app:description\n\
             wave-one,billing,the billing app\n",
        )
        .await;
    let seeded = emulator.started(case, SEED_KEY, json!({})).await;
    let seed_id = seeded["importID"].as_str().unwrap_or_default().to_string();
    emulator.settled(case, &seed_id).await;

    let waves = emulator.waves().await;
    let applications = emulator.applications().await;
    let wave_id = by_name(&waves, "wave-one")
        .and_then(|wave| wave["waveID"].as_str())
        .unwrap_or_default()
        .to_string();
    let application_id = by_name(&applications, "billing")
        .and_then(|application| application["applicationID"].as_str())
        .unwrap_or_default()
        .to_string();
    assert!(
        !wave_id.is_empty() && !application_id.is_empty(),
        "case {case:?}: the seed must place a wave and an application, got {waves:?} and \
         {applications:?}"
    );

    let task = started(&emulator, case, EXPORT_KEY, json!({})).await;
    let export_id = task["exportID"].as_str().unwrap_or_default().to_string();
    let settled_task = settled(&emulator, case, &export_id).await;
    assert_eq!(
        settled_task["status"].as_str(),
        Some("SUCCEEDED"),
        "case {case:?}: the export must settle SUCCEEDED, got {settled_task:?}"
    );

    let (status, sheet) = emulator.object(EXPORT_KEY).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the exported object must be served, got {status} with {sheet:?}"
    );
    let row = row_by_heading(case, &sheet);
    let scope = (
        row.get("mgn:account-id").map(String::as_str),
        row.get("mgn:region").map(String::as_str),
    );
    assert_eq!(
        scope,
        (Some(EMULATOR_ACCOUNT), Some(REGION)),
        "case {case:?}: the row names the account holding its records and the Region they \
         live in, got {row:?} in {sheet:?}"
    );
    let named = (
        row.get("mgn:wave:id").map(String::as_str),
        row.get("mgn:wave:name").map(String::as_str),
        row.get("mgn:app:id").map(String::as_str),
    );
    assert_eq!(
        named,
        (
            Some(wave_id.as_str()),
            Some("wave-one"),
            Some(application_id.as_str())
        ),
        "case {case:?}: the row names the records it came from by their own ids, got {row:?} \
         in {sheet:?}"
    );

    // The exported sheet as a caller edits it: the IDS it carries stay, the names and
    // descriptions change.
    let exported_wave_id = row.get("mgn:wave:id").cloned().unwrap_or_default();
    let exported_application_id = row.get("mgn:app:id").cloned().unwrap_or_default();
    let edited = format!(
        "mgn:account-id,mgn:region,mgn:wave:id,mgn:wave:name,mgn:app:id,mgn:app:name,\
         mgn:app:description\n\
         {EMULATOR_ACCOUNT},{REGION},{exported_wave_id},wave-renamed,\
         {exported_application_id},invoicing,the invoicing app\n"
    );
    emulator.stage(EDITED_KEY, &edited).await;
    let reimported = emulator.started(case, EDITED_KEY, json!({})).await;
    let import_id = reimported["importID"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let settled_import = emulator.settled(case, &import_id).await;
    assert_eq!(
        settled_import["status"].as_str(),
        Some("SUCCEEDED"),
        "case {case:?}: the re-import must settle SUCCEEDED, got {settled_import:?}"
    );
    let errors = emulator.list_import_errors(&import_id).await;
    assert_eq!(
        errors["items"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: a row naming held ids runs into nothing, got {errors:?}"
    );
    let summary = &settled_import["summary"];
    for part in ["waves", "applications"] {
        assert_eq!(
            counts(summary, part),
            (0, 1),
            "case {case:?}: the re-import modifies the {part} its ids name and creates none, \
             got {settled_import:?}"
        );
    }

    let waves = emulator.waves().await;
    let applications = emulator.applications().await;
    assert_eq!(
        (waves.len(), applications.len()),
        (1, 1),
        "case {case:?}: no second record is placed, got {waves:?} and {applications:?}"
    );
    assert_eq!(
        (
            waves[0]["waveID"].as_str(),
            waves[0]["name"].as_str(),
            applications[0]["applicationID"].as_str(),
            applications[0]["name"].as_str(),
            applications[0]["description"].as_str()
        ),
        (
            Some(wave_id.as_str()),
            Some("wave-renamed"),
            Some(application_id.as_str()),
            Some("invoicing"),
            Some("the invoicing app")
        ),
        "case {case:?}: the records the ids named carry the edited sheet, got {waves:?} and \
         {applications:?}"
    );
}

/// A destination the object store will not take the sheet into settles the task `FAILED`,
/// reports why, and leaves no object behind — an export is reported only for a sheet the
/// store holds.
#[tokio::test]
async fn an_export_the_object_store_will_not_take_settles_failed() {
    let cases: &[(&str, Value)] = &[
        (
            "a bucket the object store holds none of",
            json!({"s3Bucket": "no-such-inventory-bucket"}),
        ),
        (
            "a bucket another account is expected to own",
            json!({"s3BucketOwner": OTHER_ACCOUNT}),
        ),
    ];

    for (case, extra) in cases {
        let emulator = emulator().await;
        let task = started(&emulator, case, EXPORT_KEY, extra.clone()).await;
        let export_id = task["exportID"].as_str().unwrap_or_default().to_string();
        assert!(
            is_export_id(&export_id),
            "case {case:?}: expected an ExportID of the modelled form, got {export_id:?}"
        );

        let settled_task = settled(&emulator, case, &export_id).await;
        assert_eq!(
            settled_task["status"].as_str(),
            Some("FAILED"),
            "case {case:?}: an export the store did not take settles FAILED, got {settled_task:?}"
        );
        let errors = recorded_errors(&emulator, case, &export_id);
        assert_eq!(
            errors.len(),
            1,
            "case {case:?}: exactly one error says why, got {errors:?}"
        );
        assert!(
            errors[0].contains(EXPORT_KEY),
            "case {case:?}: the error names the object it could not write, got {errors:?}"
        );

        let (status, served) = emulator.object(EXPORT_KEY).await;
        assert_eq!(
            status, 404,
            "case {case:?}: no object may be left at the destination, got {status} with \
             {served:?}"
        );
    }
}

/// An export for an account this service is not initialized in is the modelled
/// `UninitializedAccountException`, ahead of anything about the destination, and records
/// nothing.
#[tokio::test]
async fn an_export_on_an_uninitialized_account_is_refused() {
    let emulator = emulator().await;
    emulator.withdraw_initialization();

    let (status, answer) = start_export(&emulator, EXPORT_KEY, json!({})).await;
    assert_eq!(
        (status, error_code(&answer)),
        (400, UNINITIALIZED),
        "an uninitialized account must be {UNINITIALIZED}, got {status} with {answer:?}"
    );

    {
        let state = emulator.store();
        let store = state.lock();
        assert!(
            store.exports_of(EMULATOR_ACCOUNT).is_empty(),
            "a refused export records nothing, got {:?}",
            store.exports_of(EMULATOR_ACCOUNT).len()
        );
    }
    let (status, answer) = emulator.call("ListExports", &json!({})).await;
    assert_eq!(
        (status, error_code(&answer)),
        (400, UNINITIALIZED),
        "the listing reads the same account gate, got {status} with {answer:?}"
    );
    let (status, served) = emulator.object(EXPORT_KEY).await;
    assert_eq!(
        status, 404,
        "a refused export writes no object, got {status} with {served:?}"
    );
}

/// The listing reports the account's exports, pages them with a cursor of its own and
/// filters them by id; a `nextToken` it never issued is this service's fixed
/// `ValidationException`.
#[tokio::test]
async fn the_listing_pages_and_filters_the_accounts_exports() {
    let emulator = emulator().await;
    let keys = ["exports/first.csv", "exports/second.csv", "exports/third.csv"];
    let mut started_ids: Vec<String> = Vec::new();
    for key in keys {
        let task = started(&emulator, key, key, json!({})).await;
        started_ids.push(task["exportID"].as_str().unwrap_or_default().to_string());
    }

    // Every export, in the order they were started.
    let listed = list_exports(&emulator, &json!({})).await;
    let reported: Vec<String> = listed["items"]
        .as_array()
        .unwrap_or_else(|| panic!("ListExports answered no items: {listed:?}"))
        .iter()
        .map(|task| task["exportID"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        reported, started_ids,
        "the listing reports every export of the account once, got {reported:?}"
    );
    assert!(
        listed["nextToken"].is_null(),
        "a page that holds every export issues no cursor, got {:?}",
        listed["nextToken"]
    );

    // And one at a time, following the cursor it issues.
    let mut paged: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut request = json!({"maxResults": 1});
        if let Some(cursor) = token.as_deref() {
            request["nextToken"] = json!(cursor);
        }
        let page = list_exports(&emulator, &request).await;
        let items = page["items"]
            .as_array()
            .unwrap_or_else(|| panic!("ListExports answered no items: {page:?}"));
        assert_eq!(
            items.len(),
            1,
            "a page of one holds one export, got {items:?}"
        );
        paged.push(items[0]["exportID"].as_str().unwrap_or_default().to_string());
        token = page["nextToken"].as_str().map(str::to_string);
        if token.is_none() {
            break;
        }
        assert!(
            paged.len() <= keys.len(),
            "following the cursor must end, got {paged:?}"
        );
    }
    assert_eq!(
        paged, started_ids,
        "following the cursor reports every export exactly once, got {paged:?}"
    );

    // A filter selects exactly the exports it names.
    let wanted = &started_ids[1];
    let task = export(&emulator, "one id", wanted).await;
    assert_eq!(
        task["s3Key"].as_str(),
        Some(keys[1]),
        "the filtered export is the one its id names, got {task:?}"
    );

    // A cursor this service never issued cannot be resumed from.
    let (status, answer) = emulator
        .call("ListExports", &json!({"nextToken": "sim2real-unissued-page-marker"}))
        .await;
    assert_eq!(
        (status, error_code(&answer)),
        (400, "ValidationException"),
        "an unissued cursor must be refused, got {status} with {answer:?}"
    );
    assert_eq!(
        answer["message"].as_str(),
        Some("Validation failed"),
        "the refusal carries this service's fixed sentence, got {answer:?}"
    );
}

/// The destination keys the modelled `S3Key` pattern (`^[^\x00]{1,1020}\.csv$`) refuses: the
/// front end answers them, so the operation is never reached. The recorded non-`.csv` key is
/// the first row.
fn refused_keys() -> Vec<(&'static str, String)> {
    vec![
        (
            "a key naming another file type",
            "exports/plan.json".to_string(),
        ),
        ("a key with no suffix at all", "exports/plan".to_string()),
        (
            "a suffix in another case, which the pattern does not match",
            "exports/plan.CSV".to_string(),
        ),
        (
            "a compressed sheet, whose suffix does not end the key",
            "exports/plan.csv.gz".to_string(),
        ),
        ("the suffix alone, with nothing before it", ".csv".to_string()),
        ("an empty key", String::new()),
        (
            "one character past the modelled maximum before the suffix",
            format!("{}.csv", "x".repeat(1021)),
        ),
    ]
}

/// The destination keys it allows, including at each published bound.
fn accepted_keys() -> Vec<(&'static str, String)> {
    vec![
        ("the shortest key the pattern allows", "a.csv".to_string()),
        ("a key with a prefix", EXPORT_KEY.to_string()),
        (
            "a key at the modelled maximum before the suffix",
            format!("{}.csv", "x".repeat(1020)),
        ),
    ]
}

/// A `s3Key` outside the modelled pattern is the front end's `BadRequestException` and
/// reaches no handler; one inside it reaches the operation, which exports to it.
#[tokio::test]
async fn a_destination_key_outside_the_modelled_pattern_is_refused() {
    let emulator = emulator().await;

    for (case, key) in refused_keys() {
        let (status, answer) = start_export(&emulator, &key, json!({})).await;
        assert_eq!(
            (status, error_code(&answer)),
            (400, BAD_REQUEST),
            "case {case:?}: expected 400 {BAD_REQUEST}, got {status} with {answer:?}"
        );
        let state = emulator.store();
        let store = state.lock();
        assert!(
            store.exports_of(EMULATOR_ACCOUNT).is_empty(),
            "case {case:?}: a refused key records no export, got {:?}",
            store.exports_of(EMULATOR_ACCOUNT).len()
        );
    }

    for (case, key) in accepted_keys() {
        let task = started(&emulator, case, &key, json!({})).await;
        assert_eq!(
            task["s3Key"].as_str(),
            Some(key.as_str()),
            "case {case:?}: the task echoes the key it was pointed at, got {task:?}"
        );
    }
}
