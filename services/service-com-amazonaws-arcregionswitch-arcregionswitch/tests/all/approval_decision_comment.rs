// SPDX-License-Identifier: CC0-1.0

//! `ApprovePlanExecutionStep`: what the comment an approval decision carries becomes.
//!
//! THE RULE UNDER TEST, asserted over a SET of inputs rather than one recorded case: a
//! comment an operator call on an execution carries is recorded ON that execution and is
//! what the execution reports from then on, whichever call carried it and whatever the
//! call did; a call carrying none leaves the execution reporting the comment it already
//! had. Both readers of the stored record report the same comment, since both project the
//! same execution: `GetPlanExecution` (`comment`) and the `AbbreviatedExecution`
//! `ListPlanExecutions` reports. The comment is recorded on the event the call appends as
//! well, which is a separate record and does not stand in for the execution's own.
//!
//! The rows differ along what the rule generalises over: the decision asked for (every
//! value of the model's `Approval` enum, `approve | decline`), whether the execution
//! stands running or held by an operator's pause when the decision lands (the two standings
//! an approval is applied to), and the comment the request carries — none, one of its own,
//! and one filling the published maximum length of `ExecutionComment` (`@length(max: 1024)`).
//!
//! A `UpdatePlanExecutionStep` row stands beside them as the sibling operator call the
//! same rule covers, so the suite pins the rule rather than one operation's version of it.
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these tests observe is what an SDK observes:
//! `awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state::EXECUTION_START_SPAN;

use crate::switch_support::{
    approval_step, events_of, get_execution, plan_with_steps, Emulator,
};

/// The Region every plan below is executed in.
const TARGET_REGION: &str = "us-west-2";

/// The one step of every plan below: a manual-approval gate, so the clock stops the
/// execution on it and a decision has something to decide.
const GATE: &str = "Gate";

/// The comment `StartPlanExecution` records on the execution, which a later operator call
/// carrying no comment of its own must leave in place.
const STARTING_COMMENT: &str = "started by the runbook";

/// The maximum length `ExecutionComment` allows, from
/// `smithy_query(query="shape", shape="ExecutionComment",
/// model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`
/// (`@length(max: 1024)`).
const COMMENT_MAX_LEN: usize = 1024;

/// Which operator call a row drives at the gate.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Call {
    /// `ApprovePlanExecutionStep` with one value of the model's `Approval` enum.
    Decide(&'static str),
    /// `UpdatePlanExecutionStep` with one `UpdatePlanExecutionStepAction` — the sibling
    /// operator call the same rule covers.
    UpdateStep(&'static str),
}

/// What comment a row's request carries.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Comment {
    /// The member is left out of the request entirely.
    None,
    /// An ordinary comment of the row's own.
    Own,
    /// One filling the member's published length.
    Longest,
}

/// One row of the operator-comment table.
struct Row {
    case: &'static str,
    call: Call,
    comment: Comment,
    /// Whether the operator pauses the execution before the call lands.
    paused: bool,
}

/// The rows: every `Approval` value, against a running and a paused execution, with no
/// comment, one of its own and the longest the member allows, plus the sibling step update.
const ROWS: &[Row] = &[
    Row {
        case: "approve carrying a comment",
        call: Call::Decide("approve"),
        comment: Comment::Own,
        paused: false,
    },
    Row {
        case: "approve carrying the longest comment the member allows",
        call: Call::Decide("approve"),
        comment: Comment::Longest,
        paused: false,
    },
    Row {
        case: "approve carrying no comment",
        call: Call::Decide("approve"),
        comment: Comment::None,
        paused: false,
    },
    Row {
        case: "approve of a gate an operator's pause holds, carrying a comment",
        call: Call::Decide("approve"),
        comment: Comment::Own,
        paused: true,
    },
    Row {
        case: "decline carrying a comment",
        call: Call::Decide("decline"),
        comment: Comment::Own,
        paused: false,
    },
    Row {
        case: "decline carrying the longest comment the member allows",
        call: Call::Decide("decline"),
        comment: Comment::Longest,
        paused: false,
    },
    Row {
        case: "decline carrying no comment",
        call: Call::Decide("decline"),
        comment: Comment::None,
        paused: false,
    },
    Row {
        case: "decline of a gate an operator's pause holds, carrying a comment",
        call: Call::Decide("decline"),
        comment: Comment::Own,
        paused: true,
    },
    Row {
        case: "the sibling step update: skip carrying a comment",
        call: Call::UpdateStep("skip"),
        comment: Comment::Own,
        paused: false,
    },
    Row {
        case: "the sibling step update: skip carrying no comment",
        call: Call::UpdateStep("skip"),
        comment: Comment::None,
        paused: false,
    },
];

/// The comment a row's request carries, and `None` when it carries none.
fn comment_of(row: &Row) -> Option<String> {
    match row.comment {
        Comment::None => None,
        Comment::Own => Some(format!("operator note for {}", row.case)),
        Comment::Longest => Some("c".repeat(COMMENT_MAX_LEN)),
    }
}

/// The `ExecutionEventType` the call appends for what it did.
fn event_type_of(call: Call) -> &'static str {
    match call {
        Call::Decide("approve") => "stepSucceeded",
        Call::Decide(_) => "executionCanceled",
        Call::UpdateStep(_) => "stepSkipped",
    }
}

/// Start an `activate` execution of `plan_arn` carrying [`STARTING_COMMENT`], and return
/// its id.
async fn start_with_comment(emulator: &Emulator, case: &str, plan_arn: &str) -> String {
    let (status, started) = emulator
        .call(
            "StartPlanExecution",
            &json!({
                "planArn": plan_arn,
                "targetRegion": TARGET_REGION,
                "action": "activate",
                "comment": STARTING_COMMENT,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartPlanExecution expected 200, got {status} with {started}"
    );
    started["executionId"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Drive the row's operator call at the gate, carrying `comment` when the row carries one.
async fn operator_call(
    emulator: &Emulator,
    row: &Row,
    plan_arn: &str,
    execution_id: &str,
    comment: Option<&String>,
) -> (&'static str, u16, Value) {
    let (operation, mut body) = match row.call {
        Call::Decide(approval) => (
            "ApprovePlanExecutionStep",
            json!({
                "planArn": plan_arn,
                "executionId": execution_id,
                "stepName": GATE,
                "approval": approval,
            }),
        ),
        Call::UpdateStep(action) => (
            "UpdatePlanExecutionStep",
            json!({
                "planArn": plan_arn,
                "executionId": execution_id,
                "stepName": GATE,
                "actionToTake": action,
                // Modelled required, documented optional: an empty one carries none.
                "comment": "",
            }),
        ),
    };
    if let Some(comment) = comment {
        body["comment"] = json!(comment);
    }
    let (status, answered) = emulator.call(operation, &body).await;
    (operation, status, answered)
}

/// The `comment` the `AbbreviatedExecution` projection of one execution reports.
async fn listed_comment(
    emulator: &Emulator,
    case: &str,
    plan_arn: &str,
    execution_id: &str,
) -> Value {
    let (status, page) = emulator
        .call("ListPlanExecutions", &json!({"planArn": plan_arn}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListPlanExecutions expected 200, got {status} with {page}"
    );
    page["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|item| item["executionId"].as_str() == Some(execution_id))
        .map(|item| item["comment"].clone())
        .unwrap_or(Value::Null)
}

/// The description of the last event of `event_type` on an execution's timeline.
fn last_description(events: &[Value], event_type: &str) -> Option<String> {
    events
        .iter()
        .rfind(|event| event["type"].as_str() == Some(event_type))
        .and_then(|event| {
            event
                .get("description")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
}

#[tokio::test]
async fn an_operator_call_records_the_comment_it_carries_on_the_execution() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let plan_arn = plan_with_steps(
            &emulator,
            case,
            &format!("approval-comment-{index}"),
            vec![approval_step(GATE)],
        )
        .await;
        let execution_id = start_with_comment(&emulator, case, &plan_arn).await;

        // The clock reaches the gate, which is where a decision has something to decide.
        // Applying what the clock WOULD owe is what gets there without waiting for it.
        emulator.settle_ahead(EXECUTION_START_SPAN);
        let waiting = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            waiting["executionState"],
            json!("pendingManualApproval"),
            "case {case:?}: expected the execution standing on its gate, got {}",
            waiting["executionState"]
        );
        assert_eq!(
            waiting["comment"],
            json!(STARTING_COMMENT),
            "case {case:?}: expected the comment the start carried, got {}",
            waiting["comment"]
        );

        if row.paused {
            let (status, body) = emulator
                .call(
                    "UpdatePlanExecution",
                    &json!({
                        "planArn": plan_arn,
                        "executionId": execution_id,
                        "action": "pause",
                    }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: pause expected 200, got {status} with {body}"
            );
        }

        let comment = comment_of(row);
        let (operation, status, answered) =
            operator_call(&emulator, row, &plan_arn, &execution_id, comment.as_ref()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: {operation} expected 200, got {status} with {answered}"
        );

        // The execution reports the comment the call carried; one carrying none leaves the
        // comment the execution already had.
        let expected = comment
            .clone()
            .unwrap_or_else(|| STARTING_COMMENT.to_string());
        let after = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            after["comment"],
            json!(expected),
            "case {case:?}: expected the execution to report {expected:?}, got {}",
            after["comment"]
        );
        // Both readers project the same stored record, so they cannot disagree.
        let listed = listed_comment(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            listed,
            json!(expected),
            "case {case:?}: expected ListPlanExecutions to report {expected:?}, got {listed}"
        );

        // The event the call appended carries the same comment as its own description — a
        // separate record, which does not stand in for the execution's.
        let event_type = event_type_of(row.call);
        let timeline = events_of(&emulator, case, &plan_arn, &execution_id).await;
        let description = last_description(&timeline, event_type);
        assert_eq!(
            description, comment,
            "case {case:?}: expected the {event_type} event to carry {comment:?}, got \
             {description:?}"
        );
    }
}

#[tokio::test]
async fn a_later_decision_replaces_the_comment_an_earlier_one_recorded() {
    // Two gates, each decided with a comment of its own: what the execution reports is the
    // comment of the LATEST operator call, not the first one's and not the start's.
    let case = "two approvals in a row, each carrying its own comment";
    let emulator = Emulator::new();
    let gates = ["FirstGate", "SecondGate"];
    let plan_arn = plan_with_steps(
        &emulator,
        case,
        "approval-comment-sequence",
        gates.iter().map(|name| approval_step(name)).collect(),
    )
    .await;
    let execution_id = start_with_comment(&emulator, case, &plan_arn).await;

    for name in gates {
        emulator.settle_ahead(EXECUTION_START_SPAN);
        let note = format!("approved {name} on the call");
        let (status, body) = emulator
            .call(
                "ApprovePlanExecutionStep",
                &json!({
                    "planArn": plan_arn,
                    "executionId": execution_id,
                    "stepName": name,
                    "approval": "approve",
                    "comment": note,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: approving {name} expected 200, got {status} with {body}"
        );
        let after = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            after["comment"],
            json!(note),
            "case {case:?}: expected the execution to report {note:?} after deciding {name}, \
             got {}",
            after["comment"]
        );
    }
}
