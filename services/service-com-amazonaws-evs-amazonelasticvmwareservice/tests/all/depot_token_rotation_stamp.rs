// SPDX-License-Identifier: CC0-1.0

//! What issuing or rotating an environment's depot authentication token does to that
//! environment's own last-modified stamp, over awsJson1_0.
//!
//! The rule under test: `Environment$modifiedAt` and `EnvironmentSummary$modifiedAt` are
//! "The date and time that the environment was modified"
//! (`smithy_query(query="doc",shape="Environment",member="modifiedAt")`), so EVERY call
//! that really writes one of the environment's own stored fields dates the record at the
//! instant it wrote it — the depot authentication token the environment holds included.
//! `GetDepotUrl` is the call that writes that field: the first call issues the token and
//! stores it, and a call carrying `rotate` true "Revokes the current authentication token
//! and returns a new depot URL with a new token"
//! (`smithy_query(query="doc",shape="GetDepotUrlRequest",member="rotate")`), which
//! replaces it. A call that changes nothing — a non-rotating call once the token has been
//! issued, or a request that is refused — leaves the stamp exactly where it was, as the
//! same guard leaves it for an idempotent tagging merge
//! (`tests/all/tag_resource_idempotent_stamp.rs`).
//!
//! What the rule generalises over, and so what the tables below span: how `rotate` is
//! spelled (absent, false, true), whether the environment already holds a token, whether
//! the call is the first one, a repeat or a rotation, how many rotations have gone before
//! it, and whether the call is served or refused. The moving rows and the still rows sit
//! in one table, so what separates them is whether the call replaced the stored token and
//! not the shape of the request.
//!
//! Every test drives the service the way a client does, through the same
//! `MultiServiceRouter` the production router mounts, and reads the environment back
//! through `GetEnvironment` and `ListEnvironments`.

use serde_json::{json, Value};
use service_com_amazonaws_evs_amazonelasticvmwareservice as evs;

use crate::depot_url::request;
use crate::environment_child_change_stamps::{
    backdate_modified_at, reported_modified_at, stored_modified_at,
};
use crate::environment_lifecycle::{call, create, emulator, error_type, settle, Emulator};

/// One call of a table: how it asks, what token it must report, and whether that call
/// replaced the environment's stored depot token — and so dated the record.
struct Row {
    /// What this row is a case of.
    case: &'static str,
    /// The `rotate` the call carries, or `None` for a request that omits the member.
    rotate: Option<bool>,
    /// Whether the token this call reports must DIFFER from the one before it.
    reports_new_token: bool,
    /// Whether this call wrote the environment's stored token, and so must have moved
    /// `modifiedAt`.
    expect_stamp: bool,
}

/// The token one accepted `GetDepotUrl` call reports.
async fn depot_token(
    router: &Emulator,
    case: &str,
    environment_id: &str,
    rotate: Option<bool>,
) -> String {
    let (status, body) = call(router, "GetDepotUrl", &request(environment_id, rotate)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetDepotUrl expected 200, got {status} ({}) {body}",
        error_type(&body)
    );
    body["token"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no token in {body}"))
        .to_string()
}

/// The `modifiedAt` `ListEnvironments` reports in one environment's summary, as the wire
/// carries it — the second place the stamp is read from, so a rotation that is invisible
/// in the summary fails this suite too.
async fn summary_modified_at(router: &Emulator, case: &str, environment_id: &str) -> Value {
    let (status, body) = call(router, "ListEnvironments", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListEnvironments expected 200, got {status} ({}) {body}",
        error_type(&body)
    );
    let summary = body["environmentSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no environmentSummaries in {body}"))
        .iter()
        .find(|summary| summary["environmentId"] == json!(environment_id))
        .unwrap_or_else(|| panic!("case {case:?}: no summary for {environment_id} in {body}"))
        .clone();
    summary["modifiedAt"].clone()
}

/// Drive one table of `GetDepotUrl` calls against one environment, asserting for each row
/// what token it reports and what it did to the environment's stamp.
async fn run(router: &Emulator, environment_id: &str, rows: &[Row]) {
    let mut previous: Option<String> = None;
    let mut seen: Vec<String> = Vec::new();
    for row in rows {
        let case = row.case;
        // The baseline is moved a known span into the past, so a stamp written from the
        // current clock is telling whatever the clock's resolution — and so that the
        // instant the create transition dated the record at, which is later than the
        // instant this call reads, cannot hide a stamp the call owes.
        let baseline_ms = backdate_modified_at(router, case, environment_id);
        let baseline_wire = reported_modified_at(router, case, environment_id).await;

        let called_at_ms = evs::state::now_ms();
        let token = depot_token(router, case, environment_id, row.rotate).await;

        if let Some(previous_token) = &previous {
            if row.reports_new_token {
                assert_ne!(
                    &token, previous_token,
                    "case {case:?}: a rotating call must report a new token, got the \
                     previous one {token:?}"
                );
            } else {
                assert_eq!(
                    &token, previous_token,
                    "case {case:?}: expected the stored token {previous_token:?}, got \
                     {token:?}"
                );
            }
        }
        if row.reports_new_token {
            assert!(
                !seen.contains(&token),
                "case {case:?}: a call that writes the token must mint one no earlier \
                 call reported, got {token:?} among {seen:?}"
            );
        }
        seen.push(token.clone());
        previous = Some(token);

        let after_ms = stored_modified_at(router, case, environment_id);
        let after_wire = reported_modified_at(router, case, environment_id).await;
        let summary_wire = summary_modified_at(router, case, environment_id).await;
        if row.expect_stamp {
            assert!(
                after_ms >= called_at_ms,
                "case {case:?}: a call that replaced the stored depot token must stamp \
                 modifiedAt from the current clock, expected at least {called_at_ms}, got \
                 {after_ms}"
            );
            assert_ne!(
                after_wire, baseline_wire,
                "case {case:?}: a call that replaced the stored depot token must move the \
                 reported modifiedAt away from {baseline_wire}, got {after_wire}"
            );
        } else {
            assert_eq!(
                after_ms, baseline_ms,
                "case {case:?}: a call that wrote nothing must leave modifiedAt at \
                 {baseline_ms}, got {after_ms}"
            );
            assert_eq!(
                after_wire, baseline_wire,
                "case {case:?}: a call that wrote nothing must leave the reported \
                 modifiedAt at {baseline_wire}, got {after_wire}"
            );
        }
        assert_eq!(
            summary_wire, after_wire,
            "case {case:?}: ListEnvironments must report the same modifiedAt as \
             GetEnvironment ({after_wire}), got {summary_wire}"
        );
    }
}

#[tokio::test]
async fn issuing_and_rotating_a_depot_token_stamps_the_environment() {
    let router = emulator();
    let environment = create(&router, Some("depot-stamp")).await;
    // Past the create transition, so the only thing that can move the stamp below is the
    // call under test.
    settle(&router);

    run(
        &router,
        &environment,
        &[
            Row {
                case: "the first call issues the environment's token",
                rotate: None,
                reports_new_token: true,
                expect_stamp: true,
            },
            Row {
                case: "a second call with rotate absent reports the stored token",
                rotate: None,
                reports_new_token: false,
                expect_stamp: false,
            },
            Row {
                case: "rotate false is not a rotation either",
                rotate: Some(false),
                reports_new_token: false,
                expect_stamp: false,
            },
            Row {
                case: "rotate true replaces the stored token",
                rotate: Some(true),
                reports_new_token: true,
                expect_stamp: true,
            },
            Row {
                case: "the rotated token is now the stored one",
                rotate: None,
                reports_new_token: false,
                expect_stamp: false,
            },
            Row {
                case: "rotate false after a rotation writes nothing",
                rotate: Some(false),
                reports_new_token: false,
                expect_stamp: false,
            },
            Row {
                case: "rotating a second time replaces the token again",
                rotate: Some(true),
                reports_new_token: true,
                expect_stamp: true,
            },
            Row {
                case: "a repeat after the second rotation writes nothing",
                rotate: None,
                reports_new_token: false,
                expect_stamp: false,
            },
        ],
    )
    .await;
}

#[tokio::test]
async fn a_first_call_that_rotates_issues_the_token_and_stamps_the_environment() {
    // The other order of the same rule: an environment whose VERY FIRST `GetDepotUrl`
    // carries `rotate` true has no token to revoke, so that call is the one that issues
    // it — and it writes the environment's own field exactly as the first non-rotating
    // call does.
    let router = emulator();
    let environment = create(&router, Some("depot-stamp-first-rotation")).await;
    settle(&router);

    run(
        &router,
        &environment,
        &[
            Row {
                case: "the first call carries rotate true",
                rotate: Some(true),
                reports_new_token: true,
                expect_stamp: true,
            },
            Row {
                case: "and the token it issued is the stored one",
                rotate: None,
                reports_new_token: false,
                expect_stamp: false,
            },
        ],
    )
    .await;
}

#[tokio::test]
async fn a_rotation_stamps_only_the_environment_whose_token_it_replaced() {
    // The depot is an environment's OWN, so a rotation dates the record it wrote and no
    // other: the stamp follows the write, not the call.
    let router = emulator();
    let rotated = create(&router, Some("depot-stamp-rotated")).await;
    let untouched = create(&router, Some("depot-stamp-untouched")).await;
    settle(&router);

    let first = depot_token(&router, "the other environment's first call", &untouched, None).await;
    let before_ms = backdate_modified_at(&router, "the other environment", &untouched);
    let before_wire = reported_modified_at(&router, "the other environment", &untouched).await;

    let issued = depot_token(&router, "the subject's first call", &rotated, None).await;
    let replaced = depot_token(&router, "the subject's rotation", &rotated, Some(true)).await;
    assert_ne!(
        replaced, issued,
        "case \"the subject's rotation\": expected a token other than {issued:?}, got \
         {replaced:?}"
    );

    let after_ms = stored_modified_at(&router, "the other environment", &untouched);
    let after_wire = reported_modified_at(&router, "the other environment", &untouched).await;
    assert_eq!(
        after_ms, before_ms,
        "case \"the other environment\": rotating another environment's token must leave \
         this one's modifiedAt at {before_ms}, got {after_ms}"
    );
    assert_eq!(
        after_wire, before_wire,
        "case \"the other environment\": rotating another environment's token must leave \
         this one's reported modifiedAt at {before_wire}, got {after_wire}"
    );
    let still = depot_token(&router, "the other environment again", &untouched, None).await;
    assert_eq!(
        still, first,
        "case \"the other environment again\": expected its own token {first:?}, got \
         {still:?}"
    );
}

#[tokio::test]
async fn a_refused_depot_url_call_stamps_nothing() {
    // A request that is refused changed no record, so it moves no stamp — whatever
    // `rotate` it carried.
    let router = emulator();
    let environment = create(&router, Some("depot-stamp-refused")).await;
    let (status, body) = call(
        &router,
        "DeleteEnvironment",
        &json!({ "environmentId": environment }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the delete\": expected 200, got {status} ({}) {body}",
        error_type(&body)
    );
    // Past the deletion transition the clock owes the environment, so its state has
    // settled on DELETED and nothing is left for a later call to materialise.
    settle(&router);

    for rotate in [None, Some(false), Some(true)] {
        let case = format!("a deleted environment, rotate {rotate:?}");
        let baseline_ms = backdate_modified_at(&router, &case, &environment);
        let (status, body) = call(&router, "GetDepotUrl", &request(&environment, rotate)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body}"
        );
        assert_eq!(
            error_type(&body).rsplit(['#', '/']).next().unwrap_or(""),
            "ResourceNotFoundException",
            "case {case:?}: expected a ResourceNotFoundException, got {}",
            error_type(&body)
        );
        let after_ms = stored_modified_at(&router, &case, &environment);
        assert_eq!(
            after_ms, baseline_ms,
            "case {case:?}: a refused call must leave modifiedAt at {baseline_ms}, got \
             {after_ms}"
        );
    }
}
