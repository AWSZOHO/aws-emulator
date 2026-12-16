// SPDX-License-Identifier: CC0-1.0

//! What this service's `Wave` projection says about ARCHIVAL and about the status it
//! aggregates, end to end over HTTP.
//!
//! THE RULE UNDER TEST: a wave's archival status is recorded by archiving (or unarchiving)
//! it and by nothing else, so the answer to the call that CREATES one carries no archival
//! status at all — `Wave.isArchived` targets `smithy.api#Boolean` with no `@default`
//! (`smithy_query(query="shape",shape="com.amazonaws.mgn#Wave")`), so an unset value is
//! absent from the body rather than reported as `false` — while every READ of the wave
//! reports its status, which is "not archived" until an archive records otherwise. The
//! status a wave AGGREGATES is a value from the moment the record exists: a wave no
//! application of which reports a replication problem is `HEALTHY`
//! (`smithy_query(query="shape",shape="com.amazonaws.mgn#WaveHealthStatus")` declares
//! `HEALTHY`, `LAGGING`, `ERROR`), so every answer carrying the record reports
//! `waveAggregatedStatus.healthStatus` — the create's, the archive's, the unarchive's and
//! each element of a `ListWaves` page, whatever its position on it — and the tag container
//! travels with it, as the empty map when the wave carries no tag.
//!
//! The rows differ along what the create request carries — a name alone, a description, no
//! tag member at all, an explicitly empty tag map, several pairs, the served account named
//! explicitly, and the modelled maxima (`name` @length 1..256, `description` @length
//! 0..600). The recorded `CreateWave(name=…, tags=…)` is ONE row.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and reads the record back through
//! this service's own operations. The harness (`Mgn`) is the one `application_lifecycle.rs`
//! defines.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::application_lifecycle::{Mgn, EMULATOR_ACCOUNT};

/// `CreateWave`'s modelled success status
/// (`smithy_query(query="operation",operation="CreateWave")`: `http.code` 201).
const CREATE_STATUS: u16 = 201;

/// The modelled success status of every operation that answers a STORED wave:
/// `ListWaves`, `ArchiveWave` and `UnarchiveWave` are all 200.
const OK: u16 = 200;

/// The `WaveHealthStatus` of a wave no application of which reports a replication problem.
const HEALTHY: &str = "HEALTHY";

/// The `WaveProgressStatus` of a wave nothing has started migrating — the state every wave
/// is created in.
const NOT_STARTED: &str = "NOT_STARTED";

/// The class a created wave spans: what the create request carries.
fn create_rows() -> Vec<(&'static str, Value)> {
    vec![
        ("a name alone", json!({"name": "cutover-wave"})),
        (
            "a name and a description",
            json!({"name": "wave two", "description": "the second wave"}),
        ),
        (
            "an explicitly empty tag map",
            json!({"name": "empty-tags", "tags": {}}),
        ),
        (
            "several tag pairs",
            json!({"name": "tagged", "tags": {"env": "dev", "team": "migration"}}),
        ),
        (
            "the served account named explicitly",
            json!({"name": "explicit-account", "accountID": EMULATOR_ACCOUNT}),
        ),
        (
            "the modelled maximum name and description",
            json!({"name": "n".repeat(256), "description": "d".repeat(600)}),
        ),
    ]
}

/// `CreateWave` with `request`, asserting its modelled status and answering the record it
/// reported.
async fn create(mgn: &Mgn, case: &str, request: &Value) -> Value {
    let (status, created) = mgn.call("CreateWave", request).await;
    assert_eq!(
        status, CREATE_STATUS,
        "case {case:?}: CreateWave expected {CREATE_STATUS}, got {status} with {created:?}"
    );
    created
}

/// `operation` with `request`, asserting the modelled 200 and answering the record it
/// reported.
async fn answered(mgn: &Mgn, case: &str, operation: &str, request: &Value) -> Value {
    let (status, body) = mgn.call(operation, request).await;
    assert_eq!(
        status, OK,
        "case {case:?}: {operation} expected {OK}, got {status} with {body:?}"
    );
    body
}

/// The `waveID` the record `answered` carries.
fn id_of(case: &str, answered: &Value) -> String {
    answered["waveID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no waveID in {answered:?}"))
        .to_string()
}

/// The `arn` the record `answered` carries — what an element of a page is addressed by, so
/// an assertion reads the element for a wave and never "the first one on the page".
fn arn_of(case: &str, answered: &Value) -> String {
    answered["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no arn in {answered:?}"))
        .to_string()
}

/// The tag container a create carrying `request` owes every later answer: the pairs it
/// named, and the empty map when it named none.
fn requested_tags(request: &Value) -> Value {
    request.get("tags").cloned().unwrap_or_else(|| json!({}))
}

/// Assert that `record` reports the status a wave aggregates — the health it is in and the
/// applications it holds — and answer the progress it reports.
fn aggregated_progress(
    case: &str,
    answered_by: &str,
    record: &Value,
    total_applications: u64,
) -> Option<String> {
    let status = &record["waveAggregatedStatus"];
    assert_eq!(
        status["healthStatus"].as_str(),
        Some(HEALTHY),
        "case {case:?}: {answered_by} must report a wave aggregating nothing unhealthy as \
         {HEALTHY}, got {status:?}"
    );
    assert_eq!(
        status["totalApplications"].as_u64(),
        Some(total_applications),
        "case {case:?}: {answered_by} must count the wave's applications, got {status:?}"
    );
    status["progressStatus"].as_str().map(str::to_string)
}

/// Assert that `record` carries the tag container `owed`.
fn assert_tag_container(case: &str, answered_by: &str, owed: &Value, record: &Value) {
    assert_eq!(
        record.get("tags"),
        Some(owed),
        "case {case:?}: {answered_by} must carry the tag container {owed:?}, got {:?}",
        record.get("tags")
    );
}

/// Every element of every `ListWaves` page, walked at `max_results` elements a page through
/// the token the previous page answered, keyed by the `arn` each element carries.
async fn every_listed(mgn: &Mgn, case: &str, max_results: usize) -> BTreeMap<String, Value> {
    let mut found: BTreeMap<String, Value> = BTreeMap::new();
    let mut token: Option<String> = None;
    // A generous bound on the pages one listing can take, so a token that never settles
    // fails the case instead of looping forever.
    for _ in 0..64 {
        let mut request = json!({"maxResults": max_results});
        if let Some(token) = &token {
            request["nextToken"] = json!(token);
        }
        let page = answered(mgn, case, "ListWaves", &request).await;
        for item in page["items"].as_array().cloned().unwrap_or_default() {
            found.insert(arn_of(case, &item), item);
        }
        match page["nextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => return found,
        }
    }
    panic!("case {case:?}: the listing never stopped answering a nextToken")
}

/// A create records no archival status, so its answer carries none; every read of the wave
/// reports one, and a wave nothing has archived is not archived. The health the record
/// aggregates and its tag container are reported by both.
#[tokio::test]
async fn the_create_answer_carries_no_archival_status_while_every_read_reports_one() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    for (case, request) in create_rows() {
        let created = create(&mgn, case, &request).await;
        assert_eq!(
            created.get("isArchived"),
            None,
            "case {case:?}: the create answer must carry no isArchived, got {:?}",
            created.get("isArchived")
        );
        assert_eq!(
            aggregated_progress(case, "CreateWave", &created, 0),
            Some(NOT_STARTED.to_string()),
            "case {case:?}: a created wave has started nothing, got {created:?}"
        );
        assert_tag_container(case, "CreateWave", &requested_tags(&request), &created);

        let id = id_of(case, &created);
        let listed = answered(
            &mgn,
            case,
            "ListWaves",
            &json!({"filters": {"waveIDs": [id]}}),
        )
        .await;
        let item = listed["items"][0].clone();
        assert_eq!(
            item["isArchived"].as_bool(),
            Some(false),
            "case {case:?}: a read of a wave nothing archived must report isArchived false, \
             got {item:?}"
        );
        aggregated_progress(case, "ListWaves", &item, 0);
        assert_tag_container(case, "ListWaves", &requested_tags(&request), &item);
    }
}

/// Archiving a wave records the status the archive's own answer, a later restore and every
/// element of a `ListWaves` page then report — each of them carrying the health the record
/// aggregates and its tag container, whatever the element's position on the page.
#[tokio::test]
async fn archiving_records_the_status_every_answer_and_page_element_reports_with_health() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    // Every row of the class lives in ONE account, so one listing carries them all; every
    // other row is archived, so what an element reports follows its own recorded status and
    // not its position on the page.
    let mut owed: BTreeMap<String, (Value, bool)> = BTreeMap::new();
    for (index, (case, request)) in create_rows().into_iter().enumerate() {
        let created = create(&mgn, case, &request).await;
        let arn = arn_of(case, &created);
        let id = id_of(case, &created);
        let tags = requested_tags(&request);
        let archived_row = index % 2 == 0;
        if archived_row {
            let archived = answered(&mgn, case, "ArchiveWave", &json!({"waveID": id})).await;
            assert_eq!(
                archived["isArchived"].as_bool(),
                Some(true),
                "case {case:?}: the archive's answer must report isArchived true, got \
                 {archived:?}"
            );
            aggregated_progress(case, "ArchiveWave", &archived, 0);
            assert_tag_container(case, "ArchiveWave", &tags, &archived);
        } else {
            // A wave archived and brought back reports the status the restore recorded.
            let archived = answered(&mgn, case, "ArchiveWave", &json!({"waveID": id.clone()})).await;
            assert_eq!(
                archived["isArchived"].as_bool(),
                Some(true),
                "case {case:?}: the archive's answer must report isArchived true, got \
                 {archived:?}"
            );
            let restored = answered(&mgn, case, "UnarchiveWave", &json!({"waveID": id})).await;
            assert_eq!(
                restored["isArchived"].as_bool(),
                Some(false),
                "case {case:?}: the restore's answer must report isArchived false, got \
                 {restored:?}"
            );
            aggregated_progress(case, "UnarchiveWave", &restored, 0);
            assert_tag_container(case, "UnarchiveWave", &tags, &restored);
        }
        owed.insert(arn, (tags, archived_row));
    }

    // Pages of one, of two, of exactly the set and of one more than it: the same record for
    // the same wave, wherever it falls.
    for size in [1usize, 2, owed.len(), owed.len() + 1] {
        let reached = format!("pages of {size}");
        let listed = every_listed(&mgn, &reached, size).await;
        assert_eq!(
            listed.len(),
            owed.len(),
            "case {reached:?}: the listing must carry every wave, got {listed:?}"
        );
        for (arn, (tags, archived)) in &owed {
            let item = listed
                .get(arn)
                .unwrap_or_else(|| panic!("case {reached:?}: {arn:?} is not listed"));
            assert_eq!(
                item["isArchived"].as_bool(),
                Some(*archived),
                "case {reached:?}: {arn:?} must be listed with the archival status it was \
                 left in ({archived}), got {item:?}"
            );
            aggregated_progress(&reached, "ListWaves", item, 0);
            assert_tag_container(&reached, "ListWaves", tags, item);
        }
    }
}
