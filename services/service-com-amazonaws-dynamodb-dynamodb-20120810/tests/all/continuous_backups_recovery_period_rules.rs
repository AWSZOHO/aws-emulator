// SPDX-License-Identifier: CC0-1.0

//! What a `PointInTimeRecoverySpecification` may state, and what the refusal of one leaves
//! behind.
//!
//! RULE pinned here: **`RecoveryPeriodInDays` states how long continuous backups are KEPT
//! for, so it says nothing about a specification that turns them OFF: a specification whose
//! `PointInTimeRecoveryEnabled` is false and which names a recovery period beside it is
//! refused with HTTP 400 `ValidationException` and the sentence "Invalid Request: Cannot
//! specify RecoveryPeriodInDays when disabling point-in-time recovery.", before anything is
//! read or written — so the settings in force are left exactly as they were.** The
//! specifications the operation does act on keep working: an enable with a period reports
//! that period, an enable with none reports the 35-day default, and a disable with no period
//! turns recovery off.
//!
//! The rows span the period a refused disable names — each published bound of the modelled
//! `RecoveryPeriodInDays` range (1..=35) and a value between them — against the setting in
//! force when it arrives, which the refusal may not change.

use serde_json::{json, Value};

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// AWS's sentence for a disable that names a recovery period.
const DISABLE_WITH_PERIOD: &str =
    "Invalid Request: Cannot specify RecoveryPeriodInDays when disabling point-in-time recovery.";

/// The period a request that enables recovery without naming one is given: "the default
/// value is 35" (`PointInTimeRecoverySpecification$RecoveryPeriodInDays`).
const DEFAULT_RECOVERY_PERIOD: i64 = 35;

/// Create one table and wait for it to serve.
async fn active_table(router: &smithy_server_runtime::MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
}

/// The `(status, RecoveryPeriodInDays)` pair `DescribeContinuousBackups` reports.
async fn reported(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
) -> (Value, Value) {
    let described = ok(router, "DescribeContinuousBackups", json!({"TableName": name})).await;
    let recovery = described["ContinuousBackupsDescription"]["PointInTimeRecoveryDescription"]
        .clone();
    (
        recovery["PointInTimeRecoveryStatus"].clone(),
        recovery["RecoveryPeriodInDays"].clone(),
    )
}

/// Poll `DescribeContinuousBackups` until point-in-time recovery reports `status`: the
/// setting the last accepted call asked for settles on the clock.
async fn recovery_when(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    name: &str,
    status: &str,
) -> (Value, Value) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        let pair = reported(router, name).await;
        if pair.0 == json!(status) {
            return pair;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: point-in-time recovery never reached {status}, last {pair:?}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

#[tokio::test]
async fn a_disable_naming_a_recovery_period_is_refused_and_changes_nothing() {
    let router = emulator();

    // Each row names a different period, spanning the modelled range: its two published
    // bounds and a value between them. Each runs on its own table, so what the refusal left
    // behind is read back from the setting that row put in force.
    for (case, period) in [
        ("the lowest period the range admits", 1_i64),
        ("a period between the bounds", 3),
        ("the highest period the range admits", 35),
    ] {
        let name = format!("PitrDisable{period}");
        active_table(&router, &name).await;

        // The setting in force when the refused request arrives: recovery ON, with this
        // row's period.
        ok(
            &router,
            "UpdateContinuousBackups",
            json!({
                "TableName": name,
                "PointInTimeRecoverySpecification": {
                    "PointInTimeRecoveryEnabled": true,
                    "RecoveryPeriodInDays": period,
                },
            }),
        )
        .await;
        let enabled = recovery_when(&router, case, &name, "ENABLED").await;
        assert_eq!(
            enabled,
            (json!("ENABLED"), json!(period)),
            "case {case:?}: an enable naming a period reports it, got {enabled:?}"
        );

        // The illegal combination: refused, with AWS's own sentence.
        let (status, refused) = call(
            &router,
            "UpdateContinuousBackups",
            json!({
                "TableName": name,
                "PointInTimeRecoverySpecification": {
                    "PointInTimeRecoveryEnabled": false,
                    "RecoveryPeriodInDays": period,
                },
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str(), message(&refused)),
            (400, "ValidationException", DISABLE_WITH_PERIOD.to_string()),
            "case {case:?}: expected the refusal of a disable naming a period, got {status} with \
             {refused}"
        );
        assert!(
            refused.get("ContinuousBackupsDescription").is_none(),
            "case {case:?}: a refusal reports no settings, got {refused}"
        );

        // ...and nothing moved: recovery is still on, with the period it was configured
        // with.
        let after = reported(&router, &name).await;
        assert_eq!(
            after, enabled,
            "case {case:?}: the refused request must leave the settings exactly as they were, \
             got {after:?}"
        );
    }
}

#[tokio::test]
async fn the_specifications_the_operation_acts_on_keep_working() {
    let router = emulator();
    let name = "PitrLadder";
    active_table(&router, name).await;

    // The ladder around the refusal: an enable naming a period, a disable naming none, and a
    // re-enable naming none, which is given the documented default.
    ok(
        &router,
        "UpdateContinuousBackups",
        json!({
            "TableName": name,
            "PointInTimeRecoverySpecification": {
                "PointInTimeRecoveryEnabled": true,
                "RecoveryPeriodInDays": 3,
            },
        }),
    )
    .await;
    assert_eq!(
        recovery_when(&router, "an enable naming a period", name, "ENABLED").await,
        (json!("ENABLED"), json!(3)),
        "an enable naming a period reports that period"
    );

    ok(
        &router,
        "UpdateContinuousBackups",
        json!({
            "TableName": name,
            "PointInTimeRecoverySpecification": {"PointInTimeRecoveryEnabled": false},
        }),
    )
    .await;
    assert_eq!(
        recovery_when(&router, "a disable naming no period", name, "DISABLED").await,
        (json!("DISABLED"), Value::Null),
        "a disable naming no period turns recovery off and reports no period"
    );

    ok(
        &router,
        "UpdateContinuousBackups",
        json!({
            "TableName": name,
            "PointInTimeRecoverySpecification": {"PointInTimeRecoveryEnabled": true},
        }),
    )
    .await;
    assert_eq!(
        recovery_when(&router, "a re-enable naming no period", name, "ENABLED").await,
        (json!("ENABLED"), json!(DEFAULT_RECOVERY_PERIOD)),
        "a re-enable naming no period is given the documented default"
    );
}
