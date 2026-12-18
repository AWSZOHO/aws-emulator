// SPDX-License-Identifier: CC0-1.0

//! A queue target's occurrence reaches a consumer whose ONLY call is a LONG-POLLING
//! `ReceiveMessage` on the target queue: end to end over the wire through the real
//! `MultiServiceRouter`, with Amazon SQS and IAM mounted beside EventBridge Scheduler on
//! ONE engine, so the delivery is judged exactly where such a client observes it.
//!
//! RULE: at the occurrence its `ScheduleExpression` names — and never before that instant —
//! an `ENABLED` schedule whose `Target.Arn` names a STANDARD queue acts as `Target.RoleArn`
//! and issues `sqs:SendMessage` to that queue with `MessageBody` equal to `Target.Input`,
//! so a consumer that does nothing but wait on that queue is handed the payload by the poll
//! it is already waiting in. `SqsParameters` is "the templated target type for the Amazon
//! SQS `SendMessage` API operation. Contains the message group ID to use when the target is
//! a FIFO queue" (`smithy_query(query="shape",
//! shape="com.amazonaws.scheduler#SqsParameters")`), so a standard queue's target needs no
//! block at all, and one carrying a block that states no group states the same thing.
//!
//! What this suite adds to the invocation suites beside it (`tests/all/schedule_invocation.rs`,
//! `tests/all/name_reuse_after_a_refusal.rs`), which watch their target with ordinary
//! short-poll reads, is the consumer AWS's own `ReceiveMessage` documentation describes: one
//! that asks for a wait ("the duration (in seconds) for which the call waits for a message to
//! arrive in the queue before returning"), so the occurrence falls due while that call is
//! already in flight and has to be reached by it rather than by a later one. That is the whole
//! shape of a client of a time-based service: it writes a schedule, calls this service no more,
//! and waits on the target.
//!
//! The rows span the class rather than one case: they differ along the FORM of the payload the
//! schedule hands its target (plain text, well-formed JSON, the one character `Input`'s own
//! `@length` minimum admits, and text outside ASCII), along how far ahead the one occurrence is
//! stated, and along whether the target carries no `SqsParameters` at all or a block stating no
//! message group.
//!
//! Nothing here waits for a fixed span: each row waits inside the long poll it is asserting
//! about, looking again until a generous deadline, and the never-before-the-instant half is
//! asserted only of a poll that both began AND ended before the instant — so a host slow
//! enough to reach the instant mid-poll is not asserted against.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};

use crate::schedule_invocation::{
    at_expression_body, emulator, given_execution_role_trusted_under, given_queue, scheduler,
    seconds_from_now, sqs, POLL_INTERVAL,
};
use crate::wire_harness::account_id;

/// The group a write that names none lands in, which is where every row's schedule lives.
const BUILT_IN_GROUP: &str = "default";

/// The IAM action a queue target's occurrence is authorized by: `SendMessage` is the API an
/// Amazon SQS queue is invoked by, and the only grant each row's execution role holds.
const SEND_MESSAGE_ACTION: &str = "sqs:SendMessage";

/// The condition key naming the ACCOUNT the schedule an assume is made for belongs to — the
/// confused-deputy guard AWS documents for an execution role's trust policy. Which conditions
/// grant that assume is the table in `tests/all/execution_role_trust_conditions.rs`; here it is
/// part of the wiring a client writes.
const SOURCE_ACCOUNT_KEY: &str = "aws:SourceAccount";

/// The wait each `ReceiveMessage` asks for, in seconds: long enough that an occurrence falls
/// due inside a call already in flight, short enough that a poll which found nothing looks
/// again while the row's deadline is still generous. Well inside "valid values: 0 to 20"
/// (`ReceiveMessageRequest$WaitTimeSeconds`).
const WAIT_TIME_SECONDS: i64 = 2;

/// How long a row keeps waiting on its queue for the occurrence: room for the invocation
/// clock's tick and the in-process call on a host running every suite at once, not a latency
/// expectation.
const PATIENCE: Duration = Duration::from_secs(90);

/// How long a row keeps waiting AFTER the delivery, so a second message this emulator would
/// have sent for a one-time schedule has had its chance to show. Nothing is asserted about how
/// long anything took.
const QUIET_WINDOW: Duration = Duration::from_secs(3);

/// One row: the schedule written, and what the waiting consumer has to be handed.
struct Row {
    case: &'static str,
    /// The schedule's `Name`, which with the built-in group identifies it.
    name: &'static str,
    /// `Target.Input`, which is what the delivered message's body has to be.
    input: &'static str,
    /// How far ahead of its own write the row states its one occurrence, in seconds: enough
    /// room for that write, so the instant is still ahead when the consumer starts waiting.
    occurrence_in: u64,
    /// Whether the target carries an `SqsParameters` block stating NO message group — which
    /// for a standard queue says what carrying no block at all says.
    empty_parameters: bool,
}

const ROWS: &[Row] = &[
    Row {
        // The plainest shape: a standard queue, no templated parameters, text payload.
        case: "a text payload with no SqsParameters",
        name: "long-poll-text",
        input: "scheduled-one-time-run",
        occurrence_in: 5,
        empty_parameters: false,
    },
    Row {
        case: "a JSON payload under a block stating no message group",
        name: "long-poll-json",
        input: "{\"order\":\"roll-up\",\"count\":3}",
        occurrence_in: 6,
        empty_parameters: true,
    },
    Row {
        // `Input`'s own `@length` minimum is 1 (`smithy_query(query="operation",
        // operation="CreateSchedule")`), so one character is as little as a schedule may hand
        // its target.
        case: "the shortest payload Input admits",
        name: "long-poll-minimum",
        input: "x",
        occurrence_in: 5,
        empty_parameters: false,
    },
    Row {
        // "The text ... passed to the target" is text, not ASCII: a multibyte payload travels
        // as itself.
        case: "a payload outside ASCII",
        name: "long-poll-multibyte",
        input: "дневная сводка \u{2014} 3 \u{1f4c5}",
        occurrence_in: 5,
        empty_parameters: false,
    },
];

/// The `Target` a row states: the queue, the role, the payload — and, for a row that states
/// one, the block that names no message group.
fn target(row: &Row, queue_arn: &str, role_arn: &str) -> Value {
    let mut target = json!({ "Arn": queue_arn, "RoleArn": role_arn, "Input": row.input });
    if row.empty_parameters {
        target["SqsParameters"] = json!({});
    }
    target
}

/// What the waiting consumer holds after ONE long-polling `ReceiveMessage`: the bodies the
/// queue handed over, left on the queue so a later look still sees them.
///
/// `WaitTimeSeconds` is what makes this the consumer the rule is about: the call waits for the
/// arrival rather than reporting the queue's contents at the instant it was made.
async fn long_polled_bodies(
    router: &::smithy_server_runtime::MultiServiceRouter,
    case: &str,
    url: &str,
) -> Vec<String> {
    let (status, received) = sqs(
        router,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": WAIT_TIME_SECONDS,
            "VisibilityTimeout": 0,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ReceiveMessage answered {status} {received}"
    );
    received["Messages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|message| message["Body"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Every row: the occurrence of a one-time schedule pointed at a standard queue is handed to
/// the consumer waiting on that queue, carrying the schedule's own `Input`, and never before
/// the instant the expression named.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_waiting_consumer_is_handed_the_occurrence_of_a_queue_target() {
    let emulator = emulator();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (url, queue_arn) =
            given_queue(&emulator, case, &format!("long-poll-target-{index}")).await;
        let role = given_execution_role_trusted_under(
            &emulator,
            case,
            &format!("long-poll-role-{index}"),
            &[(SEND_MESSAGE_ACTION, queue_arn.as_str())],
            Some(json!({ "StringEquals": { SOURCE_ACCOUNT_KEY: account_id() } })),
        )
        .await;

        let at = seconds_from_now(row.occurrence_in);
        let (status, created) = scheduler(
            &emulator,
            "POST",
            &format!("/schedules/{}", row.name),
            Some(json!({
                "ScheduleExpression": format!("at({})", at_expression_body(at)),
                "ScheduleExpressionTimezone": "UTC",
                "FlexibleTimeWindow": { "Mode": "OFF" },
                "State": "ENABLED",
                "Target": target(row, &queue_arn, &role),
            })),
        )
        .await;
        // The schedule a client gets a 200 for is the one identified by the group it landed
        // in and the name it asked for, which is computed here rather than read out of the
        // answer being checked.
        let arn = format!(
            "arn:aws:scheduler:{}:{}:schedule/{BUILT_IN_GROUP}/{}",
            crate::schedule_invocation::REGION,
            account_id(),
            row.name
        );
        assert_eq!(
            (status, created["ScheduleArn"].as_str()),
            (200, Some(arn.as_str())),
            "case {case:?}: expected CreateSchedule to store {arn:?}, got {status} {created}"
        );

        // From here the consumer calls Amazon SQS and nothing else: it waits on the queue the
        // target names until the occurrence is handed to it.
        let deadline = Instant::now() + PATIENCE;
        let mut held: Vec<String> = Vec::new();
        while held.is_empty() && Instant::now() < deadline {
            let began = SystemTime::now();
            let polled = long_polled_bodies(&emulator, case, &url).await;
            // A poll that both BEGAN and ENDED before the instant the expression named has
            // nothing to be handed: an invocation made before that instant would itself be
            // the defect. A poll the instant fell inside is the one the delivery is expected
            // in, so it is asserted below rather than here.
            if SystemTime::now() < at && began < at {
                assert!(
                    polled.is_empty(),
                    "case {case:?}: expected nothing before the occurrence at {at:?}, got \
                     {polled:?}"
                );
            }
            held = polled;
        }
        assert!(
            !held.is_empty() && held.iter().all(|body| body == row.input),
            "case {case:?}: expected the waiting consumer handed the schedule's own Input {:?}, \
             got {held:?}",
            row.input
        );

        // The series names one occurrence, so no OTHER body follows it, however long the
        // consumer keeps waiting.
        let quiet_until = Instant::now() + QUIET_WINDOW;
        while Instant::now() < quiet_until {
            let polled = long_polled_bodies(&emulator, case, &url).await;
            assert!(
                polled.iter().all(|body| body == row.input),
                "case {case:?}: expected no body but the schedule's own Input {:?}, got {polled:?}",
                row.input
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}
