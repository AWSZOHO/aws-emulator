// SPDX-License-Identifier: CC0-1.0

//! An occurrence nothing looked at until AFTER its instant is still performed: end to end
//! over the wire through the real `MultiServiceRouter`, with Amazon SQS and IAM mounted
//! beside EventBridge Scheduler on ONE engine.
//!
//! RULE: an occurrence is owed to the CLOCK rather than to a call — a schedule in
//! `State=ENABLED` "invokes the target" at each instant its `ScheduleExpression` names,
//! which falls due whether or not anybody asks — so the first pass that looks at a
//! schedule opens its series at the WRITE that stated it and performs every occurrence
//! that write had already made due, late, rather than discarding one for having been
//! noticed after its instant. Nothing is ever performed early, so the two ends of that are
//! not symmetric: a consumer reading before the instant is handed nothing
//! (`tests/all/queue_target_long_poll_consumer.rs`,
//! `tests/all/owed_occurrences_reach_a_watching_consumer.rs`), and one whose first read
//! comes after it is handed the occurrence the clock owed.
//!
//! What this suite adds to the invocation suites beside it is the GAP: no call of any kind
//! is made between the write and the instant, and this store's single invocation clock is
//! held by a task of this suite's own that invokes nothing — so the consumer's own read is
//! the first thing to look at the schedule at all, and it looks after the instant has
//! passed. That is the client AWS's own documentation describes for a time-based service:
//! it writes a schedule, calls the service no more, and comes back to the target later.
//!
//! The rows span the class rather than one case: they differ along the FORM of the
//! expression (a one-time instant and a rate series, whose first occurrence is the write
//! itself), along how far the occurrence falls from the write, along how long after the
//! instant the first read comes, and along the form of the payload.
//!
//! Nothing here waits for a fixed span: the wait before the first read is a poll of the
//! clock for the instant the row's own expression named, and the read that follows it
//! looks again until a generous deadline.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::json;

use service_com_amazonaws_scheduler_awschronosservice as scheduler_service;

use crate::schedule_invocation::{
    at_expression_body, bodies_once, emulator_on, given_execution_role, given_queue,
    given_schedule, seconds_from_now, POLL_INTERVAL,
};

/// How long a row keeps reading the target queue for the occurrence: room for the
/// in-process calls one invocation makes on a host running every suite at once, not a
/// latency expectation.
const PATIENCE: Duration = Duration::from_secs(90);

/// One row: the series the schedule states and when its consumer first looks.
struct Row {
    case: &'static str,
    /// The queue, role and schedule names the row writes under.
    names: &'static str,
    /// The `ScheduleExpression`, built from the instant `occurrence_in` seconds ahead for
    /// a one-time row and stated outright for a series.
    expression: Option<&'static str>,
    /// How far ahead of the write the one-time row states its instant, in seconds: enough
    /// room that the write lands while the instant is still ahead however slow the host is
    /// — an instant already behind the write names no occurrence at all, so a tight margin
    /// would make the row's subject the host's speed. `seconds_from_now` truncates to the
    /// whole second, so the effective lead is one second less than this.
    occurrence_in: u64,
    /// How long after the instant the consumer's FIRST read comes, in seconds.
    first_read_after: u64,
    /// `Target.Input`, which is what the delivered message's body has to be.
    input: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a one-time instant, first read the moment it passes",
        names: "late-text",
        expression: None,
        occurrence_in: 5,
        first_read_after: 0,
        input: "scheduled-while-nobody-looked",
    },
    Row {
        case: "a one-time instant further ahead, first read seconds past it",
        names: "late-json",
        expression: None,
        occurrence_in: 7,
        first_read_after: 2,
        input: "{\"order\":\"roll-up\",\"count\":3}",
    },
    Row {
        // A rate expression states an interval and no instant of its own, so its series
        // opens — and its first occurrence falls — at the write itself.
        case: "a rate series whose first occurrence is the write itself",
        names: "late-rate",
        expression: Some("rate(1 minute)"),
        occurrence_in: 0,
        first_read_after: 2,
        input: "x",
    },
];

/// Put this store's single invocation clock in the one state that makes the rule
/// observable: its claim held by a task that invokes nothing.
///
/// While this handle holds the claim the service's own doors can start no clock beside it,
/// so nothing looks at the schedule between the write and the consumer's own read. Nothing
/// of the store's data is touched, and the claim is taken before anything is written, when
/// no clock of this store's own is running.
fn given_a_clock_that_invokes_nothing(engine: &Arc<engine::InMemoryEngine>, case: &str) {
    let state = scheduler_service::state::service_state(&**engine)
        .expect("the EventBridge Scheduler store is mounted on this engine");
    // A task that never completes: the claim stays held by a live clock for as long as
    // the row runs.
    let handle = tokio::spawn(::std::future::pending::<()>());
    let generation = state
        .lock()
        .invocations
        .claim(SystemTime::now())
        .unwrap_or_else(|| panic!("case {case:?}: a store with no clock running must admit one"));
    assert!(
        generation > 0,
        "case {case:?}: expected a claim generation, got {generation}"
    );
    state.lock().invocations.set_running(handle);
}

/// Wait for the CONDITION this row's first read comes after: the instant its expression
/// named, and the span past it the row states. Nothing is asserted about how long
/// anything took, and no call is made while it waits.
async fn once_the_instant_has_passed(at: SystemTime, after: Duration) {
    loop {
        let now = SystemTime::now();
        if now.duration_since(at).is_ok_and(|past| past >= after) {
            return;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the occurrence the write had already made due is handed to the consumer whose
/// first read of the target queue comes after the instant, carrying the schedule's own
/// `Input`.
async fn the_late_noticed_occurrence_is_performed(row: &Row) {
    let case = row.case;
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let emulator = emulator_on(&engine);
    let (url, queue_arn) = given_queue(&emulator, case, &format!("{}-target", row.names)).await;
    let role = given_execution_role(&emulator, case, row.names, &queue_arn).await;
    given_a_clock_that_invokes_nothing(&engine, case);

    // The instant the occurrence is owed at: the row's own for a one-time schedule, and
    // the write itself for a series that states an interval and no instant.
    let at = seconds_from_now(row.occurrence_in);
    let expression = row
        .expression
        .map_or_else(|| format!("at({})", at_expression_body(at)), ToString::to_string);
    given_schedule(
        &emulator,
        case,
        row.names,
        json!({
            "ScheduleExpression": expression,
            "ScheduleExpressionTimezone": "UTC",
            "FlexibleTimeWindow": { "Mode": "OFF" },
            "State": "ENABLED",
            "Target": {
                "Arn": queue_arn,
                "RoleArn": role,
                "Input": row.input,
            },
        }),
    )
    .await;

    // From here the consumer calls Amazon SQS and nothing else — and it makes its first
    // call only once the instant the expression named is behind it, so the occurrence
    // fell due with nothing at all looking at the schedule.
    once_the_instant_has_passed(at, Duration::from_secs(row.first_read_after)).await;
    // The shared reader this crate's suites watch a target queue with: it looks again
    // until the queue holds a message or the generous deadline passes, and leaves what it
    // reports on the queue.
    let held = bodies_once(&emulator, &url, 1, PATIENCE).await;
    assert!(
        !held.is_empty() && held.iter().all(|body| body == row.input),
        "case {case:?}: expected the consumer handed the schedule's own Input {:?} for the \
         occurrence it never looked at in time, got {held:?}",
        row.input
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_one_time_occurrence_is_performed_on_the_first_read_past_its_instant() {
    the_late_noticed_occurrence_is_performed(&ROWS[0]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_one_time_occurrence_is_performed_seconds_past_its_instant() {
    the_late_noticed_occurrence_is_performed(&ROWS[1]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rate_series_opens_at_the_write_even_when_nothing_looked() {
    the_late_noticed_occurrence_is_performed(&ROWS[2]).await;
}
