// SPDX-License-Identifier: CC0-1.0

//! `UpdatePlanExecutionStep`: what the comment a step update carries is, and when the
//! update appends an event.
//!
//! The rule under test, asserted over a SET of inputs rather than one recorded case:
//! whether the requested action found anything to change decides only whether the update
//! appends an EVENT — never whether the `comment` the request carries becomes what the
//! execution reports from then on. An action that changes something re-points or retires
//! the step, dates the execution and appends the event for what it did, carrying that
//! comment; an action asking for what the step has already reached is admitted, changes
//! nothing about the step and appends no event, and a comment it carries is still recorded
//! on the execution and dates the call. A request carrying no comment (an empty one, which
//! the model documents as optional) leaves the execution reporting the comment it had.
//!
//! The rows differ along what the rule generalises over: the action asked for
//! (`UpdatePlanExecutionStepAction`: `skip` | `switchToUngraceful`), the mode the step was
//! born in (`StartPlanExecutionRequest$mode`: `graceful` | `ungraceful`, which decides
//! whether a switch has anything to switch), and the comment the request carries — none,
//! one, and one at the published maximum length of `ExecutionComment` (`len ..1024`).
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these tests observe is what an SDK observes:
//! `awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use serde_json::{json, Value};

use crate::switch_support::{
    approval_step, events_of, get_execution, plan_with_steps, poll_until_state, Emulator,
};

/// The Region every plan below is executed in.
const TARGET_REGION: &str = "us-west-2";

/// The one step of every plan below: a manual-approval gate, so the clock stops the
/// execution on it and the step stays updatable while a case drives updates at it.
const GATE: &str = "Gate";

/// The comment `StartPlanExecution` records on the execution, which an update carrying no
/// comment of its own must leave in place.
const STARTING_COMMENT: &str = "started by the runbook";

/// The maximum length `ExecutionComment` allows, from
/// `smithy_query(query="shape", shape="ExecutionComment")` (`@length(max: 1024)`).
const COMMENT_MAX_LEN: usize = 1024;

/// One row of the step-update table.
struct Row {
    case: &'static str,
    /// `StartPlanExecutionRequest$mode`, which every `notStarted` step is born in.
    mode: &'static str,
    /// `UpdatePlanExecutionStepAction`.
    action: &'static str,
    /// Whether the comment the request carries is the longest the member allows rather
    /// than an ordinary one.
    longest_comment: bool,
    /// Whether the request carries a comment at all: an empty one carries none.
    carries_comment: bool,
    /// Whether the action has anything to change in that standing — which is what decides
    /// whether an event is appended.
    changes: bool,
}

/// The rows: each action against a step the action has something to change and (for the
/// switch) one it does not, with and without a comment.
const ROWS: &[Row] = &[
    Row {
        case: "switchToUngraceful on a step already ungraceful, carrying a comment",
        mode: "ungraceful",
        action: "switchToUngraceful",
        longest_comment: false,
        carries_comment: true,
        changes: false,
    },
    Row {
        case: "switchToUngraceful on a step already ungraceful, carrying the longest \
               comment the member allows",
        mode: "ungraceful",
        action: "switchToUngraceful",
        longest_comment: true,
        carries_comment: true,
        changes: false,
    },
    Row {
        case: "switchToUngraceful on a step already ungraceful, carrying no comment",
        mode: "ungraceful",
        action: "switchToUngraceful",
        longest_comment: false,
        carries_comment: false,
        changes: false,
    },
    Row {
        case: "switchToUngraceful on a graceful step, carrying a comment",
        mode: "graceful",
        action: "switchToUngraceful",
        longest_comment: false,
        carries_comment: true,
        changes: true,
    },
    Row {
        case: "switchToUngraceful on a graceful step, carrying no comment",
        mode: "graceful",
        action: "switchToUngraceful",
        longest_comment: false,
        carries_comment: false,
        changes: true,
    },
    Row {
        case: "skip of a graceful step, carrying a comment",
        mode: "graceful",
        action: "skip",
        longest_comment: false,
        carries_comment: true,
        changes: true,
    },
    Row {
        case: "skip of an ungraceful step, carrying a comment",
        mode: "ungraceful",
        action: "skip",
        longest_comment: false,
        carries_comment: true,
        changes: true,
    },
    Row {
        case: "skip of an ungraceful step, carrying no comment",
        mode: "ungraceful",
        action: "skip",
        longest_comment: false,
        carries_comment: false,
        changes: true,
    },
];

/// The comment a row's request carries: none, one of its own, or one filling the member's
/// published length.
fn comment_of(row: &Row) -> String {
    if !row.carries_comment {
        return String::new();
    }
    if row.longest_comment {
        return "c".repeat(COMMENT_MAX_LEN);
    }
    format!("operator note for {}", row.case)
}

/// The `ExecutionEventType` the action appends when it changes something.
fn event_type_of(action: &str) -> &'static str {
    match action {
        "skip" => "stepSkipped",
        _ => "stepExecutionBehaviorChangedToUngraceful",
    }
}

/// Start an `activate` execution of `plan_arn` in `mode`, carrying [`STARTING_COMMENT`],
/// and return its id.
async fn start_in_mode(emulator: &Emulator, case: &str, plan_arn: &str, mode: &str) -> String {
    let (status, started) = emulator
        .call(
            "StartPlanExecution",
            &json!({
                "planArn": plan_arn,
                "targetRegion": TARGET_REGION,
                "action": "activate",
                "mode": mode,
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

/// Ask `UpdatePlanExecutionStep` for `action` on one step, carrying `comment`.
async fn update_step_with_comment(
    emulator: &Emulator,
    plan_arn: &str,
    execution_id: &str,
    action: &str,
    comment: &str,
) -> (u16, Value) {
    emulator
        .call(
            "UpdatePlanExecutionStep",
            &json!({
                "planArn": plan_arn,
                "executionId": execution_id,
                "stepName": GATE,
                "actionToTake": action,
                "comment": comment,
            }),
        )
        .await
}

/// How many events of `event_type` an execution's timeline carries, and the description of
/// the last of them.
fn events_of_type(events: &[Value], event_type: &str) -> (usize, Option<String>) {
    let matching: Vec<&Value> = events
        .iter()
        .filter(|event| event["type"].as_str() == Some(event_type))
        .collect();
    let last = matching.last().and_then(|event| {
        event
            .get("description")
            .and_then(Value::as_str)
            .map(str::to_string)
    });
    (matching.len(), last)
}

#[tokio::test]
async fn a_step_update_records_the_comment_it_carries_whether_or_not_it_changes_anything() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let plan_arn = plan_with_steps(
            &emulator,
            case,
            &format!("step-update-comment-{index}"),
            vec![approval_step(GATE)],
        )
        .await;
        let execution_id = start_in_mode(&emulator, case, &plan_arn, row.mode).await;

        // The clock stops the execution on the gate, which is where its one step is
        // updatable: started, and not yet ended.
        let waiting = poll_until_state(
            &emulator,
            case,
            &plan_arn,
            &execution_id,
            &["pendingManualApproval"],
        )
        .await;
        assert_eq!(
            waiting["stepStates"][0]["stepMode"],
            json!(row.mode),
            "case {case:?}: expected the step born in the execution's mode, got {}",
            waiting["stepStates"][0]["stepMode"]
        );
        assert_eq!(
            waiting["comment"],
            json!(STARTING_COMMENT),
            "case {case:?}: expected the comment the start carried, got {}",
            waiting["comment"]
        );
        let updated_at_before = waiting["updatedAt"].clone();
        let event_type = event_type_of(row.action);
        let before = events_of(&emulator, case, &plan_arn, &execution_id).await;
        let (events_before, _) = events_of_type(&before, event_type);

        let comment = comment_of(row);
        let (status, body) =
            update_step_with_comment(&emulator, &plan_arn, &execution_id, row.action, &comment)
                .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdatePlanExecutionStep expected 200, got {status} with {body}"
        );

        let after = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        let expected_comment = if row.carries_comment {
            comment.clone()
        } else {
            STARTING_COMMENT.to_string()
        };
        assert_eq!(
            after["comment"],
            json!(expected_comment),
            "case {case:?}: expected the execution to report {expected_comment:?}, got {}",
            after["comment"]
        );

        // The call is dated when it recorded anything at all: a change, a comment, or
        // both. One that recorded neither leaves the execution where it stood.
        let recorded_something = row.changes || row.carries_comment;
        if recorded_something {
            assert_ne!(
                after["updatedAt"], updated_at_before,
                "case {case:?}: expected updatedAt to move off {updated_at_before}, got {}",
                after["updatedAt"]
            );
        } else {
            assert_eq!(
                after["updatedAt"], updated_at_before,
                "case {case:?}: expected updatedAt to stay at {updated_at_before}, got {}",
                after["updatedAt"]
            );
        }

        // The event, on the other hand, is appended only by an action that DID something.
        let timeline = events_of(&emulator, case, &plan_arn, &execution_id).await;
        let (events_after, description) = events_of_type(&timeline, event_type);
        let expected_events = events_before + usize::from(row.changes);
        assert_eq!(
            events_after,
            expected_events,
            "case {case:?}: expected {expected_events} {event_type} event(s), got \
             {events_after} in {:?}",
            timeline
                .iter()
                .map(|event| event["type"].clone())
                .collect::<Vec<Value>>()
        );
        if row.changes {
            let expected_description = row.carries_comment.then(|| comment.clone());
            assert_eq!(
                description, expected_description,
                "case {case:?}: expected the event to carry {expected_description:?}, got \
                 {description:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_no_op_switch_leaves_the_step_itself_untouched() {
    // The comment a no-op switch records is the ONLY thing it records: the step keeps the
    // status and the timestamps it stood with, so the recording is not a disguised
    // transition.
    let case = "switchToUngraceful twice over an already-ungraceful step";
    let emulator = Emulator::new();
    let plan_arn = plan_with_steps(
        &emulator,
        case,
        "step-update-comment-no-op",
        vec![approval_step(GATE)],
    )
    .await;
    let execution_id = start_in_mode(&emulator, case, &plan_arn, "ungraceful").await;
    let waiting = poll_until_state(
        &emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pendingManualApproval"],
    )
    .await;
    let step_before = waiting["stepStates"][0].clone();

    for note in ["the first note", "the second note"] {
        let (status, body) = update_step_with_comment(
            &emulator,
            &plan_arn,
            &execution_id,
            "switchToUngraceful",
            note,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: UpdatePlanExecutionStep expected 200, got {status} with {body}"
        );
        let after = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            after["comment"],
            json!(note),
            "case {case:?}: expected the execution to report the latest comment, got {}",
            after["comment"]
        );
        assert_eq!(
            after["executionState"],
            json!("pendingManualApproval"),
            "case {case:?}: expected the execution still waiting on its gate, got {}",
            after["executionState"]
        );
        assert_eq!(
            after["stepStates"][0], step_before,
            "case {case:?}: expected the step itself unchanged, got {} instead of {step_before}",
            after["stepStates"][0]
        );
    }
}
