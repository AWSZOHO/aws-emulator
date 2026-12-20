// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `UpdateMlflowApp` and `DeleteMlflowApp`, read back through
//! `DescribeMlflowApp`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! shared `Emulator` harness in `inference_deployment_lifecycle`.
//!
//! The tests assert RULES over TABLES of inputs rather than one recorded call: an update
//! assigns every member the request names and leaves every member it does not, for each
//! member on its own and all of them together; the app moves through `Updating` to
//! `Updated` and through `Deleting` to `Deleted` on the clock rather than on a read; a
//! second change over one still in flight is the modelled conflict; and an ARN no app was
//! created under resolves to no app for either call.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator};
use crate::mlflow_app_lifecycle::{minimal, ROLE};

/// How long a poll below gives the clock to settle an app, and how often it looks again.
///
/// The deadline is far longer than the spans this state gives the app's transitions
/// (`state::MLFLOW_APP_UPDATED_AFTER`, `state::MLFLOW_APP_DELETED_AFTER`), so it bounds a
/// lifecycle that never settles rather than the condition a case waits for: the wait is on
/// the CONDITION, re-read in a loop, so a loaded host takes more turns of it instead of
/// reaching a different answer.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
/// See [`SETTLE_DEADLINE`].
const SETTLE_POLL: Duration = Duration::from_millis(50);

/// Describe `arn` as the raw (status, body) pair.
async fn describe(emulator: &Emulator, arn: &str) -> (u16, Value) {
    emulator.call("DescribeMlflowApp", &json!({ "Arn": arn })).await
}

/// Describe `arn` again until its `Status` is `wanted`, answering the read that saw it.
async fn poll_until_status(emulator: &Emulator, case: &str, arn: &str, wanted: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, read) = describe(emulator, arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the app must stay readable, got {status} with {read:?}"
        );
        if str_field(&read, "Status") == wanted {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the app must reach {wanted} before the deadline, last read {read:?}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// Create an app, wait for it to settle in `Created`, and answer its ARN.
async fn created_app(emulator: &Emulator, case: &str, body: &Value) -> String {
    let created = emulator.ok("CreateMlflowApp", body).await;
    let arn = str_field(&created, "Arn");
    assert!(
        !arn.is_empty(),
        "case {case:?}: CreateMlflowApp must answer an Arn, got {created:?}"
    );
    poll_until_status(emulator, case, &arn, "Created").await;
    arn
}

/// RULE: `UpdateMlflowApp` assigns the members the request names to the stored app and
/// leaves every member it does not name, so the describe replays the new values beside the
/// ones the create stored.
#[tokio::test]
async fn update_mlflow_app_assigns_the_members_the_request_names_and_leaves_the_rest() {
    let emulator = Emulator::new();

    // Rows differ along WHICH updatable members the request carries — each of them alone,
    // then all of them together — and along the values they take: both members of
    // `ModelRegistrationMode`, both ends of `WeeklyMaintenanceWindowStart`'s pattern
    // (^(Mon|Tue|Wed|Thu|Fri|Sat|Sun):([01]\d|2[0-3]):([0-5]\d)$), both members of
    // `AccountDefaultStatus`, and an empty as well as a populated `DefaultDomainIdList`.
    // Catalog source: `smithy_query(query="operation",operation="UpdateMlflowApp")`.
    let cases: Vec<(&str, Value)> = vec![
        ("name-only", json!({ "Name": "renamed-app" })),
        (
            "artifact-store-only",
            json!({ "ArtifactStoreUri": "s3://mlflow-artifacts/moved/" }),
        ),
        (
            "registration-mode-disabled",
            json!({ "ModelRegistrationMode": "AutoModelRegistrationDisabled" }),
        ),
        (
            "registration-mode-enabled",
            json!({ "ModelRegistrationMode": "AutoModelRegistrationEnabled" }),
        ),
        (
            "window-at-the-first-minute-of-the-week",
            json!({ "WeeklyMaintenanceWindowStart": "Mon:00:00" }),
        ),
        (
            "window-at-the-last-minute-of-the-week",
            json!({ "WeeklyMaintenanceWindowStart": "Sun:23:59" }),
        ),
        (
            "account-default-and-domains",
            json!({
                "AccountDefaultStatus": "ENABLED",
                "DefaultDomainIdList": ["d-abc123456789"],
            }),
        ),
        (
            "every-updatable-member",
            json!({
                "Name": "fully-updated-app",
                "ArtifactStoreUri": "https://mlflow-artifacts.s3.us-east-1.amazonaws.com/x",
                "ModelRegistrationMode": "AutoModelRegistrationDisabled",
                "WeeklyMaintenanceWindowStart": "Sun:05:15",
                "AccountDefaultStatus": "DISABLED",
                "DefaultDomainIdList": [],
            }),
        ),
    ];

    for (case, change) in &cases {
        // The app starts from values the update has to move OFF, so a member that reads
        // back as the request asked cannot have been the stored one all along.
        let mut create = minimal(case);
        create["ModelRegistrationMode"] = json!("AutoModelRegistrationEnabled");
        create["WeeklyMaintenanceWindowStart"] = json!("Tue:03:30");
        create["KmsKeyId"] = json!("alias/mlflow-key");
        let arn = created_app(&emulator, case, &create).await;
        let before = describe(&emulator, &arn).await.1;

        let mut request = change.clone();
        request["Arn"] = json!(arn.clone());
        let updated = emulator.ok("UpdateMlflowApp", &request).await;
        assert_eq!(
            updated.get("Arn").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {case:?}: the update must answer the ARN it changed, got {updated:?}"
        );

        let after = poll_until_status(&emulator, case, &arn, "Updated").await;
        // Every member the request named reads back as the request sent it.
        for (member, value) in change.as_object().expect("the row is a JSON object") {
            assert_eq!(
                after.get(member),
                Some(value),
                "case {case:?}: {member} must read back as the update sent it, got {after:?}"
            );
        }
        // Every member the request did NOT name is the one the create stored.
        for member in [
            "Name",
            "ArtifactStoreUri",
            "ModelRegistrationMode",
            "WeeklyMaintenanceWindowStart",
            "AccountDefaultStatus",
            "DefaultDomainIdList",
        ] {
            if change.get(member).is_none() {
                assert_eq!(
                    after.get(member),
                    before.get(member),
                    "case {case:?}: {member} must keep what the create stored, got {after:?}"
                );
            }
        }
        // The members no update member addresses at all are untouched, and the identity of
        // the app does not move.
        for member in ["Arn", "RoleArn", "KmsKeyId", "MlflowVersion", "CreationTime"] {
            assert_eq!(
                after.get(member),
                before.get(member),
                "case {case:?}: {member} must be untouched by an update, got {after:?}"
            );
        }
        assert_eq!(
            after.get("LastModifiedBy"),
            before.get("CreatedBy"),
            "case {case:?}: LastModifiedBy must name the identity behind the update, got \
             {after:?}"
        );
    }
}

/// RULE: an accepted update is applied through a transient status — the app reports
/// `Updating` straight after the call and the clock, not the read, owes it `Updated`.
#[tokio::test]
async fn an_updated_mlflow_app_advances_from_updating_to_updated_once_the_clock_owes_it() {
    let emulator = Emulator::new();
    let arn = created_app(&emulator, "transition", &minimal("update-transition")).await;

    emulator
        .ok(
            "UpdateMlflowApp",
            &json!({ "Arn": arn.clone(), "WeeklyMaintenanceWindowStart": "Wed:12:45" }),
        )
        .await;

    // The span the clock owes `Updated` is never zero, so the first read after the call
    // reports the transient status.
    let (status, updating) = describe(&emulator, &arn).await;
    assert_eq!(
        status, 200,
        "case transition: the app must stay readable, got {status} with {updating:?}"
    );
    assert_eq!(
        str_field(&updating, "Status"),
        "Updating",
        "case transition: Status straight after the update, got {updating:?}"
    );
    // The change itself is already stored: the status is about the service finishing its
    // work, not about when the value lands.
    assert_eq!(
        str_field(&updating, "WeeklyMaintenanceWindowStart"),
        "Wed:12:45",
        "case transition: the new window must be stored at once, got {updating:?}"
    );

    let settled = poll_until_status(&emulator, "transition", &arn, "Updated").await;
    let again = poll_until_status(&emulator, "transition", &arn, "Updated").await;
    assert_eq!(
        again, settled,
        "case transition: a settled app must read back identically"
    );

    // A second update over one still in flight is refused naming the state in the way: the
    // app is `Updating` until the clock settles it.
    emulator
        .ok(
            "UpdateMlflowApp",
            &json!({ "Arn": arn.clone(), "Name": "conflict-probe" }),
        )
        .await;
    let (status, refused) = emulator
        .call(
            "UpdateMlflowApp",
            &json!({ "Arn": arn.clone(), "Name": "second-change" }),
        )
        .await;
    assert_eq!(
        status, 400,
        "case conflict: a second change over one in flight must be refused, got {status} \
         with {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        "ConflictException",
        "case conflict: expected the operation's modelled conflict error, got {refused:?}"
    );
    assert_eq!(
        message(&refused),
        "Can't update Mlflow App in the state (UPDATING).",
        "case conflict: the refusal must name the state in the way, got {:?}",
        message(&refused)
    );
    // The refused change landed nowhere: the app still carries the first update's name.
    let settled = poll_until_status(&emulator, "conflict", &arn, "Updated").await;
    assert_eq!(
        str_field(&settled, "Name"),
        "conflict-probe",
        "case conflict: the refused update must have changed nothing, got {settled:?}"
    );
}

/// RULE: `DeleteMlflowApp` takes the app down through a transient status — `Deleting`
/// straight after the call, `Deleted` once the clock owes it — and the app stays
/// `Deleted`, so a client that waits for the teardown before releasing the app's artifact
/// store and role terminates.
#[tokio::test]
async fn deleting_an_mlflow_app_drives_it_to_deleted_and_keeps_it_there() {
    let emulator = Emulator::new();

    // Rows: the status the app is in when the delete lands — settled from its create, and
    // settled from an update — since a delete is taken from either.
    for case in ["deleted-after-create", "deleted-after-update"] {
        let arn = created_app(&emulator, case, &minimal(case)).await;
        if case == "deleted-after-update" {
            emulator
                .ok(
                    "UpdateMlflowApp",
                    &json!({ "Arn": arn.clone(), "Name": "updated-then-deleted" }),
                )
                .await;
            poll_until_status(&emulator, case, &arn, "Updated").await;
        }

        let deleted = emulator
            .ok("DeleteMlflowApp", &json!({ "Arn": arn.clone() }))
            .await;
        assert_eq!(
            deleted.get("Arn").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {case:?}: the delete must answer the ARN it took down, got {deleted:?}"
        );

        let (status, deleting) = describe(&emulator, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the app must stay readable, got {status} with {deleting:?}"
        );
        assert!(
            ["Deleting", "Deleted"].contains(&str_field(&deleting, "Status").as_str()),
            "case {case:?}: Status straight after the delete, got {deleting:?}"
        );

        let settled = poll_until_status(&emulator, case, &arn, "Deleted").await;
        // A second delete of an app already down is refused naming the state it is in, and
        // leaves the app exactly where it is.
        let (status, refused) = emulator
            .call("DeleteMlflowApp", &json!({ "Arn": arn.clone() }))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a delete of an app already down must be refused, got {status} \
             with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected the family's refusal code, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            "Can't delete Mlflow App in the state (DELETED).",
            "case {case:?}: the refusal must name the state it is in, got {:?}",
            message(&refused)
        );
        let after_repeat = poll_until_status(&emulator, case, &arn, "Deleted").await;
        assert_eq!(
            after_repeat, settled,
            "case {case:?}: a refused delete must leave the app exactly as it was"
        );

        // An app that has been taken down takes no further change either.
        let (status, refused) = emulator
            .call(
                "UpdateMlflowApp",
                &json!({ "Arn": arn.clone(), "Name": "after-the-delete" }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: an update of a deleted app must be refused, got {status} with \
             {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ConflictException",
            "case {case:?}: expected the modelled conflict error, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            "Can't update Mlflow App in the state (DELETED).",
            "case {case:?}: the refusal must name the state in the way, got {:?}",
            message(&refused)
        );
    }
}

/// RULE: an `MlflowAppArn` no app was created under resolves to no app, so both the update
/// and the delete refuse with their modelled `ResourceNotFound` (HTTP 400) carrying the one
/// FIXED sentence this error class has — which repeats nothing from the request — and the app
/// that does exist is untouched.
#[tokio::test]
async fn updating_or_deleting_an_arn_no_app_was_created_under_is_refused() {
    let emulator = Emulator::new();
    let existing = created_app(&emulator, "existing", &minimal("exists")).await;
    let existing_id = existing
        .rsplit(":mlflow-app/")
        .next()
        .expect("the ARN carries an id")
        .to_string();
    let account = crate::inference_deployment_lifecycle::ACCOUNT;

    // Rows: an id nothing minted, the known id in another Region and under another account
    // (the ARN is the identity, so both are part of it) — every row satisfies
    // `MlflowAppArn`'s modelled pattern.
    let cases: Vec<(&str, String)> = vec![
        (
            "unknown-id",
            format!("arn:aws:sagemaker:us-east-1:{account}:mlflow-app/app-FFFFFFFFFFFF"),
        ),
        (
            "known-id-in-another-region",
            format!("arn:aws:sagemaker:eu-west-1:{account}:mlflow-app/{existing_id}"),
        ),
        (
            "known-id-under-another-account",
            format!("arn:aws:sagemaker:us-east-1:210987654321:mlflow-app/{existing_id}"),
        ),
    ];
    for (case, arn) in &cases {
        for target in ["UpdateMlflowApp", "DeleteMlflowApp"] {
            let (status, refused) = emulator
                .call(target, &json!({ "Arn": arn, "Name": "nothing-to-change" }))
                .await;
            assert_eq!(
                status, 400,
                "case {case:?} {target}: expected HTTP 400, got {status} with {refused:?}"
            );
            assert_eq!(
                error_code(&refused),
                "ResourceNotFound",
                "case {case:?} {target}: expected the modelled error code, got {refused:?}"
            );
            assert_eq!(
                message(&refused),
                "MLflow app entity does not exist.",
                "case {case:?} {target}: expected the family's fixed not-found sentence, got {:?}",
                message(&refused)
            );
            assert!(
                !message(&refused).contains(arn.as_str()),
                "case {case:?} {target}: the sentence is fixed, so it must repeat nothing from \
                 the request, got {:?}",
                message(&refused)
            );
        }
    }

    // The refusals changed nothing: the app that does exist still reads back as created.
    let (status, read) = describe(&emulator, &existing).await;
    assert_eq!(
        status, 200,
        "case existing-after-refusals: expected HTTP 200, got {status} with {read:?}"
    );
    assert_eq!(
        str_field(&read, "Status"),
        "Created",
        "case existing-after-refusals: the stored app must be untouched, got {read:?}"
    );
    assert_eq!(
        str_field(&read, "RoleArn"),
        ROLE,
        "case existing-after-refusals: RoleArn, got {read:?}"
    );
}
