// SPDX-License-Identifier: CC0-1.0

//! The scale-in protection WINDOW of a running Fargate service task, held across a stretch of
//! reads and then RE-APPLIED — driven end to end over the shared wire harness in
//! [`crate::ecs_wire`].
//!
//! The rule under test, over the whole class rather than one request:
//!
//! > Every `UpdateTaskProtection` that turns protection on stores ONE instant — the instant
//! > THAT call was made plus the period it named — replacing whatever window the task already
//! > held, and that stored instant is what the report answers: `GetTaskProtection` keeps
//! > answering the same `expirationDate` with `protectionEnabled` true for as long as the
//! > protection is held, however many reads are made and however much of the clock passes
//! > between them, because reading a protection neither moves it nor refreshes it. A LATER
//! > call naming the SAME period is therefore answered a later date, further on by the time
//! > that passed between the two calls, and the report answers that new date from then on.
//!
//! The docs the rule is read off, each from this service's own model
//! (`smithy_query(query="doc",shape="UpdateTaskProtectionRequest",member="expiresInMinutes")`
//! and `(shape="ProtectedTask",member="expirationDate")`):
//!
//! * `UpdateTaskProtection`: "The `expiresInMinutes` property is always reset when you invoke
//!   this operation for a task that already has `protectionEnabled` set to true. You can keep
//!   extending the protection expiration period of a task by invoking this operation
//!   repeatedly."
//! * `UpdateTaskProtectionRequest$expiresInMinutes`: "the duration for task protection in
//!   minutes. You can specify a value from 1 minute to up to 2,880 minutes (48 hours) ... If
//!   you don't specify the time, then the task is automatically protected for 120 minutes (2
//!   hours)."
//! * `ProtectedTask$expirationDate`: "The epoch time when protection for the task will
//!   expire."
//! * `GetTaskProtection` is `@readonly` — a report of the protection a task holds, so it is
//!   never what changes it.
//!
//! The rows span the periods a call may name: the two bounds the member publishes (1 and
//! 2,880 minutes), a value inside them, and the absent member, whose period the member states
//! as well — each applied in turn to the SAME task, so a row runs against a task the row
//! before it protected for a different period and a window that was KEPT rather than reset
//! passes no row but the one whose period set it. Every row holds the protection across a
//! STRETCH of reads taken while the clock moves on, which is what a client refreshing
//! protection from inside a long-running task does, and the hold is driven by reading until
//! the clock has moved rather than by sleeping a span.
//!
//! Nothing here reaches into the state struct: the cluster, the revision and the service are
//! created through the ECS front door, and every value asserted is read back through
//! `DescribeTasks`, `ListTasks`, `UpdateTaskProtection` and `GetTaskProtection`.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, list, ok, poll_until, service, string,
};
use crate::list_service_deployments::epoch_seconds;

/// The cluster the service below runs in. It holds no container instance: a Fargate service
/// places its tasks on capacity nobody registers.
const CLUSTER: &str = "protecthold";

/// The task-definition family that service runs, and the container of its one revision.
const FAMILY: &str = "protectholdfamily";
const CONTAINER: &str = "app";

/// The service whose one task every row protects.
const SERVICE: &str = "protectholdservice";

/// The program that container runs: the shape a long-running service container takes, so the
/// task the rows protect is up for every read they make of it.
const LONG_WAIT: &str = "sleep 3600";

/// How long the HOLD of each row goes on for: the stretch of reads is taken until the clock
/// has moved at least this far past the call that protected the task, so the re-application
/// that follows it is a call made a measurable time after the first one. One second of the
/// clock, which is the resolution the forward shift is then weighed at.
const HOLD: f64 = 1.0;

/// How long the reads of a hold are spaced apart, and the fewest a hold must take: a read is
/// made, the loop looks again, and the hold ends on the CLOCK rather than on a count — so the
/// count is only ever asserted to be more than one, which is what makes the stretch a stretch.
const READ_INTERVAL: Duration = Duration::from_millis(50);
const FEWEST_READS: usize = 2;

/// How far a reported epoch may sit outside the window the call that stored it was bracketed
/// by: the instants a response reports are truncated to the millisecond, and the floats cross
/// the wire as decimal text, so one millisecond and the rounding either side of it is allowed
/// for — never a share of the period itself.
const EPOCH_ROUNDING: f64 = 0.002;

/// One row of the table: the `expiresInMinutes` the call names, and the period that stands
/// for — the member's own value where it names one, and the period the member documents for a
/// call that names none.
struct Row {
    case: &'static str,
    requested: Option<i64>,
    minutes: i64,
}

/// The periods a call may name, from `UpdateTaskProtectionRequest$expiresInMinutes`: the
/// published minimum, a value inside the range, the published maximum, and the absent member,
/// whose 120 minutes that same member documents.
const ROWS: [Row; 4] = [
    Row {
        case: "the published minimum of one minute",
        requested: Some(1),
        minutes: 1,
    },
    Row {
        case: "a period inside the range",
        requested: Some(10),
        minutes: 10,
    },
    Row {
        case: "the published maximum of 2,880 minutes",
        requested: Some(2_880),
        minutes: 2_880,
    },
    Row {
        case: "no period at all, which is protection for 120 minutes",
        requested: None,
        minutes: 120,
    },
];

/// The `protectedTasks` entry `operation` reports for `task`, asserting the call reports no
/// failure for a task of a service.
async fn protection(
    router: &MultiServiceRouter,
    operation: &str,
    mut request: Value,
    task: &str,
    case: &str,
) -> Value {
    request["cluster"] = json!(CLUSTER);
    request["tasks"] = json!([task]);
    let body = ok(router, operation, request, case).await;
    assert!(
        list(&body, "failures", case).is_empty(),
        "case {case:?}: expected {operation} to report no failure for a service task, got {body}"
    );
    let reported = list(&body, "protectedTasks", case);
    assert_eq!(
        reported.len(),
        1,
        "case {case:?}: expected {operation} to answer about the one task named, got {body}"
    );
    reported
        .into_iter()
        .next()
        .expect("the one entry just counted")
}

/// Turn protection on for `task` for the period `row` names, answering the epoch this machine
/// read BEFORE the call, the `expirationDate` the call reported, and the epoch it read AFTER
/// it — the window the call's own instant lies inside, whatever else the machine was doing.
async fn protect(
    router: &MultiServiceRouter,
    row: &Row,
    task: &str,
    case: &str,
) -> (f64, f64, f64) {
    let mut request = json!({ "protectionEnabled": true });
    if let Some(requested) = row.requested {
        request["expiresInMinutes"] = json!(requested);
    }
    let before = epoch_seconds();
    let reported = protection(router, "UpdateTaskProtection", request, task, case).await;
    let after = epoch_seconds();
    assert_eq!(
        reported["protectionEnabled"].as_bool(),
        Some(true),
        "case {case:?}: expected the call to report the protection it stored, got {reported}"
    );
    (before, expiry(&reported, case), after)
}

/// The epoch instant a protection answer reports the protection expires at.
fn expiry(reported: &Value, case: &str) -> f64 {
    reported["expirationDate"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected an expirationDate on a protected task, got {reported}")
    })
}

/// Assert that `expiry` is the instant of a call bracketed by `before`..=`after` plus
/// `minutes`, which holds however long the machine took over the call.
fn assert_expiry_of_call(case: &str, minutes: i64, before: f64, expiry: f64, after: f64) {
    let period = (minutes * 60) as f64;
    assert!(
        expiry >= before + period - EPOCH_ROUNDING,
        "case {case:?}: expected an expiry at least {minutes} minute(s) past the instant before \
         the call ({}), got {expiry}",
        before + period
    );
    assert!(
        expiry <= after + period + EPOCH_ROUNDING,
        "case {case:?}: expected an expiry at most {minutes} minute(s) past the instant after \
         the call ({}), got {expiry}",
        after + period
    );
}

/// Read the protection of `task` over and over until the clock has moved [`HOLD`] past
/// `protected_at`, asserting every read reports the protection ON at exactly `stored` — the
/// instant the call that protected it answered, which no read may move — and answering how
/// many reads the hold took.
async fn hold_and_read(
    router: &MultiServiceRouter,
    task: &str,
    stored: f64,
    protected_at: f64,
    case: &str,
) -> usize {
    let mut reads = 0;
    loop {
        let reported = protection(router, "GetTaskProtection", json!({}), task, case).await;
        reads += 1;
        assert_eq!(
            (
                reported["protectionEnabled"].as_bool(),
                expiry(&reported, case)
            ),
            (Some(true), stored),
            "case {case:?}: expected read {reads} of the hold to report the stored window \
             {stored}, got {reported}"
        );
        if epoch_seconds() >= protected_at + HOLD && reads >= FEWEST_READS {
            return reads;
        }
        ::tokio::time::sleep(READ_INTERVAL).await;
    }
}

/// Register the one revision the service runs: Fargate-compatible, `awsvpc`, one essential
/// container on a long wait.
async fn register_definition(router: &MultiServiceRouter, case: &str) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": "public.ecr.aws/nginx/nginx:latest",
                "essential": true,
                "command": ["sh", "-c", LONG_WAIT],
            }],
        }),
        case,
    )
    .await;
}

/// The ARN of the one task the service holds, waited for as the CONDITION that it reports
/// `RUNNING` — the transitions a launch takes are the clock's, so the task is looked for again
/// rather than slept on.
async fn running_task(router: &MultiServiceRouter, case: &str) -> String {
    let listed = poll_until(
        case,
        "the service to hold one task",
        || {
            ok(
                router,
                "ListTasks",
                json!({ "cluster": CLUSTER, "serviceName": SERVICE }),
                case,
            )
        },
        |body| list(body, "taskArns", case).len() == 1,
    )
    .await;
    let task_arn = list(&listed, "taskArns", case)[0]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a task ARN, got {listed}"))
        .to_string();
    poll_until(
        case,
        "the service's task to reach RUNNING",
        || {
            ok(
                router,
                "DescribeTasks",
                json!({ "cluster": CLUSTER, "tasks": [task_arn.clone()] }),
                case,
            )
        },
        |body| {
            list(body, "tasks", case)
                .first()
                .is_some_and(|task| task["lastStatus"] == json!("RUNNING"))
        },
    )
    .await;
    task_arn
}

/// The `lastStatus` the one task of the service reports.
async fn last_status(router: &MultiServiceRouter, task: &str, case: &str) -> String {
    let described = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": [task] }),
        case,
    )
    .await;
    string(&list(&described, "tasks", case)[0], "lastStatus", case)
}

#[tokio::test]
async fn a_held_protection_window_is_reset_by_a_later_call_of_the_same_period() {
    let router = service();
    let case = "setup";
    create_cluster(&router, CLUSTER, case).await;
    register_definition(&router, case).await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": FAMILY,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    let task_arn = running_task(&router, case).await;

    for row in &ROWS {
        let case = row.case;

        // The period the call named, measured off THAT call rather than off any instant a
        // previous row left on the task.
        let (before, stored, after) = protect(&router, row, &task_arn, case).await;
        assert_expiry_of_call(case, row.minutes, before, stored, after);

        // The hold: the protection is read over and over while the clock moves on, and every
        // read answers the one instant the call stored. A read is a report, so none of them
        // moves the window, refreshes it or lets it lapse.
        let reads = hold_and_read(&router, &task_arn, stored, after, case).await;
        assert!(
            reads >= FEWEST_READS,
            "case {case:?}: expected the hold to take at least {FEWEST_READS} reads, got {reads}"
        );

        // And the SAME period named again is reset from the LATER call's own instant: the
        // window moves forward by the time that passed between the two calls, which the
        // brackets either call was read inside bound from both sides.
        let (again_before, again, again_after) = protect(&router, row, &task_arn, case).await;
        assert_expiry_of_call(case, row.minutes, again_before, again, again_after);
        let shift = again - stored;
        assert!(
            shift >= again_before - after - EPOCH_ROUNDING
                && shift <= again_after - before + EPOCH_ROUNDING,
            "case {case:?}: expected the re-applied period to move the window forward by the \
             time between the two calls ({} to {} seconds), got {shift}",
            again_before - after,
            again_after - before
        );

        // The new window is PERSISTED, not merely answered: the report reads it back.
        let reported = protection(&router, "GetTaskProtection", json!({}), &task_arn, case).await;
        assert_eq!(
            (
                reported["protectionEnabled"].as_bool(),
                expiry(&reported, case)
            ),
            (Some(true), again),
            "case {case:?}: expected the report to answer the window the last call stored, got \
             {reported}"
        );
    }

    // Every row above protected the SAME task, which was up for all of it: a window held
    // across reads is a window held on a task that is still running.
    let case = "the task the rows protected";
    assert_eq!(
        last_status(&router, &task_arn, case).await,
        "RUNNING",
        "case {case:?}: expected the protected task to still be running"
    );
}

/// A second suite rather than more rows above: what a hold proves for a task whose protection
/// was taken OFF is that nothing puts it back — a report keeps answering it off, with no date
/// at all, however long it is read for.
#[tokio::test]
async fn a_protection_taken_off_stays_off_across_a_hold_of_reads() {
    let router = service();
    let case = "protection taken off";
    create_cluster(&router, CLUSTER, case).await;
    register_definition(&router, case).await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": FAMILY,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    let task_arn = running_task(&router, case).await;

    let (_, stored, _) = protect(&router, &ROWS[1], &task_arn, case).await;
    let taken_off = protection(
        &router,
        "UpdateTaskProtection",
        json!({ "protectionEnabled": false }),
        &task_arn,
        case,
    )
    .await;
    assert_eq!(
        taken_off["protectionEnabled"].as_bool(),
        Some(false),
        "case {case:?}: expected the call to report the protection off, got {taken_off}"
    );

    let off_at = epoch_seconds();
    let mut reads = 0;
    loop {
        let reported = protection(&router, "GetTaskProtection", json!({}), &task_arn, case).await;
        reads += 1;
        assert_eq!(
            reported["protectionEnabled"].as_bool(),
            Some(false),
            "case {case:?}: expected read {reads} to report the protection still off, got \
             {reported}"
        );
        assert!(
            reported.get("expirationDate").is_none_or(Value::is_null),
            "case {case:?}: expected no expirationDate on an unprotected task, got {reported} \
             (the window it had was {stored})"
        );
        if epoch_seconds() >= off_at + HOLD && reads >= FEWEST_READS {
            break;
        }
        ::tokio::time::sleep(READ_INTERVAL).await;
    }

    // And a call made after that hold protects the task again from ITS own instant, later than
    // the window the first call stored.
    let (before, again, after) = protect(&router, &ROWS[1], &task_arn, case).await;
    assert_expiry_of_call(case, ROWS[1].minutes, before, again, after);
    assert!(
        again > stored,
        "case {case:?}: expected the later call to store a later window than {stored}, got {again}"
    );
}
