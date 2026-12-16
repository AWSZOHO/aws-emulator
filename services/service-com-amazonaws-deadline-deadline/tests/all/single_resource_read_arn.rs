// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the Amazon Resource Name a single-resource READ of a fleet or a
//! queue names.
//!
//! The rule under test: a read of one resource of this service reports that resource's own
//! ARN — the fixed `arn:` prefix, the `deadline` vendor field and the path segments the
//! model's own URIs nest the resource under (`farm/<farmId>/fleet/<fleetId>`,
//! `farm/<farmId>/queue/<queueId>`), with the partition, the Region the call was signed for,
//! the account this emulator presents and the ids the request path names filled in. The
//! member is therefore on EVERY such read: whatever configuration the resource was created
//! with, whichever status it is in while the clock-owed move to its terminal status is still
//! outstanding, and however many updates it has taken since. The value is the same one the
//! create reported, and it ADDRESSES the resource: the tagging plane, which resolves a
//! `resourceArn` to a stored record, reaches that resource through the value the READ handed
//! back.
//!
//! `resource_arn_members` pins the same rule across every resource KIND, depth and Region;
//! these rows vary what a read of the two resources a client fetches most varies along — the
//! fleet's `configuration` union member and market, the farm each one hangs under, the
//! status a fleet passes through on its way to `ACTIVE`, and the updates a queue and a fleet
//! take after they are created.
//!
//! The harness (`Emulator`), the fleet helpers and the tagging calls are the ones the other
//! suites drive the service with, so every call goes through routing, deserialization,
//! constraint validation, the handler and serialization, exactly as the router does in
//! production.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::farm_queue_job::{string_at, Emulator};
use crate::fleet::{
    create_fleet_path, customer_managed, get_fleet_path, service_managed, ROLE_ARN,
};
use crate::resource_tags::{deadline_arn_in, list_tags, tag_resource};
use crate::update_fleet::read_fleet;
use crate::worker::SIGNED_REGION;

/// How long a status this service owes a fleet is waited for before the test gives up. Far
/// above the span the service takes, because what is under test is the ARN of each read
/// rather than how fast the move lands.
const STATUS_DEADLINE: Duration = Duration::from_secs(60);

/// How often the fleet is read while that move is outstanding.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The terminal status a created fleet reaches (`smithy_query(query="shape",
/// shape="FleetStatus")`: the status a fleet whose creation completed is in).
const ACTIVE: &str = "ACTIVE";

fn queues_path(farm_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues")
}

fn queue_path(farm_id: &str, queue_id: &str) -> String {
    format!("{}/{queue_id}", queues_path(farm_id))
}

/// `POST` one resource and answer the create's own reply, failing the test if it was refused.
async fn created(emulator: &Emulator, case: &str, path: &str, body: Value) -> Value {
    let (status, answer) = emulator.post(path, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the create at {path} to answer 200, got {status} with {answer}"
    );
    answer
}

/// `GET /2023-10-12/farms/{farmId}/queues/{queueId}`, failing the test if it is not served.
async fn read_queue(emulator: &Emulator, farm_id: &str, queue_id: &str, case: &str) -> Value {
    let (status, queue) = emulator.get(&queue_path(farm_id, queue_id)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetQueue to answer 200, got {status} with {queue}"
    );
    queue
}

/// The `arn` an answer reports, failing the test when the member is absent or is not a
/// string — the member being absent from a 200 is exactly what this suite pins.
fn reported_arn(case: &str, reader: &str, answer: &Value) -> String {
    let named = answer.get("arn").and_then(Value::as_str);
    assert!(
        named.is_some(),
        "case {case:?}: expected {reader} to name the resource's own arn, got {answer}"
    );
    named.unwrap_or_default().to_string()
}

/// Write a tag through `arn` and read it back, answering what the tagging plane reports for
/// that ARN — the check that the value the read handed back ADDRESSES the resource.
async fn tagged_through(emulator: &Emulator, case: &str, arn: &str, marker: &str) -> Value {
    let (status, answer) =
        tag_resource(emulator, arn, json!({"tags": {"addressed-by": marker}})).await;
    assert_eq!(
        status, 204,
        "case {case:?}: expected TagResource through {arn} to answer its modelled 204, got \
         {status} with {answer}"
    );
    let (status, body) = list_tags(emulator, arn).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListTagsForResource for {arn} to answer 200, got {status} with \
         {body}"
    );
    body
}

#[tokio::test]
async fn get_fleet_names_the_fleets_own_arn_for_every_configuration_and_status() {
    let emulator = Emulator::new();

    // The rows differ along the `configuration` union member the fleet was created with, the
    // market a service managed fleet buys its instances on, the worker-count window, and the
    // farm the fleet hangs under — two farms, so no row's ARN is the previous row's.
    let configurations: Vec<(&str, Value)> = vec![
        (
            "a customer managed fleet",
            customer_managed("LINUX", "x86_64", json!({})),
        ),
        (
            "a service managed EC2 fleet on spot",
            service_managed("WINDOWS", "x86_64", "spot", json!({})),
        ),
        (
            "a service managed EC2 fleet on-demand",
            service_managed("LINUX", "arm64", "on-demand", json!({})),
        ),
    ];

    let mut made: Vec<(&str, String, String, String)> = Vec::new();
    for farm_case in ["a farm", "a second farm"] {
        let farm = created(
            &emulator,
            farm_case,
            "/2023-10-12/farms",
            json!({"displayName": format!("read-arn {farm_case}")}),
        )
        .await;
        let farm_id = string_at(&farm, "farmId");
        for (case, configuration) in &configurations {
            let fleet = created(
                &emulator,
                case,
                &create_fleet_path(&farm_id),
                json!({
                    "displayName": format!("read-arn {case}"),
                    "roleArn": ROLE_ARN,
                    "minWorkerCount": 0,
                    "maxWorkerCount": 4,
                    "configuration": configuration,
                }),
            )
            .await;
            let fleet_id = string_at(&fleet, "fleetId");
            let want = deadline_arn_in(
                SIGNED_REGION,
                &format!("farm/{farm_id}/fleet/{fleet_id}"),
            );
            assert_eq!(
                reported_arn(case, "CreateFleet", &fleet),
                want,
                "case {case:?}: expected the create to name the fleet's own ARN, got {fleet}"
            );
            // The read taken straight after the create, while the move the clock owes the
            // fleet is still outstanding: whatever status it reports, it names the ARN.
            let first = read_fleet(&emulator, &farm_id, &fleet_id, case).await;
            assert_eq!(
                reported_arn(case, "GetFleet", &first),
                want,
                "case {case:?}: expected the read of the new fleet to name its own ARN, got \
                 {first}"
            );
            made.push((case, farm_id.clone(), fleet_id, want));
        }
    }

    // And every read names it while that move lands, up to and including the terminal status
    // the fleet settles in.
    for (case, farm_id, fleet_id, want) in &made {
        let started = Instant::now();
        loop {
            let fleet = read_fleet(&emulator, farm_id, fleet_id, case).await;
            assert_eq!(
                &reported_arn(case, "GetFleet", &fleet),
                want,
                "case {case:?}: expected the read to name the fleet's own ARN, got {fleet}"
            );
            if string_at(&fleet, "status") == ACTIVE {
                break;
            }
            assert!(
                started.elapsed() < STATUS_DEADLINE,
                "case {case:?}: expected the fleet to reach {ACTIVE} within \
                 {STATUS_DEADLINE:?}, last read {fleet}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }

        // The ARN the read handed back addresses the fleet it was read for, and no other.
        let tags = tagged_through(&emulator, case, want, fleet_id).await;
        assert_eq!(
            tags.get("tags"),
            Some(&json!({"addressed-by": fleet_id.clone()})),
            "case {case:?}: expected the reported ARN to resolve to that fleet, got {tags}"
        );
    }
}

#[tokio::test]
async fn get_fleet_names_the_same_arn_after_the_fleet_is_updated() {
    let emulator = Emulator::new();
    let farm = created(
        &emulator,
        "a farm",
        "/2023-10-12/farms",
        json!({"displayName": "read-arn updated fleets"}),
    )
    .await;
    let farm_id = string_at(&farm, "farmId");
    let fleet = created(
        &emulator,
        "a fleet",
        &create_fleet_path(&farm_id),
        json!({
            "displayName": "before any update",
            "description": "before any update",
            "roleArn": ROLE_ARN,
            "minWorkerCount": 0,
            "maxWorkerCount": 4,
            "configuration": customer_managed("LINUX", "x86_64", json!({})),
        }),
    )
    .await;
    let fleet_id = string_at(&fleet, "fleetId");
    let want = deadline_arn_in(
        SIGNED_REGION,
        &format!("farm/{farm_id}/fleet/{fleet_id}"),
    );

    // The rows differ along what the update moves: the fleet's name, its description, its
    // worker-count window and the whole `configuration` union — none of which the ARN is
    // built from, so each read after each patch names the same ARN.
    let patches: Vec<(&str, Value)> = vec![
        ("no member at all", json!({})),
        ("displayName", json!({"displayName": "renamed once"})),
        ("description", json!({"description": "patched"})),
        (
            "the worker-count window",
            json!({"minWorkerCount": 1, "maxWorkerCount": 8}),
        ),
        (
            "the configuration union",
            json!({"configuration": service_managed("LINUX", "x86_64", "on-demand", json!({}))}),
        ),
    ];
    for (case, patch) in &patches {
        let (status, answer) = emulator
            .call(
                "PATCH",
                &get_fleet_path(&farm_id, &fleet_id),
                Some(patch.clone()),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateFleet to answer 200, got {status} with {answer}"
        );
        let read = read_fleet(&emulator, &farm_id, &fleet_id, case).await;
        assert_eq!(
            &reported_arn(case, "GetFleet", &read),
            &want,
            "case {case:?}: expected the read after the update to name the same ARN, got {read}"
        );
    }
}

#[tokio::test]
async fn get_queue_names_the_queues_own_arn_whatever_it_holds_and_however_it_is_updated() {
    let emulator = Emulator::new();

    // The rows differ along what the queue was created with — nothing beyond its name, every
    // optional member the create takes — and along the farm it hangs under, so no row's ARN
    // is the previous row's.
    let creates: Vec<(&str, Value)> = vec![
        ("a queue with only a name", json!({"displayName": "bare"})),
        (
            "a queue with every optional member",
            json!({
                "displayName": "fully specified",
                "description": "a queue the create filled in",
                "defaultBudgetAction": "STOP_SCHEDULING_AND_COMPLETE_TASKS",
                "roleArn": "arn:aws:iam::000000000000:role/DeadlineQueue",
                "requiredFileSystemLocationNames": ["assets"],
                "allowedStorageProfileIds": ["sp-0123456789abcdef0123456789abcdef"],
            }),
        ),
    ];

    // What an update moves, none of which the ARN is built from.
    let patches: Vec<(&str, Value)> = vec![
        ("no member at all", json!({})),
        ("displayName", json!({"displayName": "renamed once"})),
        (
            "displayName and description",
            json!({"displayName": "renamed twice", "description": "patched"}),
        ),
    ];

    for farm_case in ["a farm", "a second farm"] {
        let farm = created(
            &emulator,
            farm_case,
            "/2023-10-12/farms",
            json!({"displayName": format!("read-arn queues of {farm_case}")}),
        )
        .await;
        let farm_id = string_at(&farm, "farmId");
        for (case, request) in &creates {
            let queue = created(&emulator, case, &queues_path(&farm_id), request.clone()).await;
            let queue_id = string_at(&queue, "queueId");
            let want = deadline_arn_in(
                SIGNED_REGION,
                &format!("farm/{farm_id}/queue/{queue_id}"),
            );
            assert_eq!(
                reported_arn(case, "CreateQueue", &queue),
                want,
                "case {case:?}: expected the create to name the queue's own ARN, got {queue}"
            );

            let read = read_queue(&emulator, &farm_id, &queue_id, case).await;
            assert_eq!(
                reported_arn(case, "GetQueue", &read),
                want,
                "case {case:?}: expected the read to name the same ARN, got {read}"
            );

            for (patch_case, patch) in &patches {
                let (status, answer) = emulator
                    .call(
                        "PATCH",
                        &queue_path(&farm_id, &queue_id),
                        Some(patch.clone()),
                        None,
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?} patched with {patch_case:?}: expected UpdateQueue to answer \
                     200, got {status} with {answer}"
                );
                let read = read_queue(&emulator, &farm_id, &queue_id, patch_case).await;
                assert_eq!(
                    reported_arn(patch_case, "GetQueue", &read),
                    want,
                    "case {case:?} patched with {patch_case:?}: expected the read after the \
                     update to name the same ARN, got {read}"
                );
            }

            // The ARN the read handed back addresses the queue it was read for, and no other.
            let tags = tagged_through(&emulator, case, &want, &queue_id).await;
            assert_eq!(
                tags.get("tags"),
                Some(&json!({"addressed-by": queue_id.clone()})),
                "case {case:?}: expected the reported ARN to resolve to that queue, got {tags}"
            );
        }
    }
}
