// SPDX-License-Identifier: CC0-1.0

//! What this service RECOMMENDS a customer-managed fleet scale to, over the fleets one farm
//! holds and the work one queue has waiting.
//!
//! The rule under test: **a customer-managed fleet whose `autoScalingMode` is
//! `EVENT_BASED_AUTO_SCALING` is recommended a fleet size — one worker per task of its
//! scheduling queues' jobs that is waiting to run, plus the idle workers its
//! `standbyWorkerCount` keeps standing by, held inside its own `minWorkerCount` /
//! `maxWorkerCount` window — while a fleet in `NO_SCALING` and a service-managed fleet (one
//! this service scales itself) are recommended nothing at all.** Work reaches a fleet only
//! through a queue-fleet association that is scheduling, so a fleet no association joins to the
//! queue, and one whose association has been told to stop scheduling, is recommended only the
//! workers its own floor and standby count ask for.
//!
//! The rows differ along what the rule generalises over: the fleet's auto scaling mode
//! (event-based, no scaling, a service-managed fleet that declares no mode), where its window
//! sits relative to the waiting work (above it, below it, at zero), how many workers it keeps
//! standing by, and whether the queue's work reaches it at all (associated, never associated,
//! an association told to stop scheduling). Every row is a fleet of ONE farm, over ONE queue's work,
//! so the rows differ only in the fleet.
//!
//! The recommendation is read off the store, because what carries it to a client is an
//! EventBridge event rather than an answer of this service
//! (`core/router/tests/all/deadline_fleet_size_recommendation_reaches_its_queue_target.rs`
//! drives that half through the whole emulator); everything it is computed from — the farm, the
//! queue, the fleets, the associations and the job — is built through this service's own HTTP
//! calls, exactly as every other suite here does.
//!
//! Nothing here sleeps for a span: the one wait is for the CONDITION that the submitted job's
//! work is ready to run, looked at again until it holds or a generous deadline passes.

use std::time::Duration;

use serde_json::{json, Value};

use crate::farm_queue_job::{string_at, Emulator};
use crate::fleet::{create_fleet_path, customer_managed, service_managed, ROLE_ARN};
use crate::get_session_action::template;
use crate::queue_fleet_association::{ask_for_status, associate};

/// How long the poll for the submitted job's work to be ready keeps looking before the test
/// gives up.
///
/// Generous on purpose: the wait is for the CONDITION, so a loaded machine takes longer to
/// converge rather than failing.
const READY_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll waits between two reads of the job.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How many tasks the submitted job declares, which is the work every row's fleet is measured
/// against.
const WAITING_TASKS: i64 = 3;

/// A customer-managed configuration in `mode`, keeping `standby` idle workers standing by.
///
/// `mode` is `AutoScalingMode` (`smithy_query(query="shape", shape="AutoScalingMode")`) and
/// `standbyWorkerCount` is "the number of idle workers maintained and ready to process incoming
/// tasks. The default is 0" (`smithy_query(query="shape",
/// shape="CustomerManagedAutoScalingConfiguration")`), so a row that names none is a fleet that
/// keeps none.
fn scaling_configuration(mode: &str, standby: Option<i64>) -> Value {
    let mut configuration = customer_managed("LINUX", "x86_64", json!({}));
    configuration["customerManaged"]["mode"] = json!(mode);
    if let Some(standby) = standby {
        configuration["customerManaged"]["autoScalingConfiguration"] =
            json!({"standbyWorkerCount": standby});
    }
    configuration
}

/// Create a fleet of `farm_id` carrying `configuration` and the worker-count window `window`,
/// answering its id.
async fn create_fleet_scaling(
    emulator: &Emulator,
    farm_id: &str,
    display_name: &str,
    configuration: &Value,
    window: (i64, i64),
) -> String {
    let (status, body) = emulator
        .post(
            &create_fleet_path(farm_id),
            json!({
                "displayName": display_name,
                "roleArn": ROLE_ARN,
                "minWorkerCount": window.0,
                "maxWorkerCount": window.1,
                "configuration": configuration,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateFleet {display_name}: expected 200, got {status} with {body}"
    );
    body.get("fleetId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateFleet {display_name}: expected a fleetId in {body}"))
        .to_string()
}

/// Poll the job until its tasks are waiting to run, which is what makes the work this suite
/// measures PENDING.
async fn wait_until_ready(emulator: &Emulator, farm_id: &str, queue_id: &str, job_id: &str) {
    let path = format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs/{job_id}");
    let deadline = std::time::Instant::now() + READY_DEADLINE;
    loop {
        let (status, job) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "GetJob {job_id}: expected 200, got {status} with {job}"
        );
        if string_at(&job, "taskRunStatus") == "READY" {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "GetJob {job_id}: the job's work never became ready, last read {job}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One fleet of the table: how it is configured, whether the queue's work reaches it, and the
/// size it must then be recommended.
struct Row {
    case: &'static str,
    configuration: Value,
    /// `minWorkerCount` / `maxWorkerCount` the fleet is created with.
    window: (i64, i64),
    /// Whether a queue-fleet association joins this fleet to the queue holding the work.
    associated: bool,
    /// The `QueueFleetAssociationStatus` the association is then asked for, if any.
    asked_for: Option<&'static str>,
    /// The recommended size, or `None` for a fleet nothing is recommended for.
    expected: Option<i32>,
}

/// RULE: the recommended fleet size is the work waiting for the fleet plus its standing-by
/// workers, held inside its own window — and only for a fleet whose owner scales it on this
/// service's recommendations.
#[tokio::test]
async fn the_recommended_fleet_size_is_the_waiting_work_each_fleet_can_take() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("recommendations").await;
    let queue_id = emulator.queue(&farm_id, "render").await;

    // THE TABLE: one queue's work, measured against fleets that differ in mode, window, standby
    // count and whether that work reaches them at all.
    let rows = [
        Row {
            case: "an event-based fleet whose window takes every waiting task",
            configuration: scaling_configuration("EVENT_BASED_AUTO_SCALING", None),
            window: (0, 10),
            associated: true,
            asked_for: None,
            expected: Some(3),
        },
        Row {
            case: "an event-based fleet capped below the waiting tasks",
            configuration: scaling_configuration("EVENT_BASED_AUTO_SCALING", None),
            window: (0, 2),
            associated: true,
            asked_for: None,
            expected: Some(2),
        },
        Row {
            case: "an event-based fleet keeping idle workers standing by",
            configuration: scaling_configuration("EVENT_BASED_AUTO_SCALING", Some(2)),
            window: (0, 10),
            associated: true,
            asked_for: None,
            expected: Some(5),
        },
        Row {
            case: "an event-based fleet whose floor is above the waiting tasks",
            configuration: scaling_configuration("EVENT_BASED_AUTO_SCALING", None),
            window: (6, 10),
            associated: true,
            asked_for: None,
            expected: Some(6),
        },
        Row {
            case: "an event-based fleet that may run no worker at all",
            configuration: scaling_configuration("EVENT_BASED_AUTO_SCALING", Some(4)),
            window: (0, 0),
            associated: true,
            asked_for: None,
            expected: Some(0),
        },
        Row {
            case: "a fleet whose owner asked for no scaling",
            configuration: scaling_configuration("NO_SCALING", None),
            window: (0, 10),
            associated: true,
            asked_for: None,
            expected: None,
        },
        Row {
            case: "a service-managed fleet, which this service scales itself",
            configuration: service_managed("LINUX", "x86_64", "on-demand", json!({})),
            window: (0, 10),
            associated: true,
            asked_for: None,
            expected: None,
        },
        Row {
            case: "an event-based fleet no association puts the queue's work on",
            configuration: scaling_configuration("EVENT_BASED_AUTO_SCALING", Some(1)),
            window: (0, 10),
            associated: false,
            asked_for: None,
            expected: Some(1),
        },
        Row {
            case: "an event-based fleet whose association was told to stop scheduling",
            configuration: scaling_configuration("EVENT_BASED_AUTO_SCALING", None),
            window: (0, 10),
            associated: true,
            asked_for: Some("STOP_SCHEDULING_AND_CANCEL_TASKS"),
            expected: Some(0),
        },
    ];

    let mut fleets: Vec<String> = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let fleet_id = create_fleet_scaling(
            &emulator,
            &farm_id,
            &format!("fleet-{index}"),
            &row.configuration,
            row.window,
        )
        .await;
        if row.associated {
            associate(&emulator, &farm_id, &queue_id, &fleet_id).await;
        }
        if let Some(asked_for) = row.asked_for {
            let (status, body) =
                ask_for_status(&emulator, &farm_id, &queue_id, &fleet_id, asked_for).await;
            assert_eq!(
                status, 200,
                "case {:?}: expected UpdateQueueFleetAssociation to answer 200, got {status} \
                 with {body}",
                row.case
            );
        }
        fleets.push(fleet_id);
    }

    // The work: one job of this queue declaring `WAITING_TASKS` tasks. Its tasks are waiting
    // only once the creation the clock owes has converged, which the poll waits for.
    let (status, created) = emulator
        .post(
            &format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs"),
            json!({
                "template": template("render", WAITING_TASKS),
                "templateType": "JSON",
                "priority": 50,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateJob: expected 200, got {status} with {created}"
    );
    let job_id = string_at(&created, "jobId");
    wait_until_ready(&emulator, &farm_id, &queue_id, &job_id).await;

    for (row, fleet_id) in rows.iter().zip(&fleets) {
        let recommended = emulator
            .store()
            .lock()
            .recommended_fleet_size(&farm_id, fleet_id);
        assert_eq!(
            recommended, row.expected,
            "case {:?}: expected the fleet {fleet_id} to be recommended {:?} for \
             {WAITING_TASKS} waiting task(s), got {recommended:?}",
            row.case, row.expected
        );
    }

    // The work waiting is the queue's own, so a fleet of a farm that holds no such work is
    // recommended nothing beyond its floor: the same reading, applied to a second queue nothing
    // was submitted to.
    let idle_queue = emulator.queue(&farm_id, "idle").await;
    let idle_fleet = create_fleet_scaling(
        &emulator,
        &farm_id,
        "fleet-idle",
        &scaling_configuration("EVENT_BASED_AUTO_SCALING", None),
        (0, 10),
    )
    .await;
    associate(&emulator, &farm_id, &idle_queue, &idle_fleet).await;
    let recommended = emulator
        .store()
        .lock()
        .recommended_fleet_size(&farm_id, &idle_fleet);
    assert_eq!(
        recommended,
        Some(0),
        "case \"an event-based fleet of a queue nothing was submitted to\": expected no \
         workers to be recommended, got {recommended:?}"
    );
}
