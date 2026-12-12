// SPDX-License-Identifier: CC0-1.0

//! The guard `CreateWirelessGatewayTask` puts on a gateway that already has a task, over every
//! status that task can carry.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rule under test: **a wireless gateway runs at most one task, so while the task it has is
//! still ACTIVE — in any status that is not one of the two the transfer finishes in — another
//! create is refused 400 `ValidationException`, worded from the task IN FLIGHT: the gateway the
//! request addressed, the task definition that task applies, and the status it currently
//! carries, all read from the store rather than from the request. Once that task has finished,
//! or has been deleted, the gateway is free and the next create is served.**
//!
//! The rows are the WHOLE published catalog of `WirelessGatewayTaskStatus` — the
//! model-generated value list, so a model that gains a status fails this suite rather than
//! falling through the guard — and each row drives the create with a definition OTHER than the
//! one the held task applies, so a message that restated the request instead of the store would
//! fail.
//!
//! The wire harness and the task seeding helpers are the ones the sibling lifecycle suite has:
//! `tests/all/*.rs` are modules of ONE test target, so they are shared from there rather than
//! copied.

use std::sync::Arc;

use http::StatusCode;
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::destination_and_wireless_device_lifecycle::error_code;
use super::multicast_group_lifecycle::router_with_engine;
use super::wireless_gateway_task_lifecycle::{
    create_task, delete_task, get_task, seed_definition, seed_gateway,
};

use service_com_amazonaws_iotwireless_iotwireless::state::service_state;

/// `WirelessGatewayTaskStatus`'s modelled values — the model-generated constant, so the rows
/// are the published catalog and not a list copied by hand.
const TASK_STATUSES: &[&str] =
    service_com_amazonaws_iotwireless_iotwireless::ops::types::WIRELESS_GATEWAY_TASK_STATUS_VALUES;

/// The two statuses a FINISHED transfer carries: the task ran to the end, or gave up. The other
/// members of the catalog above (`FIRST_RETRY`, `IN_PROGRESS`, `PENDING`, `SECOND_RETRY`) are
/// steps on the way to one of these two, so a task carrying one is still in flight.
/// Source: `smithy_query(query="shape", shape="WirelessGatewayTaskStatus")`.
const FINISHED_STATUSES: &[&str] = &["COMPLETED", "FAILED"];

/// The `WirelessGatewayTaskStatus` a create answers with, from the same source.
const CREATED_TASK_STATUS: &str = "PENDING";

/// The sentence a create is refused with while the gateway's task is still active. Spelled out
/// here rather than imported, so a changed sentence fails this suite.
fn existing_active_task_message(gateway_id: &str, definition_id: &str, status: &str) -> String {
    format!(
        "There is an existing active task for WirelessGatewayId {gateway_id} with task \
         definition id {definition_id} and status {status}"
    )
}

/// Move the status of the task stored against `gateway` to `status`.
///
/// The one step of the transfer a client cannot drive: the gateway side of a firmware update is
/// a radio this emulator does not run, so a row that needs a task in a later status writes that
/// status onto the stored record and then drives the create over the wire against it.
fn task_status_is(engine: &Arc<engine::InMemoryEngine>, gateway: &str, status: &str) {
    let state = service_state(&**engine).expect("the iotwireless store");
    let mut store = state.lock();
    let task = store
        .wireless_gateway_tasks
        .get_mut(gateway)
        .expect("a stored gateway task");
    task.status = status.to_string();
}

/// A seeded gateway carrying a task, with the definition that task applies and a second
/// definition no task applies yet.
struct Seeded {
    gateway: String,
    held_definition: String,
    other_definition: String,
}

async fn seed(router: &MultiServiceRouter, case: &str) -> Seeded {
    let gateway = seed_gateway(
        router,
        json!({ "Name": format!("active-guard-{case}"), "LoRaWAN": {} }),
    )
    .await;
    let held_definition = seed_definition(
        router,
        json!({
            "AutoCreateTasks": false,
            "Update": { "UpdateDataSource": "s3://gateway-firmware/station-2.0.6.bin" },
        }),
    )
    .await;
    let other_definition = seed_definition(
        router,
        json!({
            "AutoCreateTasks": false,
            "Update": { "UpdateDataSource": "s3://gateway-firmware/station-2.0.7.bin" },
        }),
    )
    .await;
    let (status, created) = create_task(
        router,
        &gateway,
        json!({ "WirelessGatewayTaskDefinitionId": held_definition }),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "case {case:?}: seeding the held task expected 201, got {status} {created}"
    );
    Seeded {
        gateway,
        held_definition,
        other_definition,
    }
}

/// The guard follows the STATUS the held task carries: every status that is not one the transfer
/// finishes in blocks the next create with the sentence naming that task, and the two it does
/// finish in leave the gateway free.
#[tokio::test]
async fn the_guard_follows_the_held_tasks_status() {
    assert_eq!(
        TASK_STATUSES.len(),
        6,
        "the published catalog of WirelessGatewayTaskStatus is the rows of this suite, got \
         {TASK_STATUSES:?}"
    );

    for row in TASK_STATUSES {
        let (router, engine) = router_with_engine();
        let seeded = seed(&router, row).await;
        task_status_is(&engine, &seeded.gateway, row);

        let (status, answered) = create_task(
            &router,
            &seeded.gateway,
            json!({ "WirelessGatewayTaskDefinitionId": seeded.other_definition }),
        )
        .await;

        if FINISHED_STATUSES.contains(row) {
            // The gateway is free: the create is served, and the task it runs now is the one
            // this create asked for.
            assert_eq!(
                status,
                StatusCode::CREATED,
                "case {row:?}: a finished task blocks nothing, expected 201, got {status} \
                 {answered}"
            );
            let (status, held) = get_task(&router, &seeded.gateway).await;
            assert_eq!(
                (status, held["WirelessGatewayTaskDefinitionId"].as_str()),
                (StatusCode::OK, Some(seeded.other_definition.as_str())),
                "case {row:?}: expected the new definition applied, got {status} {held}"
            );
            assert_eq!(
                held["Status"].as_str(),
                Some(CREATED_TASK_STATUS),
                "case {row:?}: a created task starts at {CREATED_TASK_STATUS}, got {held}"
            );
            continue;
        }

        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case {row:?}: an active task must refuse the next create 400, got {status} \
             {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {row:?}: expected ValidationException, got {answered}"
        );
        let expected =
            existing_active_task_message(&seeded.gateway, &seeded.held_definition, row);
        assert_eq!(
            answered["Message"],
            json!(expected),
            "case {row:?}: expected {expected:?}, got {:?}",
            answered["Message"]
        );

        // The refusal persisted nothing: the task in flight is the one it named, status and
        // definition included.
        let (status, held) = get_task(&router, &seeded.gateway).await;
        assert_eq!(
            (
                status,
                held["WirelessGatewayTaskDefinitionId"].as_str(),
                held["Status"].as_str()
            ),
            (
                StatusCode::OK,
                Some(seeded.held_definition.as_str()),
                Some(*row)
            ),
            "case {row:?}: a refused create must leave the held task exactly as it was, got \
             {status} {held}"
        );
    }
}

/// Deleting the task frees the gateway: the create the active task refused is served
/// afterwards, for every status that blocked it.
#[tokio::test]
async fn deleting_the_active_task_frees_the_gateway() {
    for row in TASK_STATUSES
        .iter()
        .filter(|status| !FINISHED_STATUSES.contains(status))
    {
        let (router, engine) = router_with_engine();
        let seeded = seed(&router, row).await;
        task_status_is(&engine, &seeded.gateway, row);

        let (status, answered) = delete_task(&router, &seeded.gateway).await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {row:?}: deleting the task expected 204, got {status} {answered}"
        );

        let (status, created) = create_task(
            &router,
            &seeded.gateway,
            json!({ "WirelessGatewayTaskDefinitionId": seeded.other_definition }),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {row:?}: a gateway whose task was deleted must take another, got {status} \
             {created}"
        );
        assert_eq!(
            created["WirelessGatewayTaskDefinitionId"].as_str(),
            Some(seeded.other_definition.as_str()),
            "case {row:?}: expected the new definition in the answer, got {created}"
        );
    }
}
