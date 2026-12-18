// SPDX-License-Identifier: CC0-1.0

//! What the account-gated ENTRY POINTS of the migration plan answer a client's very FIRST
//! request, end to end over HTTP — the whole record, not just its status line.
//!
//! THE RULE UNDER TEST: an operation whose model declares `UninitializedAccountException`
//! refuses a request only while the account it acts on has no onboarding recorded; the account
//! this emulator serves holds one from the moment its store exists, so on a store nothing has
//! called every such operation answers its own modelled contract in full — `CreateApplication`
//! the minted `Application` with 201, `CreateWave` the minted `Wave` with 201,
//! `DescribeSourceServers` a 200 page whose `items` is the empty list when the account holds no
//! source server, and `StartExport` / `StartImport` a 202 carrying the task they started.
//!
//! The rows differ along what the rule generalises over: WHICH operation reads the gate, WHICH
//! record it owes once the gate is open, the FORM of the request (members present or absent, a
//! one-character name, the modelled maximum name and description lengths, tags, filters, a page
//! size, a destination owner) and whether the request names the account it acts on or leaves it
//! to the signature.
//!
//! What this suite adds to its siblings: they assert the gate's STATUS line on a first call
//! (`served_account_is_onboarded_from_the_start.rs`) or the full record only AFTER an
//! onboarding call (`application_lifecycle.rs`, `wave_and_connector_lifecycle.rs`,
//! `inventory_export.rs`), and `StartExport` had no first-call row at all. Here the
//! precondition is a store nothing has called and the assertion is every member of the record.
//! The REFUSAL side of the same gate — the account whose record was taken back out, and the
//! linked account this emulator presents no credentials for — stays where it lives:
//! `served_account_is_onboarded_from_the_start.rs`, `account_gate_needs_onboarding.rs`,
//! `inventory_export.rs` and `import_runs_without_onboarding.rs`.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives. The harness (`Imports`, which mounts
//! the object store beside this service on one engine, so an export and an import reach real
//! object bytes) is the one `inventory_import.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, EMULATOR_ACCOUNT, REGION};
use crate::inventory_import::{Imports, BUCKET, RUNNING_STATUSES};

/// The refusal that must NEVER answer the account this emulator serves on a store nothing has
/// called (`smithy_query(query="operation",operation="CreateApplication")`:
/// `UninitializedAccountException`, `httpError` 400).
const UNINITIALIZED: &str = "UninitializedAccountException";

/// The success statuses the model states for the entry points below
/// (`smithy_query(query="operation",operation="CreateApplication,CreateWave,
/// DescribeSourceServers,StartExport,StartImport")`: `http.code` 201, 201, 200, 202, 202).
const CREATED: u16 = 201;
const READ: u16 = 200;
const ACCEPTED: u16 = 202;

/// The health and progress a resource nothing has started migrating aggregates, from the
/// model's `ApplicationHealthStatus` / `WaveHealthStatus` (`HEALTHY`, `LAGGING`, `ERROR`) and
/// `ApplicationProgressStatus` (`NOT_STARTED`, `IN_PROGRESS`, `COMPLETED`).
const HEALTHY: &str = "HEALTHY";
const NOT_STARTED: &str = "NOT_STARTED";

/// `progressPercentage` of a task that has only just been started: the model's
/// `PositiveInteger`-free `Float` member, which this service reports as 0 until the task
/// settles.
const NO_PROGRESS_YET: f64 = 0.0;

/// Whether `value` is a minted id of the modelled form `prefix` + 17 `[0-9a-zA-Z]` characters —
/// the shape `ApplicationID` (`^app-[0-9a-zA-Z]{17}$`), `WaveID` (`^wave-[0-9a-zA-Z]{17}$`),
/// `ExportID` (`^export-[0-9a-zA-Z]{17}$`) and `ImportID` (`^import-[0-9a-zA-Z]{17}$`) all
/// declare.
fn is_minted_id(value: &str, prefix: &str) -> bool {
    value.len() == prefix.len() + 17
        && value.starts_with(prefix)
        && value[prefix.len()..]
            .chars()
            .all(|character| character.is_ascii_alphanumeric())
}

/// The model's `ISO8601DatetimeString`: `YYYY-MM-DDTHH:MM:SS(.<digits>)?Z`, 19..32 characters.
fn is_iso8601_z(value: &str) -> bool {
    if !(19..=32).contains(&value.len()) || !value.ends_with('Z') {
        return false;
    }
    let separators_in_place = value.char_indices().take(19).all(|(index, character)| {
        match index {
            4 | 7 => character == '-',
            10 => character == 'T',
            13 | 16 => character == ':',
            _ => character.is_ascii_digit(),
        }
    });
    let fraction = &value[19..value.len() - 1];
    separators_in_place
        && (fraction.is_empty()
            || (fraction.starts_with('.')
                && fraction.len() > 1
                && fraction[1..].chars().all(|c| c.is_ascii_digit())))
}

/// The tags a request named, as the container every record carries: the empty map when it
/// named none.
fn expected_tags(request: &Value) -> Value {
    request.get("tags").cloned().unwrap_or_else(|| json!({}))
}

/// Assert that `answer` is not this service's account refusal: the account this emulator serves
/// must never be told to onboard itself.
fn assert_not_refused(case: &str, operation: &str, status: u16, answer: &Value) {
    assert_ne!(
        error_code(answer),
        UNINITIALIZED,
        "case {case:?}: {operation} must never tell the account this emulator serves to onboard \
         itself, got {status} with {answer:?}"
    );
}

/// The `CreateApplication` and `CreateWave` request forms the rule is read over: the same class
/// serves both operations, since both take a `name`, an optional `description`, optional `tags`
/// and an optional `accountID` (`smithy_query(query="operation",operation="CreateApplication,
/// CreateWave")`). `ApplicationName` / `WaveName` are `@length` 1..256 and
/// `ApplicationDescription` / `WaveDescription` are `@length` 0..600, so the longest row below
/// is the longest create either accepts.
fn create_forms(name_stem: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("a name only", json!({ "name": format!("{name_stem}-plain") })),
        (
            "a name, a description and one tag",
            json!({
                "name": format!("{name_stem} with a description"),
                "description": "demo",
                "tags": {"env": "dev"},
            }),
        ),
        (
            "several tags",
            json!({
                "name": format!("{name_stem}-tagged"),
                "tags": {"env": "prod", "team": "migration", "cost-center": "4711"},
            }),
        ),
        (
            "a single-character name and an empty description",
            json!({"name": "a", "description": ""}),
        ),
        (
            "the modelled maximum name and description lengths",
            json!({"name": "n".repeat(256), "description": "d".repeat(600)}),
        ),
        (
            "the caller's own account named explicitly",
            json!({
                "name": format!("{name_stem}-explicit-account"),
                "accountID": EMULATOR_ACCOUNT,
            }),
        ),
    ]
}

/// RULE: the FIRST `CreateApplication` of a store nothing has called IS the create — the account
/// this emulator serves needs no onboarding call ahead of it — answering the modelled 201 with
/// the whole minted record: an `applicationID` of the modelled shape, the ARN naming this
/// region, the account and that id, the name, description and tags the request carried, the
/// aggregated status of an application nothing has started migrating, and the two instants the
/// create stamped.
#[tokio::test]
async fn create_application_answers_the_whole_application_on_a_first_call() {
    for (case, request) in create_forms("billing") {
        // A store nothing has called: no onboarding request precedes the create.
        let emulator = Imports::fresh().await;

        let (status, created) = emulator.call("CreateApplication", &request).await;
        assert_not_refused(case, "CreateApplication", status, &created);
        assert_eq!(
            status, CREATED,
            "case {case:?}: CreateApplication expected {CREATED}, got {status} with {created:?}"
        );

        let application_id = created["applicationID"].as_str().unwrap_or_default();
        assert!(
            is_minted_id(application_id, "app-"),
            "case {case:?}: expected an applicationID matching ^app-[0-9a-zA-Z]{{17}}$, got \
             {application_id:?}"
        );
        assert_eq!(
            created["arn"].as_str(),
            Some(
                format!("arn:aws:mgn:{REGION}:{EMULATOR_ACCOUNT}:application/{application_id}")
                    .as_str()
            ),
            "case {case:?}: the ARN must name this region, the served account and the minted id, \
             got {:?}",
            created["arn"]
        );
        assert_eq!(
            (created["name"].clone(), created["description"].clone()),
            (request["name"].clone(), request["description"].clone()),
            "case {case:?}: the record must carry the name and description the request did, got \
             {created:?}"
        );
        assert_eq!(
            created.get("tags").cloned(),
            Some(expected_tags(&request)),
            "case {case:?}: the tag container must carry the request's tags, got {:?}",
            created.get("tags")
        );

        let aggregated = &created["applicationAggregatedStatus"];
        assert_eq!(
            (
                aggregated["healthStatus"].as_str(),
                aggregated["progressStatus"].as_str(),
                aggregated["totalSourceServers"].as_i64(),
            ),
            (Some(HEALTHY), Some(NOT_STARTED), Some(0)),
            "case {case:?}: a just-created application aggregates no source server and has not \
             started migrating, got {aggregated:?}"
        );
        assert!(
            is_iso8601_z(aggregated["lastUpdateDateTime"].as_str().unwrap_or_default()),
            "case {case:?}: applicationAggregatedStatus.lastUpdateDateTime must be an \
             ISO8601 ...Z string, got {aggregated:?}"
        );
        let created_at = created["creationDateTime"].as_str().unwrap_or_default();
        assert!(
            is_iso8601_z(created_at),
            "case {case:?}: creationDateTime must be an ISO8601 ...Z string, got {created_at:?}"
        );
        assert_eq!(
            created["lastModifiedDateTime"].as_str(),
            Some(created_at),
            "case {case:?}: an untouched application was last modified when it was created, got \
             {created:?}"
        );

        // The record the first call answered is the record this service's own listing reports,
        // so the create wrote state rather than composing an answer.
        let listed = emulator.applications().await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: exactly the created application must be listed, got {listed:?}"
        );
        assert_eq!(
            listed[0]["applicationID"].as_str(),
            Some(application_id),
            "case {case:?}: the listed application must be the created one, got {listed:?}"
        );
    }
}

/// RULE: the FIRST `CreateWave` of a store nothing has called IS the create, answering the
/// modelled 201 with the whole minted record: a `waveID` of the modelled shape, the ARN naming
/// this region, the account and that id, the name, description and tags the request carried, the
/// aggregated status of a wave holding no application yet, and the two instants the create
/// stamped.
#[tokio::test]
async fn create_wave_answers_the_whole_wave_on_a_first_call() {
    for (case, request) in create_forms("cutover") {
        let emulator = Imports::fresh().await;

        let (status, created) = emulator.call("CreateWave", &request).await;
        assert_not_refused(case, "CreateWave", status, &created);
        assert_eq!(
            status, CREATED,
            "case {case:?}: CreateWave expected {CREATED}, got {status} with {created:?}"
        );

        let wave_id = created["waveID"].as_str().unwrap_or_default();
        assert!(
            is_minted_id(wave_id, "wave-"),
            "case {case:?}: expected a waveID matching ^wave-[0-9a-zA-Z]{{17}}$, got {wave_id:?}"
        );
        assert_eq!(
            created["arn"].as_str(),
            Some(format!("arn:aws:mgn:{REGION}:{EMULATOR_ACCOUNT}:wave/{wave_id}").as_str()),
            "case {case:?}: the ARN must name this region, the served account and the minted id, \
             got {:?}",
            created["arn"]
        );
        assert_eq!(
            (created["name"].clone(), created["description"].clone()),
            (request["name"].clone(), request["description"].clone()),
            "case {case:?}: the record must carry the name and description the request did, got \
             {created:?}"
        );
        assert_eq!(
            created.get("tags").cloned(),
            Some(expected_tags(&request)),
            "case {case:?}: the tag container must carry the request's tags, got {:?}",
            created.get("tags")
        );

        let aggregated = &created["waveAggregatedStatus"];
        assert_eq!(
            (
                aggregated["healthStatus"].as_str(),
                aggregated["progressStatus"].as_str(),
                aggregated["totalApplications"].as_i64(),
            ),
            (Some(HEALTHY), Some(NOT_STARTED), Some(0)),
            "case {case:?}: a just-created wave holds no application and has not started \
             migrating, got {aggregated:?}"
        );
        let created_at = created["creationDateTime"].as_str().unwrap_or_default();
        assert!(
            is_iso8601_z(created_at),
            "case {case:?}: creationDateTime must be an ISO8601 ...Z string, got {created_at:?}"
        );
        assert_eq!(
            created["lastModifiedDateTime"].as_str(),
            Some(created_at),
            "case {case:?}: an untouched wave was last modified when it was created, got \
             {created:?}"
        );

        let listed = emulator.waves().await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: exactly the created wave must be listed, got {listed:?}"
        );
        assert_eq!(
            listed[0]["waveID"].as_str(),
            Some(wave_id),
            "case {case:?}: the listed wave must be the created one, got {listed:?}"
        );
    }
}

/// The `DescribeSourceServers` request forms the empty page is read over: no members, an empty
/// filter container, each filter the model declares on `DescribeSourceServersRequestFilters`
/// (`sourceServerIDs`, `isArchived`, `replicationTypes`, `lifeCycleStates`), a page size, and
/// the account named explicitly
/// (`smithy_query(query="shape",shape="DescribeSourceServersRequestFilters")`).
fn describe_source_server_forms() -> Vec<(&'static str, Value)> {
    vec![
        ("no members at all", json!({})),
        ("an empty filter container", json!({"filters": {}})),
        (
            "filtered to a sourceServerID nothing holds",
            json!({"filters": {"sourceServerIDs": ["s-0123456789abcdefg"]}}),
        ),
        (
            "filtered to the unarchived source servers",
            json!({"filters": {"isArchived": false}}),
        ),
        (
            "filtered to a replication type and a life-cycle state",
            json!({
                "filters": {
                    "replicationTypes": ["AGENT_BASED"],
                    "lifeCycleStates": ["READY_FOR_TEST"],
                }
            }),
        ),
        ("a page size of one", json!({"maxResults": 1})),
        (
            "the caller's own account named explicitly",
            json!({"accountID": EMULATOR_ACCOUNT}),
        ),
    ]
}

/// RULE: the FIRST `DescribeSourceServers` of a store nothing has called is the READ — an
/// account that holds no source server is a successful empty page, not a refusal — so it
/// answers the modelled 200 with `items` present and empty and no `nextToken` for a paginator
/// to follow.
#[tokio::test]
async fn describe_source_servers_answers_an_empty_page_on_a_first_call() {
    for (case, request) in describe_source_server_forms() {
        let emulator = Imports::fresh().await;

        let (status, page) = emulator.call("DescribeSourceServers", &request).await;
        assert_not_refused(case, "DescribeSourceServers", status, &page);
        assert_eq!(
            status, READ,
            "case {case:?}: DescribeSourceServers expected {READ}, got {status} with {page:?}"
        );
        assert_eq!(
            page["items"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: an account holding no source server is an empty items list, got \
             {page:?}"
        );
        assert_eq!(
            page.get("nextToken"),
            None,
            "case {case:?}: a last page carries no nextToken, got {:?}",
            page.get("nextToken")
        );
    }
}

/// The `StartExport` request forms the started task is read over: the destination key, whether
/// the request names the bucket's expected owner, and whether it carries tags
/// (`smithy_query(query="operation",operation="StartExport")`). The modelled `S3Key` pattern
/// `^[^\x00]{1,1020}\.csv$` is why every key below ends `.csv`.
fn export_forms() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("a bucket and a key only", "exports/plan.csv", json!({})),
        (
            "the destination owner named explicitly",
            "exports/owned.csv",
            json!({"s3BucketOwner": EMULATOR_ACCOUNT}),
        ),
        (
            "tags on the task",
            "exports/tagged.csv",
            json!({"tags": {"env": "dev", "team": "migration"}}),
        ),
        (
            "a key in no prefix at all",
            "plan.csv",
            json!({"s3BucketOwner": EMULATOR_ACCOUNT, "tags": {"env": "prod"}}),
        ),
    ]
}

/// RULE: the FIRST `StartExport` of a store nothing has called starts the export, answering the
/// modelled 202 with the whole task: an `exportID` of the modelled shape, the ARN naming this
/// region, the account and that id, the destination the request named, the owner it named or —
/// naming none — the account the export runs for, a running status with no end instant and no
/// progress yet, and the tags the request carried.
#[tokio::test]
async fn start_export_answers_the_whole_task_on_a_first_call() {
    for (case, key, extra) in export_forms() {
        // A store nothing has called, with the destination bucket held by the object store
        // mounted beside this service.
        let emulator = Imports::fresh().await;

        let mut request = json!({"s3Bucket": BUCKET, "s3Key": key});
        if let Some(members) = extra.as_object() {
            for (member, value) in members {
                request[member] = value.clone();
            }
        }
        let (status, answer) = emulator.call("StartExport", &request).await;
        assert_not_refused(case, "StartExport", status, &answer);
        assert_eq!(
            status, ACCEPTED,
            "case {case:?}: StartExport expected {ACCEPTED}, got {status} with {answer:?}"
        );

        let task = &answer["exportTask"];
        let export_id = task["exportID"].as_str().unwrap_or_default();
        assert!(
            is_minted_id(export_id, "export-"),
            "case {case:?}: expected an exportID matching ^export-[0-9a-zA-Z]{{17}}$, got \
             {export_id:?}"
        );
        assert_eq!(
            task["arn"].as_str(),
            Some(format!("arn:aws:mgn:{REGION}:{EMULATOR_ACCOUNT}:export/{export_id}").as_str()),
            "case {case:?}: the ARN must name this region, the served account and the minted id, \
             got {task:?}"
        );
        assert_eq!(
            (
                task["s3Bucket"].as_str(),
                task["s3Key"].as_str(),
                task["s3BucketOwner"].as_str(),
            ),
            (Some(BUCKET), Some(key), Some(EMULATOR_ACCOUNT)),
            "case {case:?}: the task must report the destination and its expected owner, got \
             {task:?}"
        );
        let task_status = task["status"].as_str().unwrap_or_default();
        assert!(
            RUNNING_STATUSES.contains(&task_status),
            "case {case:?}: a task read as it is started is still running, got {task:?}"
        );
        assert_eq!(
            (task["progressPercentage"].as_f64(), task.get("endDateTime")),
            (Some(NO_PROGRESS_YET), None),
            "case {case:?}: a running task has made no progress and has no end instant, got \
             {task:?}"
        );
        assert!(
            is_iso8601_z(task["creationDateTime"].as_str().unwrap_or_default()),
            "case {case:?}: creationDateTime must be an ISO8601 ...Z string, got {task:?}"
        );
        assert_eq!(
            task.get("tags").cloned(),
            Some(expected_tags(&request)),
            "case {case:?}: the tag container must carry the request's tags, got {task:?}"
        );

        // The task the first call answered is the task this service's own listing reports.
        let (status, listed) = emulator
            .call("ListExports", &json!({"filters": {"exportIDs": [export_id]}}))
            .await;
        assert_eq!(
            (status, listed["items"][0]["exportID"].as_str()),
            (READ, Some(export_id)),
            "case {case:?}: ListExports must report the started export, got {status} with \
             {listed:?}"
        );
    }
}

/// The `StartImport` request forms the started task is read over: the object the import is
/// pointed at, whether the request carries an idempotency token, and whether it carries tags
/// (`smithy_query(query="operation",operation="StartImport")`).
fn import_forms() -> Vec<(&'static str, &'static str, &'static str, Value)> {
    vec![
        (
            "the template's own headings, one row, no clientToken",
            "inventory/servers.csv",
            "mgn:wave:name,mgn:app:name,mgn:app:description\n\
             cutover-wave,billing,the billing application\n",
            json!({}),
        ),
        (
            "a clientToken and tags",
            "plan/first.csv",
            "mgn:wave:name,mgn:app:name\ncutover-wave,billing\n",
            json!({"clientToken": "a-first-call-token", "tags": {"team": "migration"}}),
        ),
        (
            "a sheet naming waves only",
            "plan/waves.csv",
            "mgn:wave:name\nfirst-wave\nsecond-wave\n",
            json!({}),
        ),
    ]
}

/// RULE: the FIRST `StartImport` of a store nothing has called starts the import, answering the
/// modelled 202 with the whole task: an `importID` of the modelled shape, the ARN naming this
/// region, the account and that id, the object it was pointed at, a running status with no end
/// instant and no progress yet, the summary container, and the tags the request carried.
///
/// What the import PLACES, and how its task settles, is `import_runs_without_onboarding.rs`;
/// this row set is about the 202 answer itself.
#[tokio::test]
async fn start_import_answers_the_whole_task_on_a_first_call() {
    for (case, key, sheet, extra) in import_forms() {
        let emulator = Imports::fresh().await;
        emulator.stage(key, sheet).await;

        let (status, answer) = emulator.start(key, extra.clone()).await;
        assert_not_refused(case, "StartImport", status, &answer);
        assert_eq!(
            status, ACCEPTED,
            "case {case:?}: StartImport expected {ACCEPTED}, got {status} with {answer:?}"
        );

        let task = &answer["importTask"];
        let import_id = task["importID"].as_str().unwrap_or_default();
        assert!(
            is_minted_id(import_id, "import-"),
            "case {case:?}: expected an importID matching ^import-[0-9a-zA-Z]{{17}}$, got \
             {import_id:?}"
        );
        assert_eq!(
            task["arn"].as_str(),
            Some(format!("arn:aws:mgn:{REGION}:{EMULATOR_ACCOUNT}:import/{import_id}").as_str()),
            "case {case:?}: the ARN must name this region, the served account and the minted id, \
             got {task:?}"
        );
        assert_eq!(
            (
                task["s3BucketSource"]["s3Bucket"].as_str(),
                task["s3BucketSource"]["s3Key"].as_str(),
            ),
            (Some(BUCKET), Some(key)),
            "case {case:?}: the task must echo the object it was pointed at, got {task:?}"
        );
        let task_status = task["status"].as_str().unwrap_or_default();
        assert!(
            RUNNING_STATUSES.contains(&task_status),
            "case {case:?}: a task read as it is started is still running, got {task:?}"
        );
        assert_eq!(
            (task["progressPercentage"].as_f64(), task.get("endDateTime")),
            (Some(NO_PROGRESS_YET), None),
            "case {case:?}: a running task has made no progress and has no end instant, got \
             {task:?}"
        );
        assert!(
            is_iso8601_z(task["creationDateTime"].as_str().unwrap_or_default()),
            "case {case:?}: creationDateTime must be an ISO8601 ...Z string, got {task:?}"
        );
        assert!(
            task["summary"].is_object(),
            "case {case:?}: the task must carry its summary container, got {task:?}"
        );
        assert_eq!(
            task.get("tags").cloned(),
            Some(expected_tags(&extra)),
            "case {case:?}: the tag container must carry the request's tags, got {task:?}"
        );

        // The task the first call answered is the task this service's own listing reports.
        let listed = emulator
            .list_imports(&json!({"filters": {"importIDs": [import_id]}}))
            .await;
        assert_eq!(
            listed["items"][0]["importID"].as_str(),
            Some(import_id),
            "case {case:?}: ListImports must report the started import, got {listed:?}"
        );
    }
}
