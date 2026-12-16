// SPDX-License-Identifier: CC0-1.0

//! An occurrence the CLOCK owes reaches the queue a consumer is watching whatever state this
//! store's own invocation clock is in.
//!
//! RULE: a schedule in `State=ENABLED` "invokes the target" at each occurrence its
//! `ScheduleExpression` names, which falls due whether or not anybody asks — so what this
//! store's clock has already made due is performed by whoever SERVES the consumer waiting for
//! it. A client that reacts to a schedule through its target queue calls Amazon SQS and nothing
//! else, so the occurrence is handed to that queue on the consumer's OWN read, with no further
//! EventBridge Scheduler call and whether or not this store's background clock is alive to
//! perform it — and never before the instant the schedule's expression names.
//!
//! The hand-over is recorded in the register a read of a queue asks before it decides what
//! there is to deliver (`service_common::due_queue_deliveries`), and the single invocation
//! clock's claim is taken over by a task of this suite's own that invokes nothing, so a store
//! with no clock running still reaches what its clock owes.
//!
//! The rows differ along THAT state — the clock free to perform the occurrence, and the claim
//! held by a task that performs none — and along the queue the target names (a standard queue
//! whose target states no `SqsParameters`, and a FIFO queue whose target states the message
//! group its send travels under), because the hand-over must reach every shape the clock
//! reaches. WHAT a queue target's parameters have to state, and the whole twin shape a client
//! writes, is [`crate::queue_target_message_group`]; the occurrences an expression names is
//! [`crate::schedule_invocation`]. Neither reaches the clock's own state, which is what only
//! this suite drives.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_scheduler_awschronosservice as scheduler_service;

use crate::queue_target_message_group::given_target_queue;
use crate::schedule_invocation::{
    at_expression_body, emulator_on, given_execution_role, given_schedule, seconds_from_now, sqs,
    POLL_INTERVAL,
};

/// How many seconds ahead each row states its one occurrence: far enough that the row's own
/// writes are made while the instant is still ahead, so what arrives below is the occurrence
/// and not the write.
const OCCURRENCE_IN: u64 = 4;

/// How long a row keeps reading the target queue for the delivery it expects. The occurrence is
/// [`OCCURRENCE_IN`] seconds ahead; the rest is generous room for a loaded host, and the read
/// ends as soon as the message is there.
const PATIENCE: Duration = Duration::from_secs(90);

/// How long each read of the target queue is held open, the way a consumer waiting for a
/// delivery reads one.
const LONG_POLL_SECONDS: u64 = 1;

/// `MessageGroupId` as Amazon SQS's own `ReceiveMessage` reports it: the message system
/// attribute a FIFO send records on the message.
const MESSAGE_GROUP_ID_ATTRIBUTE: &str = "MessageGroupId";

/// The message group the FIFO row's target states.
const MESSAGE_GROUP: &str = "tenant-a";

/// The state this store's single invocation clock is in when the schedule is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clock {
    /// Nothing holds the claim: the write starts a clock of its own.
    Free,
    /// The claim is held by a task that is still running and performs no occurrence, so the
    /// write can start no clock beside it: only the consumer's own read can reach what this
    /// store's clock owes.
    HeldByATaskInvokingNothing,
}

/// One row: the state of the clock, and the queue its schedule's target names.
struct Row {
    case: &'static str,
    clock: Clock,
    /// The queue's name — a name ending in `.fifo` is created as a FIFO queue with
    /// content-based deduplication.
    queue: &'static str,
    /// The message group the target states, for the FIFO queue that requires one.
    message_group: Option<&'static str>,
    /// The role, group and schedule names the row writes under.
    names: &'static str,
    /// The `Target.Input` the occurrence must hand the queue verbatim.
    input: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a standard queue target, the clock free to invoke it",
        clock: Clock::Free,
        queue: "owed-free-target",
        message_group: None,
        names: "owed-free",
        input: "{\"job\":\"free\"}",
    },
    Row {
        case: "a standard queue target, the claim held by a task that invokes nothing",
        clock: Clock::HeldByATaskInvokingNothing,
        queue: "owed-held-target",
        message_group: None,
        names: "owed-held",
        input: "{\"job\":\"held\"}",
    },
    Row {
        case: "a FIFO queue target, the claim held by a task that invokes nothing",
        clock: Clock::HeldByATaskInvokingNothing,
        queue: "owed-held-target.fifo",
        message_group: Some(MESSAGE_GROUP),
        names: "owed-held-fifo",
        input: "{\"order\":\"held\"}",
    },
];

/// Put this store's single invocation clock in the state `clock` names, by taking its claim
/// with a task of this suite's own.
///
/// Taking the claim is what makes the row's state observable: while this handle holds it, the
/// service's own doors can start no clock beside it, so a row with
/// [`Clock::HeldByATaskInvokingNothing`] has nothing but the consumer's read to reach what the
/// clock owes. Nothing of the store's data is touched, and the claim is taken before anything
/// is written, when no clock of this store's own is running.
fn given_clock(engine: &Arc<engine::InMemoryEngine>, case: &str, clock: Clock) {
    if clock == Clock::Free {
        return;
    }
    let state = scheduler_service::state::service_state(&**engine)
        .expect("the EventBridge Scheduler store is mounted on this engine");
    // A task that never completes and invokes nothing: the claim stays held by a live clock
    // for as long as the row runs.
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

/// Read the queue at `url` the way a consumer waiting for a delivery reads one, leaving what it
/// reports on the queue.
///
/// Nothing in this read calls EventBridge Scheduler, which is the point: a client that watches
/// a schedule through its target makes no further call to the service that performs it.
async fn read(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let (status, received) = sqs(
        router,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "VisibilityTimeout": 0,
            "WaitTimeSeconds": LONG_POLL_SECONDS,
            "MessageSystemAttributeNames": ["All"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ReceiveMessage answered {status} {received}"
    );
    received["Messages"].as_array().cloned().unwrap_or_default()
}

/// The messages the queue at `url` holds once it holds one, or whatever it holds once
/// [`PATIENCE`] has run out: the wait is for the CONDITION and ends as soon as the delivery is
/// there.
async fn delivered(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let held = read(router, case, url).await;
        if !held.is_empty() || Instant::now() >= deadline {
            return held;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the occurrence reaches the target queue on the consumer's own read, with no further
/// EventBridge Scheduler call, whatever state this store's invocation clock is in — carrying
/// the schedule's own `Input` and the message group its target states.
async fn the_occurrence_reaches_the_consumer(row: &Row) {
    let case = row.case;
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let emulator = emulator_on(&engine);
    let (url, queue_arn) = given_target_queue(&emulator, case, row.queue).await;
    let role = given_execution_role(&emulator, case, row.names, &queue_arn).await;
    given_clock(&engine, case, row.clock);

    let at = seconds_from_now(OCCURRENCE_IN);
    let mut target = json!({ "Arn": queue_arn, "RoleArn": role, "Input": row.input });
    if let Some(group) = row.message_group {
        target["SqsParameters"] = json!({ "MessageGroupId": group });
    }
    given_schedule(
        &emulator,
        case,
        row.names,
        json!({
            "ScheduleExpression": format!("at({})", at_expression_body(at)),
            "ScheduleExpressionTimezone": "UTC",
            "FlexibleTimeWindow": { "Mode": "OFF" },
            "ActionAfterCompletion": "NONE",
            "State": "ENABLED",
            "Target": target,
        }),
    )
    .await;

    // Nothing is handed over before the instant the expression names, so what arrives below is
    // the occurrence and not the write. Read only while that instant is still ahead of the
    // whole read — a long poll re-asks for what is due while it waits — so a host slow enough
    // to reach the instant first is not asserted against.
    if SystemTime::now() + Duration::from_secs(LONG_POLL_SECONDS) < at {
        let early = read(&emulator, case, &url).await;
        assert!(
            early.is_empty(),
            "case {case:?}: expected nothing on the queue before the occurrence, got {early:?}"
        );
    }

    // From here the consumer calls Amazon SQS and nothing else.
    let held = delivered(&emulator, case, &url).await;
    let message = held
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: nothing reached the queue at {url}"));
    assert_eq!(
        message["Body"].as_str(),
        Some(row.input),
        "case {case:?}: expected the schedule's own Input {:?}, got {message}",
        row.input
    );
    assert_eq!(
        message["Attributes"]
            .get(MESSAGE_GROUP_ID_ATTRIBUTE)
            .and_then(Value::as_str),
        row.message_group,
        "case {case:?}: expected the message group {:?}, got {message}",
        row.message_group
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_standard_queue_target_is_reached_with_the_clock_free() {
    the_occurrence_reaches_the_consumer(&ROWS[0]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_standard_queue_target_is_reached_with_no_clock_invoking() {
    the_occurrence_reaches_the_consumer(&ROWS[1]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_fifo_queue_target_is_reached_with_no_clock_invoking() {
    the_occurrence_reaches_the_consumer(&ROWS[2]).await;
}
