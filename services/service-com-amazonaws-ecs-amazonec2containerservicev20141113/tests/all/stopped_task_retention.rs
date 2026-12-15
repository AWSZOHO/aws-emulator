// SPDX-License-Identifier: CC0-1.0

//! What this emulator does with the record of a task that has STOPPED when the task map
//! reaches the ceiling this emulator holds itself to, driven end to end over the shared wire
//! harness in [`crate::ecs_wire`].
//!
//! The rule under test:
//!
//! > `DescribeTasks` states what a stopped task IS: a record Amazon ECS reports for a while
//! > and then purges — "currently, stopped tasks appear in the returned results for at least
//! > one hour". So the records this store has to hold are the LIVE tasks plus the stopped ones
//! > it still reports, and the ceiling this emulator holds the task map to
//! > (`state::MAX_TASKS`, a bound of the emulator's own — the real service publishes none)
//! > falls on the records it no longer owes anybody: the stopped ones, oldest stop first
//! > (`state::MAX_STOPPED_TASKS`). It never falls on the work a caller asks for. A placement
//! > refused, or a service's shortfall left unplaced, because of tasks that have already
//! > stopped is work refused for a reason the real service has none of — and one service whose
//! > revision cannot stay up would otherwise wedge the whole store, because its scheduler
//! > replaces every task it loses ("if any of your tasks fail or stop, the Amazon ECS service
//! > scheduler launches another instance of your task definition to replace it") and each
//! > replacement leaves another stopped record behind.
//!
//! The rows differ along HOW a record came to be stopped — which is what the rule generalises
//! over, a stopped record being a stopped record however it got there: a task a caller stopped
//! with `StopTask`, and a task that ended the work it was placed to do on its own. Both are
//! reclaimed, in the order they stopped, while the task that is still RUNNING is kept
//! whatever the map holds.
//!
//! The row that ends its own work is ONE batch, waited out before anything else is placed,
//! and the records that carry the map past the ceiling are stops a CALLER asked for. That is
//! deliberate: a task ends its own work when an ESSENTIAL container of it has exited, and this
//! emulator performs at most `state::MAX_CONTAINER_RUNS` container programs at once, giving
//! the room for a container that starts later up out of the run that has been going longest —
//! a run it then claims nothing about, so the task it belonged to records no exit and goes on
//! running. How many of a few hundred tasks placed together ever end their own work is
//! therefore a question about how fast the host performed their programs, while a stop a
//! caller asked for is recorded against the task itself and taken to `STOPPED` by the clock
//! alone. Driving the bulk of the fill through `StopTask` is what makes this case say the same
//! thing on an idle machine and on a loaded one; every wait below is for the CONDITION the
//! store has to reach ([`poll_until`]), never for a span.
//!
//! Nothing here reaches into the state struct: every task asserted is read back through
//! `DescribeTasks` and `RunTask`'s own answer, so a store that refused a placement, or dropped
//! a live task, cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::{
    MAX_STOPPED_TASKS, MAX_TASKS,
};

use crate::ecs_wire::{cluster_with_capacity, list, ok, poll_until, service, string};
use crate::task_lifecycle::container;

/// The cluster every task below runs in.
const CLUSTER: &str = "stoppedretention";

/// The family of the tasks that END: a container whose program runs and returns, so the task
/// it belongs to finishes the work it was placed to do and stops by itself.
const ENDING_FAMILY: &str = "retentionending";

/// That program: one command that returns successfully, which is a whole run.
const ENDING_PROGRAM: [&str; 3] = ["sh", "-c", "exit 0"];

/// The image those containers start from.
const ENDING_IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// The family of the task that STAYS UP: an image whose own command is a server in the
/// foreground, so the task it runs holds `RUNNING` for the whole suite.
const LIVE_FAMILY: &str = "retentionlive";

/// The image that server starts from.
const LIVE_IMAGE: &str = "public.ecr.aws/nginx/nginx:latest";

/// How many tasks one `RunTask` places: `RunTask$count` is "the number of instantiated tasks
/// to place ... up to 10 tasks per call".
const PER_CALL: usize = 10;

/// How many `RunTask` calls the fill makes. Its tasks, plus the two rows asserted below, carry
/// the stopped records past [`MAX_STOPPED_TASKS`] by more than those two rows hold between
/// them — so the ceiling reclaims the WHOLE of both rows, which is what makes the rule
/// observable rather than a boundary — while staying inside [`MAX_TASKS`], so nothing here is
/// placed into a map that is already full.
const FILL_CALLS: usize = MAX_STOPPED_TASKS.div_ceil(PER_CALL) + 1;

/// `Task$lastStatus` of a task that is up, and of one that has stopped.
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";

/// The `Failure$reason` `DescribeTasks` reports for an id this store holds no task for.
const MISSING: &str = "MISSING";

/// `StopTask$reason` every stop this suite asks for carries.
const STOP_REASON: &str = "making room";

/// How many ids one `DescribeTasks` reads: `DescribeTasksRequest$tasks` is "a list of up to
/// 100 task IDs or full ARN entries".
const DESCRIBE_IDS: usize = 100;

/// Register one revision of `family` whose single container starts from `image` and runs
/// `program` when the definition states one.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    image: &str,
    program: Option<&[&str]>,
    case: &str,
) {
    let mut definition = container("app", image);
    if let Some(program) = program {
        definition["command"] = json!(program);
    }
    ok(
        router,
        "RegisterTaskDefinition",
        json!({ "family": family, "containerDefinitions": [definition] }),
        case,
    )
    .await;
}

/// Place `count` tasks of `family` and answer their ARNs, asserting the placement was made:
/// the ceiling is never what refuses one, so a call that places fewer tasks than it asked for
/// is the failure this suite is about.
async fn run_tasks(
    router: &MultiServiceRouter,
    family: &str,
    count: usize,
    case: &str,
) -> Vec<String> {
    let body = ok(
        router,
        "RunTask",
        json!({ "cluster": CLUSTER, "taskDefinition": family, "count": count }),
        case,
    )
    .await;
    let placed: Vec<String> = list(&body, "tasks", case)
        .iter()
        .map(|task| string(task, "taskArn", case))
        .collect();
    assert_eq!(
        placed.len(),
        count,
        "case {case:?}: expected {count} task(s) placed, got {body}"
    );
    assert!(
        list(&body, "failures", case).is_empty(),
        "case {case:?}: expected no placement failure, got {body}"
    );
    placed
}

/// Place `count` tasks and have a CALLER stop them, answering their ARNs: `StopTask` records
/// the stop against the task itself and the clock takes it to `STOPPED` from there, so a
/// record stopped this way needs no program performed for it.
async fn run_and_stop(router: &MultiServiceRouter, count: usize, case: &str) -> Vec<String> {
    let placed = run_tasks(router, ENDING_FAMILY, count, case).await;
    for arn in &placed {
        ok(
            router,
            "StopTask",
            json!({ "cluster": CLUSTER, "task": arn, "reason": STOP_REASON }),
            case,
        )
        .await;
    }
    placed
}

/// `DescribeTasks` over `arns` — at most [`DESCRIBE_IDS`] ids, which is the batch the
/// operation accepts.
async fn describe(router: &MultiServiceRouter, arns: &[String], case: &str) -> Value {
    ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": arns }),
        case,
    )
    .await
}

/// The `lastStatus` `DescribeTasks` reports for `arn`, and `None` for an id the store no
/// longer holds a task for — which it reports as a `MISSING` failure.
async fn status_of(router: &MultiServiceRouter, arn: &str, case: &str) -> Option<String> {
    let body = describe(router, &[arn.to_string()], case).await;
    let reported = list(&body, "tasks", case)
        .into_iter()
        .next()
        .map(|task| string(&task, "lastStatus", case));
    if reported.is_none() {
        let failures = list(&body, "failures", case);
        let reasons: Vec<String> = failures
            .iter()
            .map(|failure| string(failure, "reason", case))
            .collect();
        assert_eq!(
            reasons,
            vec![MISSING.to_string()],
            "case {case:?}: a task this store no longer holds is reported missing, got {body}"
        );
    }
    reported
}

/// How many of `arns` this store still holds a task record for, read back through
/// `DescribeTasks` in the batches that operation accepts ([`DESCRIBE_IDS`]).
async fn held_records(router: &MultiServiceRouter, arns: &[String], case: &str) -> usize {
    let mut held = 0;
    for batch in arns.chunks(DESCRIBE_IDS) {
        held += list(&describe(router, batch, case).await, "tasks", case).len();
    }
    held
}

/// Wait for every record of `batch` to report the status `wanted`, and answer nothing: a task
/// reaches a status when the CLOCK takes it there, so a case that needs a batch to have got
/// there waits for the batch to say so.
async fn poll_batch_status(
    router: &MultiServiceRouter,
    batch: &[String],
    wanted: &str,
    case: &str,
) {
    poll_until(
        case,
        &format!("every task of the batch to report {wanted:?}"),
        || async { json!({ "tasks": list(&describe(router, batch, case).await, "tasks", case) }) },
        |reported| {
            let tasks = list(reported, "tasks", case);
            tasks.len() == batch.len()
                && tasks
                    .iter()
                    .all(|task| string(task, "lastStatus", case) == wanted)
        },
    )
    .await;
}

/// Wait for the WHOLE of `batch` to be reclaimed, and assert it record by record.
///
/// The whole batch is what is waited for, not the one record that happens to go first: the
/// ceiling reclaims as many of the oldest stops as there are records past it, and the fill's
/// stops arrive one batch after another, so a pass that finds the stopped records a few over
/// the ceiling reclaims only the few oldest — the rest of a batch goes as the later stops
/// arrive.
async fn assert_batch_reclaimed(
    router: &MultiServiceRouter,
    batch: &[String],
    row: &str,
    case: &str,
) {
    poll_until(
        case,
        &format!("the whole of {row} to be reclaimed"),
        || async { json!({ "tasks": list(&describe(router, batch, case).await, "tasks", case) }) },
        |reported| list(reported, "tasks", case).is_empty(),
    )
    .await;
    for arn in batch {
        assert!(
            status_of(router, arn, case).await.is_none(),
            "case {case:?}: expected the whole of {row} to be reclaimed, {arn} is still reported"
        );
    }
}

#[tokio::test(flavor = "current_thread")]
async fn the_task_maps_ceiling_falls_on_the_oldest_stopped_records_and_never_on_a_live_task() {
    let case = "the ceiling falls on the oldest stopped records";
    let router = service();
    cluster_with_capacity(&router, CLUSTER, case).await;
    register(
        &router,
        ENDING_FAMILY,
        ENDING_IMAGE,
        Some(&ENDING_PROGRAM),
        case,
    )
    .await;
    register(&router, LIVE_FAMILY, LIVE_IMAGE, None, case).await;

    // The task that is still wanted RUNNING throughout: its container's own command is a
    // server in the foreground, so nothing ends it.
    let live = run_tasks(&router, LIVE_FAMILY, 1, case)
        .await
        .into_iter()
        .next()
        .expect("one task was placed");

    // Row one: a batch a CALLER stops, which is the earliest stop in the store.
    let caller_stopped = run_and_stop(&router, PER_CALL, case).await;
    poll_batch_status(&router, &caller_stopped, STOPPED, case).await;

    // Row two: a batch that ends the work it was placed to do on its own, waited out here so
    // that its stops are IN the store — and so that the records below, every one of which
    // stops later, are younger than it however long this machine took over its programs.
    let ended = run_tasks(&router, ENDING_FAMILY, PER_CALL, case).await;
    poll_batch_status(&router, &ended, STOPPED, case).await;

    // And the fill that carries the stopped records past the ceiling. Every call is asserted
    // to have placed what it asked for, so a ceiling that refused one would fail here rather
    // than later.
    let mut filled: Vec<Vec<String>> = Vec::new();
    for _ in 0..FILL_CALLS {
        filled.push(run_and_stop(&router, PER_CALL, case).await);
    }
    let rows = caller_stopped.len() + ended.len();
    let held = rows + filled.len() * PER_CALL + 1;
    assert!(
        held <= MAX_TASKS,
        "case {case:?}: this suite places {held} tasks, which must fit inside the {MAX_TASKS} \
         the store holds"
    );
    assert!(
        held > MAX_STOPPED_TASKS + rows,
        "case {case:?}: this suite places {held} tasks, which must carry the stopped records \
         past the {MAX_STOPPED_TASKS} the store keeps by more than the {rows} records the two \
         rows hold"
    );

    // Both rows are reclaimed once the stopped records pass what the store keeps, oldest stop
    // first — the row a caller stopped went first, so it goes first — and a stopped record is
    // a stopped record however it got there, which is what the two rows differ along.
    for (row, batch) in [
        ("the batch the caller stopped", &caller_stopped),
        ("the batch that ended its own work", &ended),
    ] {
        assert_batch_reclaimed(&router, batch, row, case).await;
    }

    // The stops the store still REPORTS are the most recent ones: the last batch stopped is
    // the last to reach `STOPPED`, so it is kept.
    let newest = filled.last().cloned().expect("a filled batch");
    poll_batch_status(&router, &newest, STOPPED, case).await;
    for arn in &newest {
        assert!(
            status_of(&router, arn, case).await.is_some(),
            "case {case:?}: expected the most recent stops to still be reported, {arn} is not"
        );
    }

    // And what the store is left holding is the ceiling itself, counted over every task this
    // case placed: [`MAX_STOPPED_TASKS`] stopped records beside the task that is still
    // running, so the reclamation took every record past the ceiling and not one record more.
    let mut placed: Vec<String> = vec![live.clone()];
    placed.extend(caller_stopped.iter().cloned());
    placed.extend(ended.iter().cloned());
    placed.extend(filled.iter().flatten().cloned());
    let kept = MAX_STOPPED_TASKS + 1;
    poll_until(
        case,
        &format!(
            "the store to be left holding {MAX_STOPPED_TASKS} stopped records beside the task \
             that is still running"
        ),
        || async { json!({ "held": held_records(&router, &placed, case).await }) },
        |reported| reported["held"] == json!(kept),
    )
    .await;

    // The LIVE task is kept whatever the map holds: what a caller asked to run is not this
    // emulator's to drop.
    assert_eq!(
        status_of(&router, &live, case).await.as_deref(),
        Some(RUNNING),
        "case {case:?}: expected the task that is still wanted running to be kept and running"
    );

    // And the store still PLACES: the ceiling fell on records nobody is owed, so the work a
    // caller asks for afterwards is served.
    let after = run_tasks(&router, ENDING_FAMILY, PER_CALL, case).await;
    let reported = describe(&router, &after, case).await;
    assert_eq!(
        list(&reported, "tasks", case).len(),
        PER_CALL,
        "case {case:?}: expected the tasks placed after the reclamation to be held, got \
         {reported}"
    );
}
