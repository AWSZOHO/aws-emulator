// SPDX-License-Identifier: CC0-1.0

//! What the SERVICE assigns an MLflow app, rather than the caller.
//!
//! RULE: an attribute of an MLflow app that SageMaker itself provisions — the MLflow
//! release the app runs (`DescribeMlflowApp`'s `MlflowVersion`, a member no
//! `CreateMlflowApp` request can carry at all) and the weekly maintenance window it is
//! maintained in (`WeeklyMaintenanceWindowStart`, which the service assigns when the
//! create names none) — is resolved once at create time and reported on EVERY read of the
//! app, whatever the request carried; and the ARN the create mints carries a
//! server-minted app id that every later read reports unchanged.
//!
//! The suites assert that rule over TABLES: rows differ along which optional members the
//! create carries, whether the window is named (and at both ends of its published
//! pattern), the signed region, the name's length and the status the app has reached, so
//! no row is the recorded call and none of them is the same input twice.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! shared `Emulator` harness in `inference_deployment_lifecycle`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{str_field, Emulator, ACCOUNT};
use crate::mlflow_app_lifecycle::{minimal, mlflow_app_id, ROLE};

/// The days `WeeklyMaintenanceWindowStart`'s modelled pattern admits, in the order it
/// spells them (`smithy_query(query="shape",shape="WeeklyMaintenanceWindowStart")`:
/// `^(Mon|Tue|Wed|Thu|Fri|Sat|Sun):([01]\d|2[0-3]):([0-5]\d)$`).
const MAINTENANCE_WINDOW_DAYS: [&str; 7] =
    ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// The longest a suite waits for the clock-owed `Creating` -> `Created` transition. Far
/// above the span the service owes it, because the test waits for the CONDITION rather
/// than for a time: a loaded host simply looks again.
const SETTLES_WITHIN: Duration = Duration::from_secs(30);

/// How often a poll looks again while the transition is still owed.
const LOOK_AGAIN_EVERY: Duration = Duration::from_millis(25);

/// Whether `value` is a `WeeklyMaintenanceWindowStart`: a day the model admits, an hour
/// in 00..23 and a minute in 00..59, each written in two digits.
fn is_maintenance_window(value: &str) -> bool {
    let mut parts = value.split(':');
    let (Some(day), Some(hour), Some(minute), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let two_digit = |field: &str, ceiling: u8| {
        field.len() == 2
            && field.bytes().all(|byte| byte.is_ascii_digit())
            && field.parse::<u8>().is_ok_and(|number| number <= ceiling)
    };
    MAINTENANCE_WINDOW_DAYS.contains(&day) && two_digit(hour, 23) && two_digit(minute, 59)
}

/// Whether `value` is an `MlflowVersion`: a MAJOR.MINOR.PATCH triple of decimal
/// components, inside the member's modelled `len 0..16`
/// (`smithy_query(query="shape",shape="MlflowVersion")`).
fn is_dotted_version(value: &str) -> bool {
    let components: Vec<&str> = value.split('.').collect();
    value.len() <= 16
        && components.len() == 3
        && components
            .iter()
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Describe `arn` until the app reports the status the clock owes it, looking again until
/// the condition holds or [`SETTLES_WITHIN`] has passed.
async fn described_once_created(emulator: &Emulator, case: &str, region: &str, arn: &str) -> Value {
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let (status, described) = emulator
            .call_in(region, "DescribeMlflowApp", &json!({ "Arn": arn }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeMlflowApp must answer HTTP 200, got {status} with \
             {described:?}"
        );
        if described.get("Status").and_then(Value::as_str) == Some("Created") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the app must reach Created, got {described:?}"
        );
        tokio::time::sleep(LOOK_AGAIN_EVERY).await;
    }
}

/// One row of the table: a create body, the region it is signed for, and the window the
/// request named (`None` when it named none, so the service assigns one).
struct Row {
    case: &'static str,
    region: &'static str,
    body: Value,
    requested_window: Option<&'static str>,
}

/// The rows every suite in this file runs: they differ along which optional members the
/// create carries, whether the maintenance window is named and where in its published
/// pattern it falls, the signed region and the name's length.
fn rows() -> Vec<Row> {
    let at_the_name_upper_bound = format!("a{}", "b".repeat(255));
    vec![
        Row {
            case: "required-members-only",
            region: "us-east-1",
            body: minimal("assigned-minimal"),
            requested_window: None,
        },
        Row {
            case: "name-at-the-lower-bound-in-another-region",
            region: "eu-west-3",
            body: minimal("a"),
            requested_window: None,
        },
        Row {
            case: "name-at-the-upper-bound",
            region: "ap-southeast-2",
            body: minimal(&at_the_name_upper_bound),
            requested_window: None,
        },
        Row {
            case: "window-at-the-first-minute-of-the-week",
            region: "us-gov-west-1",
            body: {
                let mut body = minimal("assigned-window-start");
                body["WeeklyMaintenanceWindowStart"] = json!("Mon:00:00");
                body
            },
            requested_window: Some("Mon:00:00"),
        },
        Row {
            case: "window-at-the-last-minute-of-the-week",
            region: "us-east-1",
            body: {
                let mut body = minimal("assigned-window-end");
                body["WeeklyMaintenanceWindowStart"] = json!("Sun:23:59");
                body
            },
            requested_window: Some("Sun:23:59"),
        },
        Row {
            case: "every-optional-member",
            region: "eu-west-3",
            body: json!({
                "Name": "assigned-full",
                "ArtifactStoreUri": "https://mlflow-artifacts.s3.eu-west-3.amazonaws.com/x",
                "RoleArn": ROLE,
                "KmsKeyId": "alias/mlflow-key",
                "ModelRegistrationMode": "AutoModelRegistrationEnabled",
                "WeeklyMaintenanceWindowStart": "Wed:13:45",
                "AccountDefaultStatus": "ENABLED",
                "DefaultDomainIdList": ["d-abc123456789"],
                "Tags": [{ "Key": "team", "Value": "ml" }],
            }),
            requested_window: Some("Wed:13:45"),
        },
    ]
}

/// RULE: every read of an app reports the MLflow release the service runs it on and the
/// window it maintains it in — the window the create named, or the one the service
/// assigned when the create named none — whatever else the request carried.
#[tokio::test]
async fn a_describe_reports_the_version_and_the_window_the_service_assigned() {
    let mut versions: Vec<String> = Vec::new();
    for row in rows() {
        let emulator = Emulator::new();
        let (status, created) = emulator
            .call_in(row.region, "CreateMlflowApp", &row.body)
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: CreateMlflowApp must answer HTTP 200, got {status} with {created:?}",
            row.case
        );
        let arn = str_field(&created, "Arn");

        let described = described_once_created(&emulator, row.case, row.region, &arn).await;

        let version = described
            .get("MlflowVersion")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: MlflowVersion must be reported, got {described:?}",
                    row.case
                )
            });
        assert!(
            is_dotted_version(version),
            "case {:?}: expected a MAJOR.MINOR.PATCH MlflowVersion, got {version:?}",
            row.case
        );
        versions.push(version.to_string());

        let window = described
            .get("WeeklyMaintenanceWindowStart")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: WeeklyMaintenanceWindowStart must be reported, got {described:?}",
                    row.case
                )
            });
        assert!(
            is_maintenance_window(window),
            "case {:?}: expected a Day:hh:mm maintenance window, got {window:?}",
            row.case
        );
        if let Some(requested) = row.requested_window {
            assert_eq!(
                window, requested,
                "case {:?}: a named window must be replayed unchanged, got {window:?}",
                row.case
            );
        }
    }

    // The version is the service's own, so it is the same for every app it stands up —
    // it is a property of the managed MLflow, not of any one request.
    assert!(
        versions.windows(2).all(|pair| pair[0] == pair[1]),
        "every app must report the one MLflow release the service runs, got {versions:?}"
    );
}

/// RULE: the assigned members are state, not a value composed on the read path — they are
/// reported in the transient status as well as the settled one, they do not move when the
/// app is read again, and they are not the request's to change after the fact.
#[tokio::test]
async fn the_assigned_members_are_stable_across_reads_and_statuses() {
    for row in rows() {
        let emulator = Emulator::new();
        let (status, created) = emulator
            .call_in(row.region, "CreateMlflowApp", &row.body)
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: CreateMlflowApp must answer HTTP 200, got {status} with {created:?}",
            row.case
        );
        let arn = str_field(&created, "Arn");

        // The first read happens before the clock owes the app its terminal status, so
        // the members are reported in the transient status too.
        let (status, creating) = emulator
            .call_in(row.region, "DescribeMlflowApp", &json!({ "Arn": arn.clone() }))
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: DescribeMlflowApp must answer HTTP 200, got {status} with {creating:?}",
            row.case
        );
        for member in ["MlflowVersion", "WeeklyMaintenanceWindowStart"] {
            assert!(
                creating.get(member).and_then(Value::as_str).is_some(),
                "case {:?}: {member} must be reported in {:?} too, got {creating:?}",
                row.case,
                creating.get("Status")
            );
        }

        let settled = described_once_created(&emulator, row.case, row.region, &arn).await;
        for member in ["MlflowVersion", "WeeklyMaintenanceWindowStart", "Arn"] {
            assert_eq!(
                settled.get(member),
                creating.get(member),
                "case {:?}: {member} must not move when the status settles, got {settled:?}",
                row.case
            );
        }

        // And the ARN the create minted is the one every read reports, with the
        // server-minted app id in its resource segment rather than anything the request
        // carried.
        assert_eq!(
            settled.get("Arn").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {:?}: the describe must report the ARN the create minted, got {settled:?}",
            row.case
        );
        assert!(
            arn.starts_with(&format!(
                "arn:aws:sagemaker:{}:{ACCOUNT}:mlflow-app/",
                row.region
            )),
            "case {:?}: the ARN must name the signed region and the account, got {arn:?}",
            row.case
        );
        let id = mlflow_app_id(&arn);
        assert!(
            id.strip_prefix("app-").is_some_and(|digits| digits.len() == 12
                && digits
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte.is_ascii_uppercase())),
            "case {:?}: expected `app-` and twelve upper-case characters, got {id:?}",
            row.case
        );
    }
}
