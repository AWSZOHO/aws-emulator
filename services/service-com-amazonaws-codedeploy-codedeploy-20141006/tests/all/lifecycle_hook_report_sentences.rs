// SPDX-License-Identifier: CC0-1.0

//! How CodeDeploy WORDS the two refusals of a lifecycle event hook's result report: a
//! status that is not a validation result, and a lifecycle event that has already
//! completed.
//!
//! Both sentences are part of the contract — a hook that branches on the message to decide
//! whether to retry or to abort reads them — so each is pinned over the set of inputs it
//! covers rather than on the one value an example carries.
//!
//! Driven through the same front door as the rest of the suite, so this service's awsJson
//! envelope and its error codes are exercised, not bypassed.

use std::time::Duration;

use serde_json::{json, Value};

use crate::codedeploy_lifecycle::{
    deployment_id_on_free_group, error_code, poll_deployment_until, s3_revision, seeded_group,
    Emulator,
};

/// How long a case waits for a transition the deployment clock owes: the deployment's own
/// run, which no case here measures — each waits for the CONDITION it is about, so the
/// budget is deliberately generous.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(30);

/// How many fresh deployments a case gives a report it expects to be SERVED, in case the
/// emulator's own completion clock settles one first — which is the refusal the second test
/// here is about, so a case about acceptance starts over rather than asserting anything
/// about wall-clock timing.
const SERVED_ATTEMPTS: usize = 5;

/// Create an application and a deployment group on `platform`, answering the group's name.
async fn given_group(emulator: &Emulator, application: &str, platform: &str) -> String {
    seeded_group(emulator, application, platform).await
}

/// Create one deployment of `group`, waiting out a group that is still running one,
/// answering the minted deployment id.
async fn given_deployment(emulator: &Emulator, application: &str, group: &str) -> String {
    deployment_id_on_free_group(
        emulator,
        json!({
            "applicationName": application,
            "deploymentGroupName": group,
            "revision": s3_revision("my-bucket", "app.zip"),
        }),
    )
    .await
}

/// Report `status` for hook execution `execution_id` of `deployment_id`.
async fn report(
    emulator: &Emulator,
    deployment_id: &str,
    execution_id: &str,
    status: &str,
) -> (u16, Value) {
    emulator
        .call(
            "PutLifecycleEventHookExecutionStatus",
            json!({
                "deploymentId": deployment_id,
                "lifecycleEventHookExecutionId": execution_id,
                "status": status,
            }),
        )
        .await
}

/// The sentence CodeDeploy refuses a status that is not a validation result with: fixed
/// text plus the value the request carried.
fn unsupported_status(status: &str) -> String {
    format!("Unsupported Container lifecycle event hook execution status {status}")
}

/// The sentence CodeDeploy refuses a report for a completed lifecycle event with: the
/// deployment id and the INTERNAL state that deployment is in.
fn already_in_state(deployment_id: &str, state: &str) -> String {
    format!("The deployment {deployment_id} is already in state {state}")
}

/// RULE: only the two terminal `LifecycleEventStatus` values a validation function returns
/// can be reported — "Lambda validation functions return Succeeded or Failed"
/// (`smithy_query(query="doc",shape="PutLifecycleEventHookExecutionStatus")`) — and every
/// other member of that enum is refused
/// `InvalidLifecycleEventHookExecutionStatusException` (HTTP 400) with CodeDeploy's own
/// sentence, which states the value the request carried.
#[tokio::test]
async fn a_status_that_is_not_a_validation_result_is_refused_naming_the_value() {
    let emulator = Emulator::new();
    let application = "status-worded";
    let group = given_group(&emulator, application, "Lambda").await;
    let deployment_id = given_deployment(&emulator, application, &group).await;

    // Every member of `LifecycleEventStatus`
    // (`smithy_query(query="shape",shape="LifecycleEventStatus")`: Pending, InProgress,
    // Succeeded, Failed, Skipped, Unknown) that a validation function cannot report — the
    // issue this rule was written for cited only one of them.
    let refused: &[&str] = &["Pending", "InProgress", "Skipped", "Unknown"];
    for status in refused {
        // Each row reports against its own hook execution, so no row is refused for being
        // a second report of one hook execution.
        let (code, body) = report(
            &emulator,
            &deployment_id,
            &format!("hook-{status}"),
            status,
        )
        .await;
        assert_eq!(
            (code, error_code(&body).as_str()),
            (400, "InvalidLifecycleEventHookExecutionStatusException"),
            "case {status:?}: expected the status to be refused, got {code} {body:?}"
        );
        assert_eq!(
            body["message"].as_str(),
            Some(unsupported_status(status).as_str()),
            "case {status:?}: expected CodeDeploy's own sentence, got {body:?}"
        );
    }

    // A request carrying no status at all names no result either, and is refused the same
    // way: `status` carries no `@required`, so an absent one reaches the handler.
    let (code, body) = emulator
        .call(
            "PutLifecycleEventHookExecutionStatus",
            json!({
                "deploymentId": deployment_id,
                "lifecycleEventHookExecutionId": "hook-absent",
            }),
        )
        .await;
    assert_eq!(
        (code, error_code(&body).as_str()),
        (400, "InvalidLifecycleEventHookExecutionStatusException"),
        "case an absent status: expected the report to be refused, got {code} {body:?}"
    );

    // And the two results a validation function does return are reportable, each on its
    // own deployment group so neither is refused for the other's report.
    for result in ["Succeeded", "Failed"] {
        let reported = format!("status-{}", result.to_lowercase());
        let own_group = given_group(&emulator, &reported, "Lambda").await;
        for attempt in 0..SERVED_ATTEMPTS {
            let own = given_deployment(&emulator, &reported, &own_group).await;
            let (code, body) = report(&emulator, &own, "hook-0", result).await;
            if code == 400 && error_code(&body) == "LifecycleEventAlreadyCompletedException" {
                assert!(
                    attempt + 1 < SERVED_ATTEMPTS,
                    "case {result:?}: expected one of {SERVED_ATTEMPTS} deployments to accept \
                     the report before the completion clock settled it"
                );
                continue;
            }
            assert_eq!(
                (code, body["lifecycleEventHookExecutionId"].as_str()),
                (200, Some("hook-0")),
                "case {result:?}: expected the report to be served, got {code} {body:?}"
            );
            break;
        }
    }
}

/// RULE: a lifecycle event that has already completed has no result left to report, and the
/// refusal (`LifecycleEventAlreadyCompletedException`, HTTP 400) states WHERE the deployment
/// is: the deployment id and the internal state it is already in. That holds for a second
/// report of one hook execution and for a report against a deployment that has reached a
/// terminal status, and the state named is the one that deployment is in.
#[tokio::test]
async fn a_completed_lifecycle_event_is_refused_naming_the_deployments_state() {
    let emulator = Emulator::new();

    // A hook execution that reported `Failed` failed its deployment, so a second report of
    // it reads that failure.
    let failed = "report-twice";
    let failed_group = given_group(&emulator, failed, "Lambda").await;
    let mut reported = None;
    for attempt in 0..SERVED_ATTEMPTS {
        let deployment_id = given_deployment(&emulator, failed, &failed_group).await;
        let (code, body) = report(&emulator, &deployment_id, "hook-0", "Failed").await;
        if code == 400 && error_code(&body) == "LifecycleEventAlreadyCompletedException" {
            assert!(
                attempt + 1 < SERVED_ATTEMPTS,
                "case a second report: expected one of {SERVED_ATTEMPTS} deployments to accept \
                 the first report"
            );
            continue;
        }
        assert_eq!(
            (code, body["lifecycleEventHookExecutionId"].as_str()),
            (200, Some("hook-0")),
            "case a second report: expected the first report to be served, got {code} {body:?}"
        );
        reported = Some(deployment_id);
        break;
    }
    let deployment_id = reported.expect("one deployment accepted the first report");
    let info = poll_deployment_until(
        &emulator,
        &deployment_id,
        "a second report",
        TERMINAL_DEADLINE,
        |info| info["status"].as_str() == Some("Failed"),
    )
    .await;
    assert_eq!(
        info["errorInformation"]["code"].as_str(),
        Some("HOOK_EXECUTION_FAILURE"),
        "case a second report: expected the deployment to have failed with its hook, got {info:?}"
    );
    let (code, body) = report(&emulator, &deployment_id, "hook-0", "Failed").await;
    assert_eq!(
        (code, error_code(&body).as_str()),
        (400, "LifecycleEventAlreadyCompletedException"),
        "case a second report: expected it to be refused, got {code} {body:?}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(already_in_state(&deployment_id, "FAILED").as_str()),
        "case a second report: expected the sentence naming the deployment's state, got {body:?}"
    );

    // A deployment that reached a terminal status of its own has no lifecycle event left to
    // report on either, and the refusal names THAT state.
    let settled = "already-settled";
    let settled_group = given_group(&emulator, settled, "Lambda").await;
    let settled_id = given_deployment(&emulator, settled, &settled_group).await;
    poll_deployment_until(
        &emulator,
        &settled_id,
        "a settled deployment",
        TERMINAL_DEADLINE,
        |info| info["status"].as_str() == Some("Succeeded"),
    )
    .await;
    let (code, body) = report(&emulator, &settled_id, "hook-0", "Succeeded").await;
    assert_eq!(
        (code, error_code(&body).as_str()),
        (400, "LifecycleEventAlreadyCompletedException"),
        "case a settled deployment: expected the report to be refused, got {code} {body:?}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(already_in_state(&settled_id, "SUCCEEDED").as_str()),
        "case a settled deployment: expected the sentence naming the deployment's state, got \
         {body:?}"
    );
}
