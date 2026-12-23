// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the JSONata evaluation failure of a `Map` state's `ItemSelector`
//! — which handler answers for it, and which state the cause names — driven over this
//! service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! The `ItemSelector` builds the document ONE ITERATION is handed, before that iteration
//! runs, so an expression of it that could not be evaluated is a
//! `States.QueryEvaluationError` of the MAP state. TWO rules follow:
//!
//! 1. only a retrier or catcher naming THAT error, or the `States.ALL` wildcard, answers
//!    for it — the `States.TaskFailed` wildcard stands for what a task's own work
//!    reported, and no task runs for an expression the interpreter could not evaluate — so
//!    a state whose catcher names only that wildcard fails the execution, and one naming
//!    the error hands on an error output carrying the same cause;
//! 2. the cause names the `Map` state and the event THAT state was entered at, whatever
//!    the state's own iterations have entered in the meantime: the states of an iteration
//!    are entered at events of their own, and the `Map` state around them is still the
//!    state its `ItemSelector` belongs to.
//!
//! The rows span the handler's own `ErrorEquals` for the first rule, and for the second
//! the position of the item whose projection fails — which is how many iterations, and so
//! how many state entries of their own, ran before it. The same rule over a state's OWN
//! field is `jsonata_evaluation_failure_routing`'s.
//!
//! The harness (`Emulator`, `create_machine`, `settled_execution`, `start_execution`) is
//! the one `state_machine_lifecycle` builds, and the history reader is
//! `execution_history`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`. Every wait below is for the CONDITION an execution has left
//! `RUNNING`, through that one reader, rather than for a span.

use serde_json::{json, Value};

use crate::execution_history::history;
use crate::jsonata_evaluation_failure_routing::{
    diagnosed, output_of, ENTERED_AT, HANDLER_STATE, QUERY_EVALUATION_ERROR,
};
use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, Emulator,
};

/// The `Map` state every definition below fails in, which the cause names.
const MAP_STATE: &str = "Halve";

/// The expression its `ItemSelector` projects each item through, and the field of the
/// definition that expression is written in.
const SELECTOR: &str = "$states.context.Map.Item.Value / 2";
const SELECTOR_FIELD: &str = "ItemSelector/value";

/// The engine's account of dividing a value that is no number, which the item among the
/// state's items that is a string is.
const ACCOUNT: &str = "T2001: The left side of the \"/\" operator must evaluate to a number";

/// The event a `Map` state's entry is recorded by, and the one an expression that could
/// not be evaluated is recorded by.
const MAP_STATE_ENTERED: &str = "MapStateEntered";
const EVALUATION_FAILED: &str = "EvaluationFailed";

/// A `Map` state whose `ItemSelector` divides each item by two, with a `Catch` whose
/// `ErrorEquals` is `names`.
fn definition(names: &[&str]) -> String {
    json!({
        "QueryLanguage": "JSONata",
        "StartAt": MAP_STATE,
        "States": {
            MAP_STATE: {
                "Type": "Map",
                "Items": "{% $states.input.items %}",
                "ItemSelector": { "value": format!("{{% {SELECTOR} %}}") },
                "ItemProcessor": {
                    "ProcessorConfig": { "Mode": "INLINE" },
                    "StartAt": "Item",
                    "States": { "Item": { "Type": "Pass", "End": true } },
                },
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

/// A catcher naming the query-evaluation error takes an `ItemSelector` failure over and
/// hands on its error output; one naming only the `States.TaskFailed` wildcard does not,
/// and the execution fails with the state's own cause.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_item_selector_failure_is_the_map_states_own_query_evaluation_error() {
    // (case, the catcher's ErrorEquals, whether it takes the failure over)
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
    // A mixed list: the first item divides, the string among them does not.
    let input = json!({ "items": [4, "two", 6] }).to_string();
    let mut started = Vec::with_capacity(rows.len());
    for (index, (_, names, _)) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("selector-routing-{index}"),
            &definition(names),
        )
        .await;
        started.push(start_execution(&emulator, &machine, "only", &input).await);
    }

    let expected = diagnosed(MAP_STATE, ENTERED_AT, SELECTOR, SELECTOR_FIELD, ACCOUNT);
    for ((case, _, takes), execution) in rows.iter().zip(started) {
        let described = settled_execution(&emulator, case, &execution).await;
        // "This event will only be present in state machines that have QueryLanguage set
        // to JSONata": the expression that could not be evaluated is recorded where it
        // failed, naming the field and the state, whether or not the catcher answers for
        // it.
        let events = history(&emulator, &execution, json!({})).await;
        let failures: Vec<&Value> = events
            .iter()
            .filter(|event| event.get("type").and_then(Value::as_str) == Some(EVALUATION_FAILED))
            .filter_map(|event| event.get("evaluationFailedEventDetails"))
            .collect();
        let wanted_detail = json!({
            "error": QUERY_EVALUATION_ERROR,
            "cause": expected,
            "location": SELECTOR_FIELD,
            "state": MAP_STATE,
        });
        assert_eq!(
            failures,
            vec![&wanted_detail],
            "case {case:?}: expected one {EVALUATION_FAILED} carrying {wanted_detail}, got \
             {failures:?}"
        );
        match takes {
            // "When a state reports an error and it matches a catcher, the state's output
            // is the error output": the handler reads the error and the cause the state
            // failed with, as the same bytes the execution would have reported.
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
            // And a definition whose catcher names neither has nothing that answers for
            // the failure, so the execution ends on it.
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

/// The cause names the `Map` state and the event IT was entered at, however many of the
/// state's own iterations have entered states of their own before the item whose
/// projection fails.
///
/// Rows vary along the position of that item among the state's items, which is what
/// decides how many iterations ran — and so how many state entries of their own were
/// recorded — before its `ItemSelector` was evaluated.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_cause_names_the_event_the_map_state_itself_was_entered_at() {
    // (case, the items the state iterates)
    let rows: [(&str, Value); 4] = [
        ("the first item, with no iteration before it", json!(["two", 4, 6])),
        ("the second item", json!([4, "two", 6])),
        ("the third item", json!([4, 6, "two"])),
        ("the last of four items", json!([4, 6, 8, "two"])),
    ];

    let emulator = Emulator::new();
    let mut started = Vec::with_capacity(rows.len());
    for (index, (_, items)) in rows.iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("selector-entry-{index}"),
            // No catcher names the failure, so the execution ends on it and its own cause
            // is what the state reported.
            &definition(&["ItemBroke"]),
        )
        .await;
        let input = json!({ "items": items }).to_string();
        started.push(start_execution(&emulator, &machine, &format!("run-{index}"), &input).await);
    }

    for ((case, _), execution) in rows.iter().zip(started) {
        let described = settled_execution(&emulator, case, &execution).await;
        // The event the history records the state's own entry at, which the cause must
        // name: the only pointer from the failure back into the history.
        let events = history(&emulator, &execution, json!({})).await;
        let entered = events
            .iter()
            .find(|event| event.get("type").and_then(Value::as_str) == Some(MAP_STATE_ENTERED))
            .and_then(|event| event.get("id").and_then(Value::as_i64))
            .unwrap_or_else(|| panic!("case {case:?}: expected a {MAP_STATE_ENTERED} event"));
        let expected = diagnosed(MAP_STATE, entered, SELECTOR, SELECTOR_FIELD, ACCOUNT);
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
