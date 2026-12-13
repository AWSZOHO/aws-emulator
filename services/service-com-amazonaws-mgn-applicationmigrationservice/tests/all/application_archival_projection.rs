// SPDX-License-Identifier: CC0-1.0

//! What this service's `Application` projection says about ARCHIVAL, end to end over
//! HTTP.
//!
//! THE RULE UNDER TEST: an application's archival status is recorded by archiving (or
//! unarchiving) it and by nothing else, so the answer to the call that CREATES one carries
//! no archival status at all — `Application.isArchived` targets `smithy.api#Boolean` with
//! no `@default`
//! (`smithy_query(query="shape",shape="com.amazonaws.mgn#Application")`), so an unset
//! value is absent from the body rather than reported as `false` — while every READ of the
//! application reports its status, which is "not archived" until an archive records
//! otherwise. Archiving an application is the end of migrating it, so the call that
//! records the status also completes the application's aggregated progress
//! (`ApplicationProgressStatus` declares `NOT_STARTED`, `IN_PROGRESS` and `COMPLETED`:
//! `smithy_query(query="shape",shape="com.amazonaws.mgn#ApplicationProgressStatus")`),
//! which every answer that carries the record then reports — the archive's own answer and
//! each element of a `ListApplications` page, whatever its position on it — while the
//! health it aggregates and the source servers it counts stay as they stood.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and reads the record back through
//! the service's own operations. The harness (`Mgn`) is the one `application_lifecycle.rs`
//! defines.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::application_lifecycle::{Mgn, EMULATOR_ACCOUNT};

/// `CreateApplication`'s modelled success status
/// (`smithy_query(query="operation",operation="CreateApplication")`: `http.code` 201).
const CREATE_STATUS: u16 = 201;

/// The modelled success status of the operations that answer a stored application:
/// `ListApplications`, `UpdateApplication` and `ArchiveApplication` are all 200.
const OK: u16 = 200;

/// The `ApplicationProgressStatus` of an application nothing has started migrating.
const NOT_STARTED: &str = "NOT_STARTED";

/// The `ApplicationProgressStatus` of an application there is nothing left to migrate for.
const COMPLETED: &str = "COMPLETED";

/// The `ApplicationHealthStatus` of an application no source server of which reports a
/// replication problem.
const HEALTHY: &str = "HEALTHY";

/// The class a created application spans: what the create request carries — a name alone,
/// a description, no tag member at all, an explicitly empty tag map, several pairs, the
/// served account named explicitly, and the modelled maxima (`name` @length 1..256,
/// `description` @length 0..600).
fn create_rows() -> Vec<(&'static str, Value)> {
    vec![
        ("a name alone", json!({"name": "billing-app"})),
        (
            "a name and a description",
            json!({"name": "inventory", "description": "demo"}),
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

/// `CreateApplication` with `request`, asserting its modelled status and answering the
/// record it reported.
async fn create(mgn: &Mgn, case: &str, request: &Value) -> Value {
    let (status, created) = mgn.call("CreateApplication", request).await;
    assert_eq!(
        status, CREATE_STATUS,
        "case {case:?}: CreateApplication expected {CREATE_STATUS}, got {status} with {created:?}"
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

/// The `applicationID` the record `answered` carries.
fn id_of(case: &str, answered: &Value) -> String {
    answered["applicationID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no applicationID in {answered:?}"))
        .to_string()
}

/// Every element of every `ListApplications` page, walked at `max_results` elements a page
/// through the token the previous page answered, keyed by the `arn` each element carries.
///
/// Keyed rather than ordered, so what the assertions read is the element for an
/// application and never "the first one on the page".
async fn every_listed(
    mgn: &Mgn,
    case: &str,
    max_results: usize,
) -> BTreeMap<String, Value> {
    let mut found: BTreeMap<String, Value> = BTreeMap::new();
    let mut token: Option<String> = None;
    // A generous bound on the pages one listing can take, so a token that never settles
    // fails the case instead of looping forever.
    for _ in 0..64 {
        let mut request = json!({"maxResults": max_results});
        if let Some(token) = &token {
            request["nextToken"] = json!(token);
        }
        let page = answered(mgn, case, "ListApplications", &request).await;
        for item in page["items"].as_array().cloned().unwrap_or_default() {
            let arn = item["arn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no arn in {item:?}"))
                .to_string();
            found.insert(arn, item);
        }
        match page["nextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => return found,
        }
    }
    panic!("case {case:?}: the listing never stopped answering a nextToken")
}

/// The aggregated status `record` reports, with the health it aggregates and the source
/// servers it counts asserted unchanged, and the progress it reports answered.
fn progress_of(case: &str, answered_by: &str, record: &Value) -> Option<String> {
    let status = &record["applicationAggregatedStatus"];
    assert_eq!(
        status["healthStatus"].as_str(),
        Some(HEALTHY),
        "case {case:?}: {answered_by} must report an application aggregating nothing \
         unhealthy as {HEALTHY}, got {status:?}"
    );
    assert_eq!(
        status["totalSourceServers"],
        json!(0),
        "case {case:?}: {answered_by} must count the application's source servers, got \
         {status:?}"
    );
    status["progressStatus"].as_str().map(str::to_string)
}

/// A create records no archival status, so its answer carries none; every read of the
/// application reports one, and an application nothing has archived is not archived.
#[tokio::test]
async fn the_create_answer_carries_no_archival_status_while_every_read_reports_one() {
    for (case, request) in create_rows() {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let created = create(&mgn, case, &request).await;
        assert_eq!(
            created.get("isArchived"),
            None,
            "case {case:?}: the create answer must carry no isArchived, got {:?}",
            created.get("isArchived")
        );
        assert_eq!(
            progress_of(case, "CreateApplication", &created),
            Some(NOT_STARTED.to_string()),
            "case {case:?}: a created application has not started migrating, got {created:?}"
        );

        let id = id_of(case, &created);
        let listed = answered(
            &mgn,
            case,
            "ListApplications",
            &json!({"filters": {"applicationIDs": [id.clone()]}}),
        )
        .await;
        let item = listed["items"][0].clone();
        assert_eq!(
            item["isArchived"].as_bool(),
            Some(false),
            "case {case:?}: a read of an application nothing archived must report \
             isArchived false, got {item:?}"
        );
        let updated = answered(
            &mgn,
            case,
            "UpdateApplication",
            &json!({"applicationID": id, "description": "edited"}),
        )
        .await;
        assert_eq!(
            updated["isArchived"].as_bool(),
            Some(false),
            "case {case:?}: an update must report the archival status, got {updated:?}"
        );
        assert_eq!(
            progress_of(case, "UpdateApplication", &updated),
            Some(NOT_STARTED.to_string()),
            "case {case:?}: an update must not move the aggregated progress, got {updated:?}"
        );
    }
}

/// Archiving an application completes its aggregated progress, and every answer that
/// carries the record reports the completed progress — the archive's own answer, and the
/// element of every page of a listing whatever its position on it — while the application
/// nothing archived still reports the progress its source servers imply.
#[tokio::test]
async fn archiving_completes_the_aggregated_progress_on_every_answer_and_page_element() {
    let case = "a page of archived and active applications";
    let mgn = Mgn::new();
    mgn.initialize().await;

    // Every row of the class is created in ONE account, so one listing carries them all;
    // every other row is archived, so an element's progress follows its own archival
    // status and not its position on the page.
    let mut expected_progress: BTreeMap<String, &str> = BTreeMap::new();
    for (index, (row, request)) in create_rows().into_iter().enumerate() {
        let created = create(&mgn, row, &request).await;
        let arn = created["arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {row:?}: no arn in {created:?}"))
            .to_string();
        if index % 2 == 0 {
            let archived = answered(
                &mgn,
                row,
                "ArchiveApplication",
                &json!({"applicationID": id_of(row, &created)}),
            )
            .await;
            assert_eq!(
                archived["isArchived"].as_bool(),
                Some(true),
                "case {row:?}: the archive's answer must report isArchived true, got \
                 {archived:?}"
            );
            assert_eq!(
                progress_of(row, "ArchiveApplication", &archived),
                Some(COMPLETED.to_string()),
                "case {row:?}: archiving must complete the aggregated progress, got \
                 {archived:?}"
            );
            assert_eq!(
                archived.get("tags").cloned(),
                Some(request.get("tags").cloned().unwrap_or_else(|| json!({}))),
                "case {row:?}: the archive's answer must carry the tag container, got {:?}",
                archived.get("tags")
            );
            expected_progress.insert(arn, COMPLETED);
        } else {
            expected_progress.insert(arn, NOT_STARTED);
        }
    }

    // Pages of one, of two, of exactly the set and of one more than it: the same progress
    // for the same application, wherever it falls.
    for max_results in [1usize, 2, expected_progress.len(), expected_progress.len() + 1] {
        let reached = format!("{case}, pages of {max_results}");
        let listed = every_listed(&mgn, &reached, max_results).await;
        assert_eq!(
            listed.len(),
            expected_progress.len(),
            "case {reached:?}: the listing must carry every application, got {listed:?}"
        );
        for (arn, expected) in &expected_progress {
            let item = listed
                .get(arn)
                .unwrap_or_else(|| panic!("case {reached:?}: {arn:?} is not listed"));
            assert_eq!(
                item["isArchived"].as_bool(),
                Some(*expected == COMPLETED),
                "case {reached:?}: {arn:?} must be listed with the archival status it was \
                 left in, got {item:?}"
            );
            assert_eq!(
                progress_of(&reached, "ListApplications", item).as_deref(),
                Some(*expected),
                "case {reached:?}: {arn:?} must be listed with progressStatus \
                 {expected:?}, got {item:?}"
            );
        }
    }
}
