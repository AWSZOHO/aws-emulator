// SPDX-License-Identifier: CC0-1.0

//! What an `aws:executeScript` step reports as its WHOLE answer: the `OutputPayload` output.
//!
//! RULE under test: **a script step's answer is the ONE document whose `Payload` member is the
//! value the handler RETURNED — `$.Payload…` is what such a step's selectors read and what a
//! later step reading this output parses — so `OutputPayload` carries that document, written
//! with no whitespace between its JSON tokens and with the handler's own member order and
//! number spellings kept.**
//!
//! The rows differ along what the rule generalises over: the JSON class the handler returns
//! (object, nested object, list, string, number, boolean, null), how many members it carries
//! and in which order, and how its numbers are spelled — the recorded unit's object of resolved
//! system variables is one row of it.
//!
//! Every call goes through the front door a client uses, through this crate's shared automation
//! helpers ([`crate::automation_step_actions`]); the pickup the service owes a started
//! automation is reached by moving the clock through the store, never by sleeping for it.

use serde_json::{json, Value};

use crate::automation_step_actions::{at_rest, pick_up, runbook, started, step, text};
use crate::parameter_store::router_with_engine;

/// The one step every runbook below declares.
const STEP: &str = "compute";

/// The runtime its script declares.
const RUNTIME: &str = "python3.11";

/// One row: what a failing assertion calls it, the Python expression the handler returns, and
/// the JSON text that value is — the document's `Payload` member, written compact.
struct Row {
    case: &'static str,
    returns: &'static str,
    payload: &'static str,
}

/// A runbook whose only step runs `returns` as the value its handler answers with.
fn script_runbook(returns: &str, outputs: Value) -> Value {
    let mut declared = json!({
        "name": STEP,
        "action": "aws:executeScript",
        "inputs": {
            "Runtime": RUNTIME,
            "Handler": "handler",
            "Script": format!("def handler(events, context):\n    return {returns}\n"),
        },
    });
    if !outputs.as_array().cloned().unwrap_or_default().is_empty() {
        declared["outputs"] = outputs;
    }
    json!({
        "schemaVersion": "0.3",
        "description": "one script step",
        "mainSteps": [declared],
    })
}

/// A document name for one row: the case with everything `CreateDocument`'s `Name` pattern
/// (`^[a-zA-Z0-9_\-.]{3,128}$`) does not admit replaced.
fn named(case: &str) -> String {
    let case: String = case
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() {
                letter
            } else {
                '-'
            }
        })
        .collect();
    format!("Payload-{case}")
}

/// RULE: `OutputPayload` is the handler's return value wrapped in the `Payload` envelope,
/// compact and in the handler's own spelling.
#[tokio::test]
async fn a_script_step_reports_its_answer_under_the_payload_envelope() {
    let (router, engine) = router_with_engine();

    let rows: [Row; 8] = [
        Row {
            case: "an object whose members are in an order no re-serialization would keep",
            returns: "{\"zebra\": 1, \"alpha\": 2, \"middle\": 3}",
            payload: "{\"zebra\":1,\"alpha\":2,\"middle\":3}",
        },
        Row {
            case: "the resolved context an automation reads of itself",
            returns: "{\"account\": \"000000000000\", \"region\": \"us-west-2\", \
                      \"partition\": \"aws\", \"dateForm\": True}",
            payload: "{\"account\":\"000000000000\",\"region\":\"us-west-2\",\
                      \"partition\":\"aws\",\"dateForm\":true}",
        },
        Row {
            case: "a nested object",
            returns: "{\"outer\": {\"inner\": [1, 2], \"flag\": False}}",
            payload: "{\"outer\":{\"inner\":[1,2],\"flag\":false}}",
        },
        Row {
            case: "an empty object",
            returns: "{}",
            payload: "{}",
        },
        Row {
            case: "a list",
            returns: "[\"a\", \"b\", \"c\"]",
            payload: "[\"a\",\"b\",\"c\"]",
        },
        Row {
            case: "a string",
            returns: "\"answered\"",
            payload: "\"answered\"",
        },
        Row {
            case: "a number",
            returns: "17",
            payload: "17",
        },
        Row {
            case: "nothing at all",
            returns: "None",
            payload: "null",
        },
    ];

    for Row {
        case,
        returns,
        payload,
    } in rows
    {
        let name = named(case);
        runbook(&router, &name, &script_runbook(returns, json!([]))).await;
        let id = started(&router, case, &json!({"DocumentName": name})).await;
        pick_up(&engine);
        let execution = at_rest(&router, case, &id).await;
        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            "Success",
            "case {case:?}: expected the script step to run, got {execution}"
        );

        let reported = step(&execution, STEP);
        let actual = reported["Outputs"]["OutputPayload"][0]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let expected = format!("{{\"Payload\":{payload}}}");
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        // The text IS one JSON document, whose only member is the answer: a client that
        // parses the output and reads `.Payload` finds what the handler returned.
        let parsed: Value = ::serde_json::from_str(&actual)
            .unwrap_or_else(|why| panic!("case {case:?}: expected a JSON document, got {why}"));
        assert_eq!(
            parsed,
            json!({
                "Payload": ::serde_json::from_str::<Value>(payload)
                    .expect("the row's payload is JSON"),
            }),
            "case {case:?}: expected the answer under Payload alone, got {parsed}"
        );
    }
}

/// RULE, the selector half: the document the step answers with is the one its declared outputs
/// are selected out of, so `$.Payload.<key>` reports what the handler put at `<key>` — the same
/// envelope `OutputPayload` carries.
///
/// The rows differ along the member selected and the type it is declared with.
#[tokio::test]
async fn a_declared_output_selects_out_of_the_same_payload_envelope() {
    let (router, engine) = router_with_engine();
    let case = "a step selecting two members of its answer";
    let name = named(case);
    runbook(
        &router,
        &name,
        &script_runbook(
            "{\"zebra\": \"last\", \"alpha\": \"first\", \"count\": 2}",
            json!([
                {"Name": "zebra", "Selector": "$.Payload.zebra", "Type": "String"},
                {"Name": "count", "Selector": "$.Payload.count", "Type": "Integer"},
            ]),
        ),
    )
    .await;

    let id = started(&router, case, &json!({"DocumentName": name})).await;
    pick_up(&engine);
    let execution = at_rest(&router, case, &id).await;
    assert_eq!(
        text(&execution, "AutomationExecutionStatus"),
        "Success",
        "case {case:?}: expected the script step to run, got {execution}"
    );
    let reported = step(&execution, STEP);
    for (output, value) in [("zebra", json!(["last"])), ("count", json!(["2"]))] {
        assert_eq!(
            reported["Outputs"][output], value,
            "case {case:?}: expected the output {output} to be {value}, got {reported}"
        );
    }
    assert_eq!(
        reported["Outputs"]["OutputPayload"][0],
        json!("{\"Payload\":{\"zebra\":\"last\",\"alpha\":\"first\",\"count\":2}}"),
        "case {case:?}: expected the whole answer beside the selected outputs, got {reported}"
    );
}
