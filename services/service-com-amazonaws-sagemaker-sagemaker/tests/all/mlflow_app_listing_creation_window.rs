// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests pinning the two parts of `ListMlflowApps` the sibling listing
//! suite leaves untested: the creation-time window and the whole status span an app is
//! reported over.
//!
//! RULE: the listing REPORTS the MLflow apps the account holds — `CreatedAfter` and
//! `CreatedBefore` select exactly the apps whose stored `CreationTime` lies on their side
//! of the bound, the bound instant itself included, and an app stays reported through
//! every status it reaches (its teardown moves its `Status`, it does not take it out of
//! the listing), with every summary projecting what `DescribeMlflowApp` replays.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! shared `Emulator` harness in `inference_deployment_lifecycle`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{f64_field, str_field, Emulator};
use crate::mlflow_app_lifecycle::minimal;

/// The longest a poll waits for a status the clock owes. Far above the span the service
/// owes it, because every wait below looks for the CONDITION rather than for a time: a
/// loaded host simply looks again.
const SETTLES_WITHIN: Duration = Duration::from_secs(30);

/// How often a poll looks again while a transition is still owed.
const LOOK_AGAIN_EVERY: Duration = Duration::from_millis(25);

/// One step of the resolution a wire timestamp carries, so a bound one step outside a
/// window is the nearest instant a request can name on either side of a stored time.
const ONE_MILLISECOND: f64 = 0.001;

/// Enough room for every app a case holds, so one call reports a whole selection.
const WHOLE_SELECTION: i64 = 50;

/// The summaries one `ListMlflowApps` call reports.
async fn summaries(emulator: &Emulator, body: &Value) -> Vec<Value> {
    let answered = emulator.ok("ListMlflowApps", body).await;
    answered
        .get("Summaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a Summaries list in {answered}"))
        .clone()
}

/// The names the summaries carry, sorted so a case compares SETS.
fn names_of(summaries: &[Value]) -> Vec<String> {
    let mut names: Vec<String> = summaries
        .iter()
        .filter_map(|summary| summary.get("Name").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    names.sort();
    names
}

/// Describe `arn` until it reports `wanted`, looking again until the condition holds or
/// [`SETTLES_WITHIN`] has passed.
async fn described_once(emulator: &Emulator, case: &str, arn: &str, wanted: &str) -> Value {
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let described = emulator
            .ok("DescribeMlflowApp", &json!({ "Arn": arn }))
            .await;
        if described.get("Status").and_then(Value::as_str) == Some(wanted) {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: the app must reach {wanted}, got {described:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_EVERY).await;
    }
}

/// Create `name`, wait for the create the clock owes to land, and answer the app's ARN
/// with the `CreationTime` the service stored for it.
async fn created_app(emulator: &Emulator, name: &str) -> (String, f64) {
    let created = emulator.ok("CreateMlflowApp", &minimal(name)).await;
    let arn = str_field(&created, "Arn");
    let described = described_once(emulator, name, &arn, "Created").await;
    let at = f64_field(&described, "CreationTime");
    (arn, at)
}

/// RULE (see the module docs): `CreatedAfter` and `CreatedBefore` select exactly the apps
/// whose stored `CreationTime` lies on their side of the bound, the bound instant itself
/// included — so a bound copied out of a prior response still selects the app that
/// reported it, and a window outside every stored time selects nothing.
#[tokio::test]
async fn the_creation_time_window_selects_the_apps_on_its_side_of_the_bound() {
    let emulator = Emulator::new();

    // Three apps created one after another, each waited for before the next, so their
    // stored instants are distinct and a bound can be placed on, between and outside them.
    let order = ["window-oldest", "window-middle", "window-newest"];
    let mut at: Vec<f64> = Vec::new();
    for name in order {
        let (_, created_at) = created_app(&emulator, name).await;
        at.push(created_at);
    }
    assert!(
        at[0] < at[1] && at[1] < at[2],
        "the apps must hold distinct creation times for a window to select between them, \
         got {at:?}"
    );
    let all: Vec<&str> = order.to_vec();

    // Rows differ along WHERE the bound falls relative to the stored instants: on one, a
    // step inside it, a step outside it, far outside it, both bounds together, and a
    // window combined with another filter.
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        ("no-bound", json!({}), all.clone()),
        (
            "after-the-oldest-instant-itself",
            json!({ "CreatedAfter": at[0] }),
            all.clone(),
        ),
        (
            "before-the-newest-instant-itself",
            json!({ "CreatedBefore": at[2] }),
            all.clone(),
        ),
        (
            "before-the-oldest-instant-itself",
            json!({ "CreatedBefore": at[0] }),
            vec![order[0]],
        ),
        (
            "after-the-newest-instant-itself",
            json!({ "CreatedAfter": at[2] }),
            vec![order[2]],
        ),
        (
            "a-step-past-the-oldest",
            json!({ "CreatedAfter": at[0] + ONE_MILLISECOND }),
            vec![order[1], order[2]],
        ),
        (
            "a-step-before-the-newest",
            json!({ "CreatedBefore": at[2] - ONE_MILLISECOND }),
            vec![order[0], order[1]],
        ),
        (
            "a-window-of-one-instant",
            json!({ "CreatedAfter": at[1], "CreatedBefore": at[1] }),
            vec![order[1]],
        ),
        (
            "a-window-holding-every-app",
            json!({ "CreatedAfter": at[0] - 3600.0, "CreatedBefore": at[2] + 3600.0 }),
            all.clone(),
        ),
        (
            "a-window-past-the-newest",
            json!({ "CreatedAfter": at[2] + ONE_MILLISECOND }),
            vec![],
        ),
        (
            "a-window-before-the-oldest",
            json!({ "CreatedBefore": at[0] - ONE_MILLISECOND }),
            vec![],
        ),
        (
            "an-inverted-window",
            json!({ "CreatedAfter": at[2], "CreatedBefore": at[0] }),
            vec![],
        ),
        (
            "a-window-with-the-status-every-app-is-in",
            json!({ "CreatedAfter": at[0], "Status": "Created" }),
            all.clone(),
        ),
        (
            "a-window-with-a-status-no-app-is-in",
            json!({ "CreatedAfter": at[0], "Status": "Deleting" }),
            vec![],
        ),
    ];

    for (case, filter, expected) in &cases {
        let mut body = filter
            .as_object()
            .expect("every row's filter is an object")
            .clone();
        body.insert("MaxResults".to_string(), json!(WHOLE_SELECTION));
        let reported = summaries(&emulator, &Value::Object(body)).await;
        let mut want: Vec<String> = expected.iter().map(|name| (*name).to_string()).collect();
        want.sort();
        assert_eq!(
            names_of(&reported),
            want,
            "case {case}: the apps the window selects, got {reported:?}"
        );
    }
}

/// RULE (see the module docs): the listing reports what the account HOLDS, so an app stays
/// reported through every status it reaches — a teardown moves its `Status` rather than
/// taking it out of the listing — and each summary projects the record its own describe
/// replays at that instant, so the `Status` filter selects it under the status it is in
/// and under no other.
#[tokio::test]
async fn an_app_stays_listed_through_every_status_it_reaches() {
    let emulator = Emulator::new();
    let name = "listed-until-deleted";
    let created = emulator.ok("CreateMlflowApp", &minimal(name)).await;
    let arn = str_field(&created, "Arn");

    // Rows: the settled statuses the app passes through, each reached by the call that
    // owes it — the create, then the delete.
    for wanted in ["Created", "Deleted"] {
        if wanted == "Deleted" {
            emulator
                .ok("DeleteMlflowApp", &json!({ "Arn": arn.clone() }))
                .await;
        }

        // Look again until the status the clock owes has landed. At EVERY look the app is
        // reported, whichever status it is in at that instant.
        let deadline = Instant::now() + SETTLES_WITHIN;
        let summary = loop {
            let reported = summaries(&emulator, &json!({ "MaxResults": WHOLE_SELECTION })).await;
            let summary = reported
                .iter()
                .find(|summary| summary.get("Arn").and_then(Value::as_str) == Some(arn.as_str()))
                .unwrap_or_else(|| {
                    panic!("case {wanted}: the app must stay listed, got {reported:?}")
                })
                .clone();
            if summary.get("Status").and_then(Value::as_str) == Some(wanted) {
                break summary;
            }
            assert!(
                Instant::now() < deadline,
                "case {wanted}: the listing must report {wanted}, got {summary:?}"
            );
            tokio::time::sleep(LOOK_AGAIN_EVERY).await;
        };

        let described = described_once(&emulator, wanted, &arn, wanted).await;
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
                "case {wanted}: the summary's {member} must be the describe's, got {summary:?}"
            );
        }

        // The `Status` filter follows the status the app is in: it selects the app under
        // that status, and the other settled status selects nothing.
        let under_its_status =
            summaries(&emulator, &json!({ "Status": wanted, "MaxResults": WHOLE_SELECTION })).await;
        assert_eq!(
            names_of(&under_its_status),
            vec![name.to_string()],
            "case {wanted}: the status filter must select the app in that status, got \
             {under_its_status:?}"
        );
        let other = if wanted == "Created" {
            "Deleted"
        } else {
            "Created"
        };
        let under_another =
            summaries(&emulator, &json!({ "Status": other, "MaxResults": WHOLE_SELECTION })).await;
        assert!(
            under_another.is_empty(),
            "case {wanted}: no app is in {other}, so that filter selects nothing, got \
             {under_another:?}"
        );
    }
}
