// SPDX-License-Identifier: CC0-1.0

//! A schedule NAME a refused write asked for is left completely free: end to end over the
//! wire through the real `MultiServiceRouter`, with Amazon SQS and IAM mounted beside
//! EventBridge Scheduler on ONE engine — so the occurrence is asserted where a client
//! observes it, in the message the target queue holds.
//!
//! RULE: a write the service refuses persists NOTHING about the schedule it named — not the
//! record, not a reservation of its name, and not an entry on the invocation clock — so a
//! later accepted write of that same name is stored, read back and INVOKED exactly as one
//! whose name no request had ever used. Which is to say the recovery pattern every refusal
//! invites (correct the request, re-send it under the same `Name`) yields a schedule that
//! really runs. For the kind of target this suite points at, running it means the one API a
//! queue is invoked by: at the occurrence its `at(...)` expression names, EventBridge
//! Scheduler acts as `Target.RoleArn` and issues `sqs:SendMessage` to `Target.Arn` with
//! `MessageBody` equal to `Target.Input` verbatim — a standard queue needing no
//! `SqsParameters`, which is "the templated target type for the Amazon SQS `SendMessage` API
//! operation. Contains the message group ID to use when the target is a FIFO queue"
//! (`smithy_query(query="shape", shape="com.amazonaws.scheduler#SqsParameters")`).
//!
//! The rows span the class rather than one recorded case: they differ along WHAT refused the
//! first write (a required target member the request leaves null, a templated parameter that
//! means nothing for the queue it was stated for, and an execution role this account holds
//! none of — one refusal from the request walk, one from this service's own cross-member
//! rules and one from resolving a reference against IAM), along the GROUP the name is reused
//! in (the built-in group and a created one), along the FORM of the payload the accepted
//! schedule hands its target (plain text, well-formed JSON, and a payload of the one
//! character `Input`'s own `@length` minimum admits) and along the name itself.
//!
//! Nothing here waits for a fixed span: every wait watches for the CONDITION it expects
//! until a generous deadline, and the check that no SECOND message follows keeps looking for
//! as long as a delivery this emulator would have made needs.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_scheduler_awschronosservice::state::EXECUTION_ROLE_REFUSAL;
use smithy_server_runtime::MultiServiceRouter;

use crate::schedule_invocation::{
    at_expression_body, bodies, bodies_once, emulator, given_execution_role_trusted_under,
    given_queue, scheduler, seconds_from_now, POLL_INTERVAL, REGION,
};
use crate::wire_harness::{account_id, envelope, error_code, error_message};

/// The error code every write of this service declares for an input it does not admit
/// (`smithy_query(query="operation", operation="CreateSchedule")`: `ValidationException`,
/// `@httpError 400`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The error code a read of a schedule that does not exist answers
/// (`smithy_query(query="operation", operation="GetSchedule")`: `ResourceNotFoundException`,
/// `@httpError 404`).
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// The group a write that names none lands in.
const BUILT_IN_GROUP: &str = "default";

/// A group this suite creates, so a name is reused in a created group as well as in the
/// built-in one.
const CREATED_GROUP: &str = "reuse-tenant";

/// How far ahead of its own create each row states its one occurrence: enough room for the
/// refused legs and the accepted write that follow it, so the instant is still ahead of the
/// clock when the schedule is stored.
const OCCURRENCE_IN: u64 = 8;

/// How long the wait for a delivery watches for it: room for the invocation clock's ticks
/// and the in-process call on a host running every suite at once, not a latency expectation.
const PATIENCE: Duration = Duration::from_secs(90);

/// How long the check that nothing ELSE arrives keeps looking, so a second delivery this
/// emulator would have made has had its chance. Nothing is asserted about how long anything
/// took.
const QUIET_WINDOW: Duration = Duration::from_secs(5);

/// A role name no `CreateRole` of this suite ever used, so the write naming it is refused
/// for a role this account holds none of.
const UNHELD_ROLE_NAME: &str = "reuse-no-such-role";

/// The IAM action a queue target's occurrence is authorized by: `SendMessage` is the API an
/// Amazon SQS queue is invoked by, which is the grant AWS documents for an execution role of
/// a schedule with such a target.
const SEND_MESSAGE_ACTION: &str = "sqs:SendMessage";

/// The condition key naming the ACCOUNT the resource an assume is made on behalf of belongs
/// to — the coarser half of the confused-deputy guard AWS documents for an execution role's
/// trust policy.
const SOURCE_ACCOUNT_KEY: &str = "aws:SourceAccount";

/// WHAT the first write of a row's name states wrongly — one refusal from each layer that
/// can refuse a `CreateSchedule`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refused {
    /// A target carrying `RoleArn` and `Input` and no `Arn` at all: `Target$Arn` is
    /// `@required`, so the request walk refuses it before any handler runs.
    NoTargetArn,
    /// A standard queue's target stating a FIFO message group, which that queue's own
    /// `SendMessage` has nothing to do with: this service's own cross-member rule.
    MessageGroupOnAStandardQueue,
    /// An execution role this account holds none of, which is refused by resolving the
    /// reference against IAM.
    UnresolvableRole,
}

/// One row: what refused the first write of its name, where the name is reused, and what the
/// accepted schedule hands its target.
struct Row {
    case: &'static str,
    /// The schedule name BOTH writes of the row use.
    name: &'static str,
    refused: Refused,
    /// The group the row's writes name, `None` for a write that names none at all.
    group: Option<&'static str>,
    /// `Target.Input`, which is what the delivered message's body has to be.
    input: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        // The recorded shape: a target with no Arn, corrected and re-sent under the same
        // name, in the group a write that names none lands in, handing over plain text.
        case: "a target stating no Arn, reused in the built-in group with a text payload",
        name: "reused-after-a-null-target-arn",
        refused: Refused::NoTargetArn,
        group: None,
        input: "scheduled-one-time-run",
    },
    Row {
        case: "a message group on a standard queue, reused in a created group with JSON",
        name: "reused-after-a-message-group",
        refused: Refused::MessageGroupOnAStandardQueue,
        group: Some(CREATED_GROUP),
        input: "{\"order\":\"roll-up\",\"count\":3}",
    },
    Row {
        case: "an unresolvable execution role, reused in the built-in group with JSON",
        name: "reused.after_an-unresolvable-role",
        refused: Refused::UnresolvableRole,
        group: Some(BUILT_IN_GROUP),
        input: "{\"job\":\"nightly\"}",
    },
    Row {
        case: "a target stating no Arn, reused in a created group with the shortest payload",
        name: "r",
        refused: Refused::NoTargetArn,
        group: Some(CREATED_GROUP),
        // `Input`'s own `@length` minimum is 1 (`smithy_query(query="operation",
        // operation="CreateSchedule")`), so one character is as little as a schedule may
        // hand its target.
        input: "x",
    },
];

/// The group a row's schedule really lives in: the one it names, or the built-in group a
/// write naming none lands in.
fn group_of(row: &Row) -> &str {
    row.group.unwrap_or(BUILT_IN_GROUP)
}

/// The ARN a schedule of `name` in `group` is identified by — the total function of the
/// partition, the service, the Region, the account, the group and the name that a schedule
/// ARN is — written out here so the expectation is computed rather than read back out of the
/// answer being checked.
fn schedule_arn(group: &str, name: &str) -> String {
    format!(
        "arn:aws:scheduler:{REGION}:{}:schedule/{group}/{name}",
        account_id()
    )
}

/// The sentence the request walk states for a `@required` member the request leaves null:
/// the envelope this service states every constraint clause in, over the member's own path.
fn member_must_not_be_null(path: &str) -> String {
    envelope(&[format!(
        "Value null at '{path}' failed to satisfy constraint: Member must not be null"
    )])
}

/// The sentence this service states for a templated parameter that means nothing for the
/// target it was stated for. `member` is the parameter as the API spells it.
fn not_valid_for_the_target(member: &str) -> String {
    format!("Parameters {member} not valid for the target.")
}

/// What the row's first write earns: the 400 refusal, and the sentence it carries.
fn expected_refusal(row: &Row) -> String {
    match row.refused {
        Refused::NoTargetArn => member_must_not_be_null("target.arn"),
        Refused::MessageGroupOnAStandardQueue => not_valid_for_the_target("MessageGroupId"),
        Refused::UnresolvableRole => EXECUTION_ROLE_REFUSAL.to_string(),
    }
}

/// What a read of a schedule that does not exist states. `name` is the name the read asked
/// for.
fn does_not_exist(name: &str) -> String {
    format!("Schedule {name} does not exist.")
}

/// One write's body: the row's group and payload, the one occurrence at `at`, and `target`.
fn write_body(row: &Row, at: SystemTime, target: Value) -> Value {
    let mut body = json!({
        "ScheduleExpression": format!("at({})", at_expression_body(at)),
        "ScheduleExpressionTimezone": "UTC",
        "FlexibleTimeWindow": { "Mode": "OFF" },
        "State": "ENABLED",
        "Target": target,
    });
    if let Some(group) = row.group {
        body["GroupName"] = json!(group);
    }
    body
}

/// The target the row's ACCEPTED write states: the queue, the role, and the payload — a
/// standard queue, so no `SqsParameters` at all.
fn accepted_target(row: &Row, queue_arn: &str, role_arn: &str) -> Value {
    json!({ "Arn": queue_arn, "RoleArn": role_arn, "Input": row.input })
}

/// The target the row's REFUSED write states: the accepted one, broken the row's own way.
fn refused_target(row: &Row, queue_arn: &str, role_arn: &str) -> Value {
    let mut target = accepted_target(row, queue_arn, role_arn);
    match row.refused {
        Refused::NoTargetArn => {
            target
                .as_object_mut()
                .expect("the target is an object")
                .remove("Arn");
        }
        Refused::MessageGroupOnAStandardQueue => {
            target["SqsParameters"] = json!({ "MessageGroupId": "tenant-a" });
        }
        Refused::UnresolvableRole => {
            target["RoleArn"] = json!(format!(
                "arn:aws:iam::{}:role/{UNHELD_ROLE_NAME}",
                account_id()
            ));
        }
    }
    target
}

/// A role EventBridge Scheduler may assume for a schedule of this account, granted
/// `sqs:SendMessage` on each of `queues`.
///
/// The trust document is the pair AWS documents for an execution role: the scheduler service
/// principal, with the confused-deputy guard a `Condition` on the account the schedule's
/// group belongs to is. Which conditions grant that assume, and which withhold it, is the
/// table in `tests/all/execution_role_trust_conditions.rs`; here the condition is simply part
/// of the wiring a client writes.
async fn given_execution_role(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    queues: &[&str],
) -> String {
    let grants: Vec<(&str, &str)> = queues
        .iter()
        .map(|queue| (SEND_MESSAGE_ACTION, *queue))
        .collect();
    given_execution_role_trusted_under(
        router,
        case,
        name,
        &grants,
        Some(json!({ "StringEquals": { SOURCE_ACCOUNT_KEY: account_id() } })),
    )
    .await
}

/// `GET /schedules/{name}?groupName=…` for one row's group.
async fn read(router: &MultiServiceRouter, row: &Row) -> (u16, Value) {
    scheduler(
        router,
        "GET",
        &format!("/schedules/{}?groupName={}", row.name, group_of(row)),
        None,
    )
    .await
}

/// Every row: the name a refused `CreateSchedule` asked for is free, so the corrected write
/// re-sent under it is stored, reads back as itself, and has its occurrence delivered to the
/// queue its target names.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_name_a_refused_write_used_is_stored_and_invoked_by_the_next_one() {
    let emulator = emulator();
    let table = "the name-reuse table";
    let (status, created) = scheduler(
        &emulator,
        "POST",
        &format!("/schedule-groups/{CREATED_GROUP}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {table:?}: CreateScheduleGroup answered {status} {created}"
    );

    // One queue per row, so the body each row's occurrence delivered is read on its own.
    let mut queues: Vec<(String, String)> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        queues.push(given_queue(&emulator, row.case, &format!("reuse-target-{index}")).await);
    }
    let arns: Vec<&str> = queues.iter().map(|(_, arn)| arn.as_str()).collect();
    let role = given_execution_role(&emulator, table, "reuse-execution-role", &arns).await;

    for (row, (url, queue_arn)) in ROWS.iter().zip(&queues) {
        let case = row.case;
        // Both writes state the SAME occurrence instant, pinned here so it is still ahead
        // of the clock when the accepted one is stored.
        let at = seconds_from_now(OCCURRENCE_IN);

        // The write the service refuses...
        let (status, answered) = scheduler(
            &emulator,
            "POST",
            &format!("/schedules/{}", row.name),
            Some(write_body(
                row,
                at,
                refused_target(row, queue_arn, &role),
            )),
        )
        .await;
        let expected = expected_refusal(row);
        assert_eq!(
            (
                status,
                error_code(&answered).as_str(),
                error_message(&answered).as_str()
            ),
            (400, VALIDATION_EXCEPTION, expected.as_str()),
            "case {case:?}: expected the write refused with the rule's own sentence, got \
             {status} {answered}"
        );
        // ...stored nothing, so the name it asked for resolves to nothing at all.
        let (status, missing) = read(&emulator, row).await;
        assert_eq!(
            (
                status,
                error_code(&missing).as_str(),
                error_message(&missing).as_str()
            ),
            (
                404,
                RESOURCE_NOT_FOUND_EXCEPTION,
                does_not_exist(row.name).as_str()
            ),
            "case {case:?}: a refused write must store nothing, got {status} {missing}"
        );

        // The corrected write, under the very same name.
        let (status, accepted) = scheduler(
            &emulator,
            "POST",
            &format!("/schedules/{}", row.name),
            Some(write_body(
                row,
                at,
                accepted_target(row, queue_arn, &role),
            )),
        )
        .await;
        let arn = schedule_arn(group_of(row), row.name);
        assert_eq!(
            (status, accepted["ScheduleArn"].as_str()),
            (200, Some(arn.as_str())),
            "case {case:?}: expected the reused name stored as {arn:?}, got {status} {accepted}"
        );
        let (status, stored) = read(&emulator, row).await;
        assert_eq!(
            (
                status,
                stored["Arn"].as_str(),
                stored["Target"]["Arn"].as_str(),
                stored["Target"]["Input"].as_str(),
                stored["State"].as_str(),
            ),
            (
                200,
                Some(arn.as_str()),
                Some(queue_arn.as_str()),
                Some(row.input),
                Some("ENABLED"),
            ),
            "case {case:?}: expected the stored schedule read back as itself, got {status} \
             {stored}"
        );
        // Nothing has been delivered yet either: while the occurrence is still ahead of the
        // clock the queue holds nothing, so what arrives below is the occurrence and not the
        // write. The reading is taken only while that is still the case, so a host slow
        // enough to reach the instant first is not asserted against.
        if SystemTime::now() < at {
            let held = bodies(&emulator, url).await;
            assert!(
                held.is_empty(),
                "case {case:?}: expected nothing on the queue before the occurrence, got \
                 {held:?}"
            );
        }
    }

    // Each row's occurrence hands its queue the row's own payload, verbatim.
    for (row, (url, _)) in ROWS.iter().zip(&queues) {
        let case = row.case;
        let held = bodies_once(&emulator, url, 1, PATIENCE).await;
        assert!(
            !held.is_empty(),
            "case {case:?}: expected the occurrence delivered to {url}, got nothing"
        );
        assert!(
            held.iter().all(|body| body == row.input),
            "case {case:?}: expected every body to be the schedule's own Input {:?}, got \
             {held:?}",
            row.input
        );
    }

    // ...and the one-time series names no further occurrence, so no OTHER body follows,
    // however long the check keeps looking.
    let deadline = Instant::now() + QUIET_WINDOW;
    while Instant::now() < deadline {
        for (row, (url, _)) in ROWS.iter().zip(&queues) {
            let case = row.case;
            let held = bodies(&emulator, url).await;
            assert!(
                held.iter().all(|body| body == row.input),
                "case {case:?}: expected no body but the schedule's own Input {:?}, got \
                 {held:?}",
                row.input
            );
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
