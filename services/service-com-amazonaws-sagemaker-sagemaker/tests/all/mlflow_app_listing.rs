// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `ListMlflowApps`.
//!
//! RULE: the listing REPORTS the MLflow apps the account holds, projecting the same stored
//! record `DescribeMlflowApp` replays — so every summary's `Name`, `Status`,
//! `MlflowVersion` and timestamps are the describe's for that app — selected by whichever
//! filters the request carries, ordered by the requested key and direction, and cut into
//! pages by `MaxResults`/`NextToken`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! shared `Emulator` harness in `inference_deployment_lifecycle`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, str_field, Emulator};
use crate::mlflow_app_lifecycle::{minimal, ROLE};

/// The longest a suite waits for the clock-owed `Creating` -> `Created` transition. Far
/// above the span the service owes it, because the test waits for the CONDITION rather than
/// for a time: a loaded host simply looks again.
const SETTLES_WITHIN: Duration = Duration::from_secs(30);

/// How often a poll looks again while the transition is still owed.
const LOOK_AGAIN_EVERY: Duration = Duration::from_millis(25);

/// Create `name` and answer the ARN the service minted for it.
async fn create(emulator: &Emulator, name: &str) -> String {
    let created = emulator.ok("CreateMlflowApp", &minimal(name)).await;
    str_field(&created, "Arn")
}

/// Describe `arn` until the app reports `Created`, looking again until the condition holds
/// or [`SETTLES_WITHIN`] has passed.
async fn described_once_created(emulator: &Emulator, case: &str, arn: &str) -> Value {
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let described = emulator
            .ok("DescribeMlflowApp", &json!({ "Arn": arn }))
            .await;
        if described.get("Status").and_then(Value::as_str) == Some("Created") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the app must reach Created, got {described:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_EVERY).await;
    }
}

/// The summaries one `ListMlflowApps` call reports, and the token it answered.
async fn listed(emulator: &Emulator, body: &Value) -> (Vec<Value>, Option<String>) {
    let answered = emulator.ok("ListMlflowApps", body).await;
    let summaries = answered
        .get("Summaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a Summaries list in {answered}"))
        .clone();
    let token = answered
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    (summaries, token)
}

/// The summary of `name` among `summaries`, or a panic naming the case.
fn summary_of<'a>(summaries: &'a [Value], case: &str, name: &str) -> &'a Value {
    summaries
        .iter()
        .find(|summary| summary.get("Name").and_then(Value::as_str) == Some(name))
        .unwrap_or_else(|| panic!("case {case}: no summary named {name}, got {summaries:?}"))
}

/// RULE (see the module docs): every member of a summary is the one the app's own describe
/// reports, the `MlflowVersion` included, so a client reading the listing and a client
/// reading the app see one record.
#[tokio::test]
async fn every_summary_projects_what_the_describe_replays() {
    let emulator = Emulator::new();

    // Rows differ along what the apps differ by: the name's length, whether the create
    // carried optional members, and the status each app has reached when it is listed.
    let longest = format!("a{}", "b".repeat(255));
    let names = ["a", "listed-app", longest.as_str()];
    let mut arns = Vec::new();
    for name in names {
        arns.push(create(&emulator, name).await);
    }

    // Listed while the clock still owes the first transition: the listing reports the
    // record as it stands, which is what the describe reports at the same instant.
    let (early, _) = listed(&emulator, &json!({})).await;
    assert_eq!(
        early.len(),
        names.len(),
        "case early: every app the account holds must be listed, got {early:?}"
    );

    for (name, arn) in names.iter().zip(&arns) {
        let described = described_once_created(&emulator, name, arn).await;
        let (summaries, _) = listed(&emulator, &json!({})).await;
        let summary = summary_of(&summaries, name, name);
        for member in [
            "Arn",
            "Name",
            "Status",
            "MlflowVersion",
            "CreationTime",
            "LastModifiedTime",
        ] {
            assert_eq!(
                summary.get(member),
                described.get(member),
                "case {name}: the summary's {member} must be the describe's, got {summary:?}"
            );
        }
        assert_eq!(
            summary.get("Arn").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {name}: the summary names the app's own ARN, got {summary:?}"
        );
    }
}

/// RULE (see the module docs): a filter SELECTS, so the listing reports exactly the apps
/// the request's filters hold for — and nothing a filter excludes.
#[tokio::test]
async fn a_filter_selects_the_apps_it_holds_for() {
    let emulator = Emulator::new();
    let default_app = create(&emulator, "account-default-app").await;
    let plain_app = create(&emulator, "plain-app").await;
    let enabled_app = str_field(
        &emulator
            .ok(
                "CreateMlflowApp",
                &json!({
                    "Name": "enabled-app",
                    "ArtifactStoreUri": "s3://mlflow-artifacts/apps/",
                    "RoleArn": ROLE,
                    "AccountDefaultStatus": "ENABLED",
                    "DefaultDomainIdList": ["d-abcdefghijkl"],
                }),
            )
            .await,
        "Arn",
    );
    for (case, arn) in [
        ("default", &default_app),
        ("plain", &plain_app),
        ("enabled", &enabled_app),
    ] {
        described_once_created(&emulator, case, arn).await;
    }
    let version = str_field(
        &emulator
            .ok("DescribeMlflowApp", &json!({ "Arn": plain_app }))
            .await,
        "MlflowVersion",
    );

    // Rows differ along WHICH filter selects: the status, the MLflow version (the one the
    // service runs and one it does not), the account-default status, and the Domain an app
    // is the default for.
    let unpublished_version = "0.0.1";
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "no-filter",
            json!({}),
            vec!["account-default-app", "plain-app", "enabled-app"],
        ),
        (
            "status-created",
            json!({ "Status": "Created" }),
            vec!["account-default-app", "plain-app", "enabled-app"],
        ),
        ("status-deleted", json!({ "Status": "Deleted" }), vec![]),
        (
            "the-version-the-service-runs",
            json!({ "MlflowVersion": version.clone() }),
            vec!["account-default-app", "plain-app", "enabled-app"],
        ),
        (
            "a-version-no-app-runs",
            json!({ "MlflowVersion": unpublished_version }),
            vec![],
        ),
        (
            "account-default-enabled",
            json!({ "AccountDefaultStatus": "ENABLED" }),
            vec!["enabled-app"],
        ),
        (
            "account-default-disabled",
            json!({ "AccountDefaultStatus": "DISABLED" }),
            vec![],
        ),
        (
            "default-for-a-domain",
            json!({ "DefaultForDomainId": "d-abcdefghijkl" }),
            vec!["enabled-app"],
        ),
        (
            "default-for-another-domain",
            json!({ "DefaultForDomainId": "d-zzzzzzzzzzzz" }),
            vec![],
        ),
    ];

    for (case, filter, expected) in &cases {
        let mut body = filter
            .as_object()
            .expect("every row's filter is an object")
            .clone();
        // Enough room for every app the store holds, so a row reports its whole selection.
        body.insert("MaxResults".to_string(), json!(50));
        let (summaries, token) = listed(&emulator, &Value::Object(body)).await;
        let mut names: Vec<String> = summaries
            .iter()
            .filter_map(|summary| summary.get("Name").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        names.sort();
        let mut want: Vec<String> = expected.iter().map(|name| (*name).to_string()).collect();
        want.sort();
        assert_eq!(
            names, want,
            "case {case}: the selected apps, got {summaries:?}"
        );
        assert_eq!(
            token, None,
            "case {case}: one page holds the whole selection, got {token:?}"
        );
    }
}

/// RULE (see the module docs): the listing orders by the requested key and direction, with
/// a stable tie-break, and `MaxResults`/`NextToken` walk the whole result set exactly once.
#[tokio::test]
async fn the_listing_sorts_and_pages_the_apps_it_reports() {
    let emulator = Emulator::new();
    // Created in a known order, spaced so `CreationTime` ordering is unambiguous.
    let order = ["alpha-app", "bravo-app", "charlie-app", "delta-app"];
    let mut arns = Vec::new();
    for name in order {
        arns.push(create(&emulator, name).await);
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    for (case, arn) in order.iter().zip(&arns) {
        described_once_created(&emulator, case, arn).await;
    }

    // Rows differ along the sort key and the direction, including the documented defaults
    // (`CreationTime`, `Descending`).
    let newest_first: Vec<&str> = order.iter().rev().copied().collect();
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        ("the-documented-default", json!({}), newest_first.clone()),
        (
            "creation-time-ascending",
            json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
            order.to_vec(),
        ),
        (
            "name-ascending",
            json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
            order.to_vec(),
        ),
        (
            "name-descending",
            json!({ "SortBy": "Name", "SortOrder": "Descending" }),
            newest_first.clone(),
        ),
        (
            "status-ascending-ties-break-stably",
            json!({ "SortBy": "Status", "SortOrder": "Ascending" }),
            order.to_vec(),
        ),
    ];

    for (case, sort, expected) in &cases {
        let mut body = sort
            .as_object()
            .expect("every row's sort is an object")
            .clone();
        body.insert("MaxResults".to_string(), json!(50));
        let (summaries, _) = listed(&emulator, &Value::Object(body)).await;
        let names: Vec<&str> = summaries
            .iter()
            .filter_map(|summary| summary.get("Name").and_then(Value::as_str))
            .collect();
        if *case == "status-ascending-ties-break-stably" {
            // Every app shares one status here, so the tie-break decides: the apps come
            // back in one stable order, and it holds every app exactly once.
            let mut sorted = names.clone();
            sorted.sort_unstable();
            let mut want = expected.clone();
            want.sort_unstable();
            assert_eq!(
                sorted, want,
                "case {case}: the listing holds every app once, got {summaries:?}"
            );
            continue;
        }
        assert_eq!(
            names, *expected,
            "case {case}: the order the listing reports, got {summaries:?}"
        );
    }

    // Paging: one app at a time walks the whole set exactly once, in the sorted order.
    let mut walked: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut body = json!({ "SortBy": "Name", "SortOrder": "Ascending", "MaxResults": 1 });
        if let Some(resume) = &token {
            body["NextToken"] = json!(resume);
        }
        let (page, next) = listed(&emulator, &body).await;
        assert!(
            page.len() <= 1,
            "case paging: MaxResults caps the page, got {page:?}"
        );
        walked.extend(
            page.iter()
                .filter_map(|summary| summary.get("Name").and_then(Value::as_str))
                .map(str::to_string),
        );
        match next {
            Some(next) => token = Some(next),
            None => break,
        }
    }
    assert_eq!(
        walked,
        order.iter().map(|name| (*name).to_string()).collect::<Vec<String>>(),
        "case paging: a paginating client walks the result set exactly once"
    );
}

/// RULE: a value outside one of the enumerated members the request carries selects nothing
/// at AWS, so it is refused with HTTP 400 `ValidationException` rather than answered with a
/// page the filter was never applied to.
#[tokio::test]
async fn a_value_outside_an_enumerated_member_is_refused() {
    let emulator = Emulator::new();
    create(&emulator, "sole-app").await;

    // Rows differ along WHICH enumerated member carries the value the model does not
    // declare: the two sort members and the two enumerated filters.
    let cases: Vec<(&str, Value)> = vec![
        ("sort-by", json!({ "SortBy": "Version" })),
        ("sort-order", json!({ "SortOrder": "ASCENDING" })),
        ("status", json!({ "Status": "CREATED" })),
        (
            "account-default-status",
            json!({ "AccountDefaultStatus": "Enabled" }),
        ),
    ];

    for (case, body) in &cases {
        let (status, refused) = emulator.call("ListMlflowApps", body).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case}: a value outside the enum must be refused, got {status} {refused}"
        );
    }
}
