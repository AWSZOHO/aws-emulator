// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how a JSONata EVALUATION failure of a state is routed and worded,
//! driven over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! TWO rules:
//!
//! 1. an expression of a state that could not be evaluated fails the state with
//!    `States.QueryEvaluationError`, and only a retrier or catcher naming THAT error, or
//!    the `States.ALL` wildcard, answers for it: the `States.TaskFailed` wildcard stands
//!    for what a task's own work reported, and no task runs for an expression the
//!    interpreter could not evaluate — so a state whose handlers name only that wildcard
//!    fails the execution. The rows here are a state's OWN field; the same rule over the
//!    `ItemSelector` a `Map` projects its items through is
//!    `jsonata_item_selector_failure_routing`'s;
//! 2. a failure the language words with a MESSAGE of its own — the message a `$assert`
//!    was given, the one an `$error` raises — is reported in the state's diagnosis as the
//!    language words every failure: the code, a colon and that message.
//!
//! The harness (`Emulator`, `create_machine`, `settled_execution`, `start_execution`) is
//! the one `state_machine_lifecycle` builds; `tests/all/main.rs` picks this file up, so
//! each is reached through `crate::<suite>`. Every wait below is for the CONDITION an
//! execution has left `RUNNING`, through that one reader, rather than for a span.

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, Emulator,
};

/// The ASL error name an expression that could not be evaluated fails under.
///
/// `pub(crate)`, as are the readings below: `tests/all/main.rs` makes every suite of this
/// target one crate, and the sibling suite that drives the same rule over a `Map` state's
/// `ItemSelector` reads them from here rather than carrying a second copy.
pub(crate) const QUERY_EVALUATION_ERROR: &str = "States.QueryEvaluationError";

/// The id of the history event the FIRST state of a definition is entered at: the events
/// are numbered from one, and an execution opens with its own `ExecutionStarted`.
pub(crate) const ENTERED_AT: i64 = 2;

/// The state a catcher hands the failure on to.
pub(crate) const HANDLER_STATE: &str = "Handled";

/// The state every definition below fails in, which the cause names.
const FAILING_STATE: &str = "Halve";

/// The whole cause this service reports for the expression `expression`, written in the
/// field `field` of the state `state`, that THREW `account` during evaluation.
pub(crate) fn diagnosed(
    state: &str,
    entered_at: i64,
    expression: &str,
    field: &str,
    account: &str,
) -> String {
    format!(
        "An error occurred while executing the state '{state}' (entered at the event id \
         #{entered_at}). The JSONata expression '{expression}' specified for the field '{field}' \
         threw an error during evaluation. {account}"
    )
}

/// The output of a settled execution, as the document it carries.
pub(crate) fn output_of(described: &Value) -> Value {
    described
        .get("output")
        .and_then(Value::as_str)
        .map(|text| serde_json::from_str(text).expect("the output is JSON"))
        .unwrap_or(Value::Null)
}

/// A one-state definition whose failing state is a `Task` whose `Arguments` member
/// `doubled` is `expression` — a state that carries a `Catch`, read BEFORE the state's own
/// work — with a catcher naming `names`.
fn caught_definition(expression: &str, names: &[&str]) -> String {
    json!({
        "QueryLanguage": "JSONata",
        "StartAt": FAILING_STATE,
        "States": {
            FAILING_STATE: {
                "Type": "Task",
                "Resource": "arn:aws:states:::aws-sdk:sts:getCallerIdentity",
                "Arguments": { "doubled": format!("{{% {expression} %}}") },
                "Catch": [{
                    "ErrorEquals": names,
                    // `$states.errorOutput` is in scope in the catcher's own `Output`,
                    // which is where the handler reads the failure it took over.
                    "Output": { "fault": "{% $states.errorOutput %}" },
                    "Next": HANDLER_STATE,
                }],
                "End": true,
            },
            HANDLER_STATE: { "Type": "Pass", "End": true },
        },
    })
    .to_string()
}

/// A one-state definition whose `Pass` state's `Output` member `doubled` is `expression`,
/// and which carries no handler at all: the execution ends on the failure.
fn definition(expression: &str) -> String {
    json!({
        "QueryLanguage": "JSONata",
        "StartAt": FAILING_STATE,
        "States": {
            FAILING_STATE: {
                "Type": "Pass",
                "Output": { "doubled": format!("{{% {expression} %}}") },
                "End": true,
            },
        },
    })
    .to_string()
}

/// Only a handler naming the query-evaluation error itself, or the `States.ALL` wildcard,
/// takes such a failure over; the `States.TaskFailed` wildcard does not, and the execution
/// then fails with the error and the cause the state worded.
///
/// Rows vary along the handler's own `ErrorEquals`, which is what decides whether it
/// answers for the failure.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_a_handler_naming_the_query_evaluation_error_or_states_all_takes_it_over() {
    /// The expression the failing state's `Output` member is, and the engine's account of
    /// it: a text is no left side for a division.
    const EXPRESSION: &str = "$states.input.items[1] / 2";
    const ACCOUNT: &str = "T2001: The left side of the \"/\" operator must evaluate to a number";

    // (case, the handler's ErrorEquals, whether it takes the failure over)
    let rows: [(&str, &[&str], bool); 5] = [
        ("the error itself", &[QUERY_EVALUATION_ERROR], true),
        ("the States.ALL wildcard", &["States.ALL"], true),
        (
            "the States.TaskFailed wildcard, which stands for a task's own failure",
            &["States.TaskFailed"],
            false,
        ),
        (
            "that wildcard beside the error itself, which the catcher does name",
            &["States.TaskFailed", QUERY_EVALUATION_ERROR],
            true,
        ),
        ("a name of the definition's own", &["ItemBroke"], false),
    ];

    let emulator = Emulator::new();
    // A mixed list: the first value divides, the string among them does not.
    let input = json!({ "items": [4, "two", 6] }).to_string();
    let mut started = Vec::with_capacity(rows.len());
    for (index, (_, names, _)) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("query-routing-{index}"),
            &caught_definition(EXPRESSION, names),
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", &input).await);
    }

    let expected = diagnosed(
        FAILING_STATE,
        ENTERED_AT,
        EXPRESSION,
        "Arguments/doubled",
        ACCOUNT,
    );
    for ((case, _, takes), execution) in rows.iter().zip(started) {
        let described = settled_execution(&emulator, case, &execution).await;
        match takes {
            true => {
                assert_eq!(
                    described.get("status").and_then(Value::as_str),
                    Some("SUCCEEDED"),
                    "case {case:?}: expected the catcher to take the failure over, got \
                     {described:?}"
                );
                let produced = output_of(&described);
                let wanted = json!({
                    "fault": { "Error": QUERY_EVALUATION_ERROR, "Cause": expected },
                });
                assert_eq!(
                    produced, wanted,
                    "case {case:?}: expected the error output {wanted}, got {produced}"
                );
            }
            false => {
                assert_eq!(
                    (
                        described.get("status").and_then(Value::as_str),
                        described.get("error").and_then(Value::as_str),
                        described.get("cause").and_then(Value::as_str),
                    ),
                    (
                        Some("FAILED"),
                        Some(QUERY_EVALUATION_ERROR),
                        Some(expected.as_str()),
                    ),
                    "case {case:?}: expected the execution to fail with {expected:?}, got \
                     {described:?}"
                );
            }
        }
    }
}

/// A failure the language words with a message of its own is reported with that message,
/// under the code the language carries it beside.
///
/// Rows vary along which deliberate failure the expression raises, along whether the call
/// worded a message at all, and along what the message itself spells.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_deliberate_failure_is_reported_with_the_message_the_language_words_it_with() {
    // (case, the expression the Output member is, the account the cause ends with)
    let rows: [(&str, &str, &str); 4] = [
        (
            "an assertion a caller worded",
            "($assert($states.input.qty > 0, 'quantity must be positive'); $states.input.qty * 2)",
            "D3141: quantity must be positive",
        ),
        (
            "an assertion the call worded nothing for",
            "($assert($states.input.qty > 0); $states.input.qty)",
            "D3141: $assert() statement failed",
        ),
        (
            "a failure a caller raised deliberately",
            "$error('ledger totals disagree')",
            "D3137: ledger totals disagree",
        ),
        (
            "a failure whose message spells the punctuation of the sentence",
            "$error('ledger: totals disagree')",
            "D3137: ledger: totals disagree",
        ),
    ];

    let emulator = Emulator::new();
    let input = json!({ "qty": -1 }).to_string();
    let mut started = Vec::with_capacity(rows.len());
    for (index, (_, expression, _)) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("worded-{index}"),
            &definition(expression),
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", &input).await);
    }

    for ((case, expression, account), execution) in rows.iter().zip(started) {
        let described = settled_execution(&emulator, case, &execution).await;
        let expected = diagnosed(
            FAILING_STATE,
            ENTERED_AT,
            expression,
            "Output/doubled",
            account,
        );
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("error").and_then(Value::as_str),
                described.get("cause").and_then(Value::as_str),
            ),
            (
                Some("FAILED"),
                Some(QUERY_EVALUATION_ERROR),
                Some(expected.as_str()),
            ),
            "case {case:?}: expected the execution to fail with {expected:?}, got {described:?}"
        );
    }
}
