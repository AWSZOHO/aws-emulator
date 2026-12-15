// SPDX-License-Identifier: CC0-1.0

//! Taking the migration plan OUT and putting an edited copy of it BACK, end to end over HTTP,
//! for records the control plane placed: `CreateWave`, `CreateApplication` and
//! `AssociateApplications`, then `StartExport`, then `StartImport` of the exported row.
//!
//! RULE under test. Every row of an exported inventory sheet names the records it carries by
//! the IDENTITY each of them is addressed by — the account holding them, the Region they live
//! in, and each entity's own id beside its properties — so a caller can edit any part of that
//! row and import it again to change exactly those records: an import places a row on the
//! record its id names, whatever the row says about the record's NAME, and says nothing about a
//! property or a membership whose column the row does not carry. A re-imported row therefore
//! modifies one record and creates none, leaves the application in the wave it was associated
//! with, and leaves the account carrying one application rather than a second one under the
//! same name.
//!
//! The rows below differ along what the edited sheet CARRIES: the application's own id and one
//! changed property, the whole exported row with a changed property, and the identity columns
//! with a changed NAME — the case a placement by name could not serve at all. The records are
//! placed through the service's own control plane (an association, not an import), so what the
//! export names is what `CreateWave`/`CreateApplication` minted.
//!
//! Every assertion goes through the router's `dispatch`, and the object store is mounted beside
//! this service on one engine, so the sheet is read back out of Amazon S3 itself. The harness is
//! the `Imports` one `inventory_import.rs` defines, with the export helpers of
//! `inventory_export.rs`; what an export writes into its header row is that suite's own rule.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::application_lifecycle::{EMULATOR_ACCOUNT, REGION};
use crate::inventory_export::{
    emulator, row_by_heading, settled as export_settled, started as export_started,
};
use crate::inventory_import::{counts, Imports};

/// The key an export below delivers the plan to, and the key the edited copy is staged back
/// under. `.csv`, as the modelled `S3Key` pattern (`^[^\x00]{1,1020}\.csv$`) requires.
const PLAN_KEY: &str = "plan/export.csv";
const EDITED_KEY: &str = "plan/edited.csv";

/// The wave and the application the control plane places, and what the application carries
/// before an edited row is imported onto it.
const WAVE_NAME: &str = "cutover-wave";
const APPLICATION_NAME: &str = "billing";
const DESCRIPTION_BEFORE: &str = "before";

/// What a caller edits the exported row into: the case, the sheet built from the row the export
/// delivered, and what the application the row names must carry once the import has settled.
struct Edit {
    case: &'static str,
    /// The edited sheet, built from the exported row so every id in it is one the export named.
    sheet: fn(&BTreeMap<String, String>) -> String,
    /// The application's `name` and `description` after the re-import.
    name: &'static str,
    description: &'static str,
}

/// What `row` carries under `heading`, which the export must have written.
fn field(row: &BTreeMap<String, String>, heading: &str) -> String {
    row.get(heading)
        .cloned()
        .unwrap_or_else(|| panic!("the exported row carries no {heading:?} column: {row:?}"))
}

/// The edits this suite spans, each a sheet a client could have written out of the delivered
/// one in a spreadsheet.
fn edits() -> Vec<Edit> {
    vec![
        Edit {
            case: "the application's own id and a new description",
            sheet: |row| {
                format!(
                    "mgn:app:id,mgn:app:description\n{},after\n",
                    field(row, "mgn:app:id")
                )
            },
            name: APPLICATION_NAME,
            description: "after",
        },
        Edit {
            case: "the whole exported row with a new description",
            sheet: |row| {
                format!(
                    "mgn:account-id,mgn:region,mgn:wave:id,mgn:wave:name,mgn:app:id,\
                     mgn:app:name,mgn:app:description\n\
                     {},{},{},{},{},{},after\n",
                    field(row, "mgn:account-id"),
                    field(row, "mgn:region"),
                    field(row, "mgn:wave:id"),
                    field(row, "mgn:wave:name"),
                    field(row, "mgn:app:id"),
                    field(row, "mgn:app:name"),
                )
            },
            name: APPLICATION_NAME,
            description: "after",
        },
        Edit {
            case: "the identity columns and a new application name",
            sheet: |row| {
                format!(
                    "mgn:account-id,mgn:region,mgn:app:id,mgn:app:name\n{},{},{},invoicing\n",
                    field(row, "mgn:account-id"),
                    field(row, "mgn:region"),
                    field(row, "mgn:app:id"),
                )
            },
            name: "invoicing",
            description: DESCRIPTION_BEFORE,
        },
    ]
}

/// `CreateWave`, answering the minted `waveID`.
async fn create_wave(emulator: &Imports, case: &str) -> String {
    let (status, wave) = emulator
        .call("CreateWave", &json!({"name": WAVE_NAME}))
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateWave expected 201, got {status} with {wave:?}"
    );
    wave["waveID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateWave minted no waveID: {wave:?}"))
        .to_string()
}

/// `CreateApplication`, answering the minted `applicationID`.
async fn create_application(emulator: &Imports, case: &str) -> String {
    let (status, created) = emulator
        .call(
            "CreateApplication",
            &json!({"name": APPLICATION_NAME, "description": DESCRIPTION_BEFORE}),
        )
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateApplication expected 201, got {status} with {created:?}"
    );
    created["applicationID"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: CreateApplication minted no applicationID: {created:?}")
        })
        .to_string()
}

/// `AssociateApplications`, asserting the modelled success.
async fn associate(emulator: &Imports, case: &str, wave_id: &str, application_id: &str) {
    let (status, body) = emulator
        .call(
            "AssociateApplications",
            &json!({"waveID": wave_id, "applicationIDs": [application_id]}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssociateApplications expected 200, got {status} with {body:?}"
    );
}

/// The one application `application_id` names, as `ListApplications` filtered on it reports it.
async fn application(emulator: &Imports, case: &str, application_id: &str) -> Value {
    let (status, listed) = emulator
        .call(
            "ListApplications",
            &json!({"filters": {"applicationIDs": [application_id]}}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListApplications expected 200, got {status} with {listed:?}"
    );
    let items = listed["items"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: the id the sheet named must still name exactly one application, got \
         {listed:?}"
    );
    items[0].clone()
}

/// RULE: a row an export delivered names its records by their own identity, so importing an
/// edited copy of it modifies exactly those records in place — whatever the edit changes, and
/// whatever columns it leaves out.
#[tokio::test]
async fn an_edited_export_row_is_imported_onto_the_records_its_identity_names() {
    for edit in edits() {
        let case = edit.case;
        // A fresh emulator per row: each case is about ONE account's one wave and one
        // application, so what the export delivers is that row and nothing else.
        let emulator = emulator().await;
        let wave_id = create_wave(&emulator, case).await;
        let application_id = create_application(&emulator, case).await;
        associate(&emulator, case, &wave_id, &application_id).await;

        let task = export_started(&emulator, case, PLAN_KEY, json!({})).await;
        let export_id = task["exportID"].as_str().unwrap_or_default().to_string();
        let settled = export_settled(&emulator, case, &export_id).await;
        assert_eq!(
            settled["status"].as_str(),
            Some("SUCCEEDED"),
            "case {case:?}: the export must settle SUCCEEDED, got {settled:?}"
        );

        let (status, sheet) = emulator.object(PLAN_KEY).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the exported object must be served, got {status} with {sheet:?}"
        );
        let row = row_by_heading(case, &sheet);
        let identity = (
            row.get("mgn:account-id").map(String::as_str),
            row.get("mgn:region").map(String::as_str),
            row.get("mgn:wave:id").map(String::as_str),
            row.get("mgn:app:id").map(String::as_str),
        );
        assert_eq!(
            identity,
            (
                Some(EMULATOR_ACCOUNT),
                Some(REGION),
                Some(wave_id.as_str()),
                Some(application_id.as_str()),
            ),
            "case {case:?}: the row must name the account, the Region and the ids the control \
             plane minted, got {row:?} in {sheet:?}"
        );
        assert_eq!(
            (
                row.get("mgn:wave:name").map(String::as_str),
                row.get("mgn:app:name").map(String::as_str),
                row.get("mgn:app:description").map(String::as_str),
            ),
            (
                Some(WAVE_NAME),
                Some(APPLICATION_NAME),
                Some(DESCRIPTION_BEFORE)
            ),
            "case {case:?}: the row must carry the records' properties beside their ids, got \
             {row:?} in {sheet:?}"
        );

        // The edited copy, staged and imported the way a client puts its plan back.
        emulator.stage(EDITED_KEY, &(edit.sheet)(&row)).await;
        let started = emulator.started(case, EDITED_KEY, json!({})).await;
        let import_id = started["importID"].as_str().unwrap_or_default().to_string();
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
        assert_eq!(
            counts(summary, "applications"),
            (0, 1),
            "case {case:?}: the re-import must modify the application its id names and create \
             none, got {settled_import:?}"
        );
        assert_eq!(
            counts(summary, "waves"),
            (0, 0),
            "case {case:?}: the edited row changes no wave, got {settled_import:?}"
        );

        let placed = application(&emulator, case, &application_id).await;
        assert_eq!(
            (
                placed["name"].as_str(),
                placed["description"].as_str(),
                placed["waveID"].as_str(),
            ),
            (
                Some(edit.name),
                Some(edit.description),
                Some(wave_id.as_str())
            ),
            "case {case:?}: the application the row named must carry the edit and stay in its \
             wave, got {placed:?}"
        );

        let applications = emulator.applications().await;
        let carrying_the_name: Vec<&Value> = applications
            .iter()
            .filter(|application| application["name"].as_str() == Some(edit.name))
            .collect();
        assert_eq!(
            (applications.len(), carrying_the_name.len()),
            (1, 1),
            "case {case:?}: the account must still hold one application, carrying the edited \
             name once, got {applications:?}"
        );
        let waves = emulator.waves().await;
        assert_eq!(
            (waves.len(), waves.first().and_then(|wave| wave["waveID"].as_str())),
            (1, Some(wave_id.as_str())),
            "case {case:?}: the account must still hold the one wave it was given, got {waves:?}"
        );
    }
}
