// SPDX-License-Identifier: CC0-1.0

//! The WINDOW a scale-in protection call stores, over the launch types a service task runs
//! under — driven end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test, over the whole class rather than one request:
//!
//! > A call that turns a service task's scale-in protection ON stores the instant THAT CALL
//! > was made plus the period it named, replacing whatever window the task already held, and
//! > nothing else moves it: every read answers that one stored instant, so two reads with no
//! > update in between answer the same date and the SAME period asked for again a while later
//! > answers a date later by the time between the two calls. Taking protection off leaves no
//! > date at all, and a later call protects the task again from that later call's own instant.
//! > It is the protection RECORD's rule and not one launch type's, so it holds for a task of a
//! > service placed on capacity registered to the cluster and for one placed on the
//! > infrastructure Amazon Web Services manages, whose task is allocated an elastic network
//! > interface of its own before it runs.
//!
//! The docs the rule is read off
//! (`smithy_query(query="doc",shape="UpdateTaskProtectionRequest",member="expiresInMinutes")`
//! and `smithy_query(query="shape",shape="ProtectedTask")`):
//!
//! * `UpdateTaskProtection$expiresInMinutes`: "you can specify the duration for task
//!   protection in minutes", "a value from 1 minute to up to 2,880 minutes (48 hours)", and
//!   "If you don't specify the time, then the task is automatically protected for 120 minutes
//!   (2 hours)".
//! * `UpdateTaskProtection`: "The `expiresInMinutes` property is always reset when you invoke
//!   this operation for a task that already has `protectionEnabled` set to true. You can keep
//!   extending the protection expiration period of a task by invoking this operation
//!   repeatedly."
//! * `ProtectedTask$expirationDate`: "The epoch time when protection for the task will
//!   expire."
//! * `UpdateTaskProtection$protectionEnabled`: "Specify true to mark a task for protection and
//!   false to unset protection".
//!
//! The rows span WHERE the protected task runs — the two launch types a replica service places
//! tasks with, one of them over an `awsvpc` revision whose task holds its own network
//! interface — and WHICH period the call names: the member's documented default (the member
//! absent), its published lower bound, and a value between the two. A recording of one
//! ten-minute grant on one Fargate service task is a single cell of that table.
//!
//! Nothing here reaches into the state struct: the cluster, its capacity, the revisions and
//! the services are created through the ECS front door, and every date asserted is read back
//! through `UpdateTaskProtection` and `GetTaskProtection`. Nothing waits out a span either —
//! the instant a call stores is the CLOCK's, so the leg about a later call looks again until
//! the clock it is read against has moved rather than sleeping for it.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, list, ok, poll_until, register_capacity, service,
    string, POLL_BUDGET, POLL_INTERVAL,
};
use crate::list_service_deployments::epoch_seconds;

/// The cluster every row's service runs in.
const CLUSTER: &str = "protectwindow";

/// The one container every revision below declares.
const CONTAINER: &str = "app";

/// The image that container starts from, left to run its own entry point: the shape a
/// long-running service container takes, so no task of these services ends on its own.
const IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// What the setup steps every row shares are reported under.
const SETUP: &str = "setup";

/// One row of the launch table: a service of one task, and where that task runs.
struct Row {
    case: &'static str,
    service_name: &'static str,
    family: &'static str,
    /// The `launchType` the service places its task with, which `DescribeTasks` must then
    /// report for it.
    launch_type: &'static str,
    /// Whether the revision is `awsvpc` and Fargate-sized, so the task is allocated its own
    /// elastic network interface and the service carries an `awsvpcConfiguration`.
    awsvpc: bool,
}

const ROWS: [Row; 2] = [
    Row {
        case: "a service task on capacity registered to the cluster",
        service_name: "hosted",
        family: "protectwindowhosted",
        launch_type: "EC2",
        awsvpc: false,
    },
    Row {
        case: "a service task on the infrastructure Amazon Web Services manages",
        service_name: "managed",
        family: "protectwindowmanaged",
        launch_type: "FARGATE",
        awsvpc: true,
    },
];

/// The periods one cell names, as `(the `expiresInMinutes` the request carries, the minutes
/// the task is then protected for)`: the member absent, so its documented default of 120
/// minutes stands; its published lower bound; and a value between the two.
const PERIODS: [(Option<i64>, i64); 3] = [(None, 120), (Some(1), 1), (Some(10), 10)];

/// How far a reported epoch may sit outside the window the call that stored it was bracketed
/// by: the instants a response reports are truncated to the millisecond and the floats cross
/// the wire as decimal text, so one millisecond and the rounding either side of it is allowed
/// for — never a share of the period itself.
const EPOCH_ROUNDING: f64 = 0.002;

/// Register one row's revision: a single container on the image's own entry point, `awsvpc`
/// and Fargate-sized for the row placed on managed infrastructure.
async fn register_definition(router: &MultiServiceRouter, row: &Row) {
    let mut request = json!({
        "family": row.family,
        "containerDefinitions": [{
            "name": CONTAINER,
            "image": IMAGE,
            "essential": true,
            "memory": 128,
        }],
    });
    if row.awsvpc {
        request["networkMode"] = json!("awsvpc");
        request["cpu"] = json!("256");
        request["memory"] = json!("512");
        request["requiresCompatibilities"] = json!(["FARGATE"]);
    }
    ok(router, "RegisterTaskDefinition", request, row.case).await;
}

/// Create one row's service, which keeps the single task every protection call below acts on.
async fn create_service(router: &MultiServiceRouter, row: &Row) {
    let mut request = json!({
        "cluster": CLUSTER,
        "serviceName": row.service_name,
        "taskDefinition": row.family,
        "desiredCount": 1,
        "launchType": row.launch_type,
    });
    if row.awsvpc {
        request["networkConfiguration"] = awsvpc_network_configuration();
    }
    let created = ok(router, "CreateService", request, row.case).await;
    assert_eq!(
        created["service"]["desiredCount"].as_i64(),
        Some(1),
        "case {:?}: expected the create to keep the one task it was asked for, got {created}",
        row.case
    );
}

/// The one task of this row's service as `DescribeTasks` reports it, or an empty document
/// while the scheduler has not placed exactly one yet.
async fn task_view(router: &MultiServiceRouter, row: &Row) -> Value {
    let listed = ok(
        router,
        "ListTasks",
        json!({
            "cluster": CLUSTER,
            "serviceName": row.service_name,
            "desiredStatus": "RUNNING",
        }),
        row.case,
    )
    .await;
    let arns = list(&listed, "taskArns", row.case);
    if arns.len() != 1 {
        return json!({});
    }
    let described = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": arns }),
        row.case,
    )
    .await;
    list(&described, "tasks", row.case)
        .into_iter()
        .next()
        .unwrap_or_else(|| json!({}))
}

/// The ARN of that task once it reports `RUNNING`, waited for as a CONDITION: where a launch
/// has got to is the clock's. The launch type it reports is asserted on the way, so a row
/// whose task was placed somewhere other than where the row says cannot pass as that row.
async fn running_task(router: &MultiServiceRouter, row: &Row) -> String {
    let settled = poll_until(
        row.case,
        "the service's one task to report RUNNING",
        || task_view(router, row),
        |task| task["lastStatus"] == json!("RUNNING"),
    )
    .await;
    assert_eq!(
        settled["launchType"].as_str(),
        Some(row.launch_type),
        "case {:?}: expected the task to run with launchType {}, got {settled}",
        row.case,
        row.launch_type
    );
    string(&settled, "taskArn", row.case)
}

/// Turn protection on or off for `task`, naming `expiresInMinutes` when `minutes` carries one.
///
/// Answers the epoch this machine read BEFORE the call, the one `protectedTasks` entry the
/// call reported, and the epoch it read AFTER it — the window the call's own instant lies
/// inside, whatever else the machine was doing, which is what a date read off the answer is
/// weighed against ([`assert_window_of_call`]).
async fn update_protection(
    router: &MultiServiceRouter,
    task: &str,
    enabled: bool,
    minutes: Option<i64>,
    case: &str,
) -> (f64, Value, f64) {
    let mut request = json!({
        "cluster": CLUSTER,
        "tasks": [task],
        "protectionEnabled": enabled,
    });
    if let Some(minutes) = minutes {
        request["expiresInMinutes"] = json!(minutes);
    }
    let before = epoch_seconds();
    let updated = ok(router, "UpdateTaskProtection", request, case).await;
    let after = epoch_seconds();
    assert!(
        list(&updated, "failures", case).is_empty(),
        "case {case:?}: expected no failure for a task of a service, got {updated}"
    );
    let reported = list(&updated, "protectedTasks", case);
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: expected the one task named back, got {updated}"
    );
    let entry = reported.into_iter().next().expect("one entry was just counted");
    assert_eq!(
        entry["protectionEnabled"].as_bool(),
        Some(enabled),
        "case {case:?}: expected the protection the call stored to be what it reports, got {entry}"
    );
    (before, entry, after)
}

/// The same call, for a grant that must report a date: answers the epoch before the call, the
/// `expirationDate` it reported, and the epoch after it.
async fn protect_for(
    router: &MultiServiceRouter,
    task: &str,
    minutes: Option<i64>,
    case: &str,
) -> (f64, f64, f64) {
    let (before, entry, after) = update_protection(router, task, true, minutes, case).await;
    let expiry = entry["expirationDate"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected a protected task to report its expirationDate, got {entry}")
    });
    (before, expiry, after)
}

/// What `GetTaskProtection` reports for `task`: whether protection is on, and the epoch it
/// expires at when it is.
async fn read_protection(
    router: &MultiServiceRouter,
    task: &str,
    case: &str,
) -> (bool, Option<f64>) {
    let read = ok(
        router,
        "GetTaskProtection",
        json!({ "cluster": CLUSTER, "tasks": [task] }),
        case,
    )
    .await;
    assert!(
        list(&read, "failures", case).is_empty(),
        "case {case:?}: expected no failure reading a task of a service, got {read}"
    );
    let reported = list(&read, "protectedTasks", case);
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: expected the one task named back, got {read}"
    );
    let entry = &reported[0];
    (
        entry["protectionEnabled"]
            .as_bool()
            .unwrap_or_else(|| panic!("case {case:?}: expected protectionEnabled, got {read}")),
        entry["expirationDate"].as_f64(),
    )
}

/// Assert that `expiry` is the instant of a call bracketed by `before`..=`after` plus
/// `minutes` — which holds however long the machine took over the call, and fails for a date
/// measured off anything else: an earlier grant, the task's own creation, or a fixed value.
fn assert_window_of_call(case: &str, minutes: i64, before: f64, expiry: f64, after: f64) {
    let period = (minutes * 60) as f64;
    assert!(
        expiry >= before + period - EPOCH_ROUNDING,
        "case {case:?}: expected an expirationDate at least {minutes} minute(s) past the instant \
         before the call ({}), got {expiry}",
        before + period
    );
    assert!(
        expiry <= after + period + EPOCH_ROUNDING,
        "case {case:?}: expected an expirationDate at most {minutes} minute(s) past the instant \
         after the call ({}), got {expiry}",
        after + period
    );
}

#[tokio::test]
async fn a_protection_window_is_measured_from_the_call_that_stored_it() {
    let router = service();
    create_cluster(&router, CLUSTER, SETUP).await;
    // One container instance, so the row placed with the launch type that "runs your tasks on
    // Amazon EC2 instances registered to your cluster" has somewhere to run. The Fargate row
    // ignores it.
    register_capacity(&router, CLUSTER, SETUP).await;

    // Both services are created up front, so the clock-owed work of the two falls due at once
    // rather than one row's launch waiting out the other's.
    for row in &ROWS {
        register_definition(&router, row).await;
        create_service(&router, row).await;
    }

    for row in &ROWS {
        let task = running_task(&router, row).await;

        for (requested, minutes) in PERIODS {
            let case = format!("{}, expiresInMinutes {requested:?}", row.case);
            let case = case.as_str();

            // The period this call named, measured off this call — not off any instant a
            // period before it left on the task: every cell runs against a task the cell
            // before it protected for a different period, so a window that was KEPT rather
            // than reset passes no cell but the one whose period it was stored under.
            let (before, first, after) = protect_for(&router, &task, requested, case).await;
            assert_window_of_call(case, minutes, before, first, after);

            // That ONE stored instant is what a read reports, and reading never moves it, so
            // two reads with no update in between answer the same date.
            for read in 1..=2 {
                let case = format!("{case}, read {read}");
                let case = case.as_str();
                let (enabled, expiry) = read_protection(&router, &task, case).await;
                assert!(
                    enabled,
                    "case {case:?}: expected the protection the update stored to still be on"
                );
                assert_eq!(
                    expiry,
                    Some(first),
                    "case {case:?}: expected a read to report the instant the update stored, \
                     unmoved"
                );
            }

            // And the SAME period asked for again is reset from the LATER call's own instant,
            // so the date it answers is strictly later than the first's. Looked for in a loop
            // rather than after a wait: what the rule turns on is that the date follows the
            // call, so the cell re-asks until the clock it is read against has moved.
            let deadline = Instant::now() + POLL_BUDGET;
            let later = loop {
                let (before, again, after) = protect_for(&router, &task, requested, case).await;
                assert_window_of_call(case, minutes, before, again, after);
                assert!(
                    again >= first,
                    "case {case:?}: expected a re-applied period never to move the \
                     expirationDate backwards, got {again} after {first}"
                );
                if again > first {
                    break again;
                }
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: expected a later call naming the same period to answer a \
                     later expirationDate than {first}, got {again}"
                );
                ::tokio::time::sleep(POLL_INTERVAL).await;
            };
            let (enabled, expiry) = read_protection(&router, &task, case).await;
            assert!(
                enabled,
                "case {case:?}: expected the task to still be protected after the second call"
            );
            assert_eq!(
                expiry,
                Some(later),
                "case {case:?}: expected a read to report the instant the LAST update stored"
            );
        }

        // "Specify true to mark a task for protection and false to unset protection": the
        // task a period was just stored for holds no date at all once protection comes off,
        // and a later call protects it again from that call's own instant.
        let case = format!("{}, protection taken off", row.case);
        let case = case.as_str();
        let (_, entry, _) = update_protection(&router, &task, false, None, case).await;
        assert!(
            entry["expirationDate"].as_f64().is_none(),
            "case {case:?}: expected a task that is not protected to report no \
             expirationDate, got {entry}"
        );
        let (enabled, expiry) = read_protection(&router, &task, case).await;
        assert!(
            !enabled,
            "case {case:?}: expected a task whose protection was unset to read it off"
        );
        assert_eq!(
            expiry, None,
            "case {case:?}: expected no expirationDate on an unprotected task"
        );

        let case = format!("{}, protected again after being unset", row.case);
        let case = case.as_str();
        let (before, again, after) = protect_for(&router, &task, Some(1), case).await;
        assert_window_of_call(case, 1, before, again, after);
    }
}
