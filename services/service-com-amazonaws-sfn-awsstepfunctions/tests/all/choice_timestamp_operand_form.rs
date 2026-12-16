// SPDX-License-Identifier: CC0-1.0

//! What a `Choice` rule may write as the operand of a comparator of the TIMESTAMP family
//! that names no path, judged where the definition is submitted.
//!
//! RULE: the Amazon States Language reads the operand of a timestamp comparator written
//! without the `Path` suffix as the instant ITSELF, and a timestamp of the language "MUST
//! conform to the RFC3339 profile of ISO 8601" — so text outside that profile (the
//! shorthand a variable is read by, a path into the data, a date with no time, a word)
//! names no instant for any execution's data and the rule could never hold. Such a
//! definition is a defect of the language's schema: `ValidateStateMachineDefinition`
//! reports `FAIL` (HTTP 200 — a rejected definition is reported in the body) with one
//! ERROR diagnostic carrying the schema code, the fixed sentence such a value is worded
//! with and the JSON path of the comparator that carries it, and `CreateStateMachine`
//! refuses the same definition with that same subject. A rule that means to take its
//! operand FROM the data writes the `<Comparator>Path` form, where a path and the
//! variable shorthand are served.
//!
//! The rows span what the rule generalises over: WHICH comparator of the family carries
//! the operand (all five of them), the FORM the text takes, and WHERE the rule sits — its
//! position in the state's `Choices`, nesting under `And`, `Or` and `Not`, the name of the
//! `Choice` state, and a state machine nested in a `Map`'s item processor — which together
//! are the whole of the `/States/<StateName>/Choices[<index>]/<ComparatorName>` place the
//! diagnostic states. The controls are what such an operand MAY carry (the profile's own
//! forms: UTC, a positive and a negative offset, fractional seconds) and the `*Path` form
//! of the same comparators, which the rule leaves alone.
//!
//! Driven end to end over this service's own wire protocol through the production router.
//! The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`) is the one
//! `state_machine_lifecycle` builds and the validation readers are
//! `definition_validation`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::{
    NOT_AN_RFC3339_TIMESTAMP_MESSAGE, SCHEMA_VALIDATION_FAILED,
};
use service_com_amazonaws_sfn_awsstepfunctions::state::{
    INVALID_STATE_MACHINE_DEFINITION, SEVERITY_ERROR, VALIDATION_RESULT_FAIL, VALIDATION_RESULT_OK,
};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

/// The whole message `CreateStateMachine` refuses such a definition with: the service's
/// envelope over the one subject the broken schema earns, at `location`.
fn refusal(location: &str) -> String {
    format!(
        "{INVALID_STATE_MACHINE_DEFINITION}: \
         '{SCHEMA_VALIDATION_FAILED}: {NOT_AN_RFC3339_TIMESTAMP_MESSAGE} at {location}'"
    )
}

/// Every reported diagnostic as the quadruple this suite states: severity, code, location
/// and message.
fn reported(body: &Value) -> Vec<(String, String, String, String)> {
    diagnostics(body)
        .iter()
        .map(|found| {
            (
                string(found, "severity"),
                string(found, "code"),
                string(found, "location"),
                string(found, "message"),
            )
        })
        .collect()
}

/// The subject such an operand earns at `location`.
fn subject(location: &str) -> (String, String, String, String) {
    (
        SEVERITY_ERROR.to_string(),
        SCHEMA_VALIDATION_FAILED.to_string(),
        location.to_string(),
        NOT_AN_RFC3339_TIMESTAMP_MESSAGE.to_string(),
    )
}

/// A definition whose `Choice` state `Decide` holds `rules`, reached from a state that
/// ASSIGNS the variable the `*Path` controls name — so a row naming it is no undefined
/// read and the only problem a definition carries is the one under test.
fn deciding(rules: Value) -> Value {
    json!({
        "StartAt": "Keep",
        "States": {
            "Keep": {
                "Type": "Pass",
                "Assign": { "tsVar": "2024-01-01T00:00:00Z" },
                "Next": "Decide",
            },
            "Decide": { "Type": "Choice", "Choices": rules, "Default": "Done" },
            "Done": { "Type": "Pass", "End": true },
        },
    })
}

/// One `Choice` rule testing `$.ts` with `comparator` against `operand`.
fn rule(comparator: &str, operand: &str) -> Value {
    let mut written = serde_json::Map::new();
    written.insert("Variable".to_string(), json!("$.ts"));
    written.insert(comparator.to_string(), json!(operand));
    written.insert("Next".to_string(), json!("Done"));
    Value::Object(written)
}

/// What `ValidateStateMachineDefinition` reports for `definition`, read with the default
/// severity — the one that reports errors alone, so what a row asserts is the ERRORS the
/// definition carries.
async fn validated(emulator: &Emulator, case: &str, definition: &Value) -> Value {
    validate(
        emulator,
        case,
        &json!({ "definition": definition.to_string() }),
    )
    .await
}

/// What `CreateStateMachine` answers for `definition`: the status, the error code and the
/// message.
async fn created(emulator: &Emulator, name: &str, definition: &Value) -> (u16, String, String) {
    let (status, answered) = emulator
        .call(
            "CreateStateMachine",
            &json!({
                "name": name,
                "definition": definition.to_string(),
                "roleArn": ROLE_ARN,
            }),
        )
        .await;
    let message = match status {
        200 => String::new(),
        _ => string(&answered, "message"),
    };
    (status, error_code(&answered), message)
}

/// Every comparator of the family that reads its operand as an instant written out, each
/// carrying one FORM of text that denotes none.
///
/// Source for the comparator names: the language's "Choice Rules", whose timestamp family
/// is the five comparisons `Equals`, `LessThan`, `LessThanEquals`, `GreaterThan` and
/// `GreaterThanEquals`, each beside the `*Path` form that reads its operand from the data.
/// The forms are the ways a definition writes text where an instant belongs: the shorthand
/// a variable is read by (the recorded one), a path into the state's data, a date with no
/// time of day, a date and time with no offset, text that is no date at all, and no text
/// at all.
fn operands_that_name_no_instant() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        (
            "the shorthand a variable is read by",
            "TimestampEquals",
            "$myvar",
        ),
        ("a path into the state's data", "TimestampLessThan", "$.ts"),
        (
            "a date with no time of day",
            "TimestampGreaterThan",
            "2024-01-01",
        ),
        (
            "a date and time with no offset",
            "TimestampLessThanEquals",
            "2024-01-01T00:00:00",
        ),
        (
            "text that is no date at all",
            "TimestampGreaterThanEquals",
            "yesterday",
        ),
        ("no text at all", "TimestampEquals", ""),
        (
            "an instant with the segments transposed",
            "TimestampLessThan",
            "01-01-2024T00:00:00Z",
        ),
    ]
}

/// A timestamp comparator whose operand is not a literal RFC3339 instant breaks the
/// schema, whichever comparator of the family carries it and whatever form the text takes:
/// the validation fails with that one subject at the comparator, and the create refuses the
/// same definition with it.
#[tokio::test]
async fn an_operand_that_names_no_instant_breaks_the_schema() {
    let emulator = Emulator::new();
    for (index, (case, comparator, operand)) in
        operands_that_name_no_instant().into_iter().enumerate()
    {
        let case = format!("{case} at {comparator}");
        let case = case.as_str();
        let definition = deciding(json!([rule(comparator, operand)]));
        let body = validated(&emulator, case, &definition).await;
        assert_eq!(
            result_of(&body),
            VALIDATION_RESULT_FAIL,
            "case {case:?}: expected {VALIDATION_RESULT_FAIL}, got {body:?}"
        );
        let location = format!("/States/Decide/Choices[0]/{comparator}");
        let expected = vec![subject(&location)];
        assert_eq!(
            reported(&body),
            expected,
            "case {case:?}: expected exactly {expected:?}, got {:?}",
            reported(&body)
        );

        let (status, code, message) =
            created(&emulator, &format!("no-instant-{index}"), &definition).await;
        let refused = refusal(&location);
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected 400 InvalidDefinition, got {status} {code} with {message:?}"
        );
        assert_eq!(
            message, refused,
            "case {case:?}: expected the message {refused:?}, got {message:?}"
        );
    }
}

/// WHERE the rule sits is the only variable part of the place the subject is stated at: the
/// state's name, the position of the rule in that state's `Choices`, the members that nest
/// rules of their own, and the machine the state belongs to.
#[tokio::test]
async fn the_place_names_the_state_the_position_and_the_comparator() {
    // (case, the definition, the place the subject must be stated at)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "the first rule of the state's own Choices",
            deciding(json!([rule("TimestampEquals", "$myvar")])),
            "/States/Decide/Choices[0]/TimestampEquals",
        ),
        (
            "a later rule of the same array",
            deciding(json!([
                rule("TimestampEquals", "2024-01-01T00:00:00Z"),
                rule("TimestampLessThan", "noon"),
            ])),
            "/States/Decide/Choices[1]/TimestampLessThan",
        ),
        (
            "a rule nested under And",
            deciding(json!([{
                "And": [
                    { "Variable": "$.ts", "TimestampGreaterThan": "2024-01-01T00:00:00Z" },
                    { "Variable": "$.ts", "TimestampLessThanEquals": "$myvar" },
                ],
                "Next": "Done",
            }])),
            "/States/Decide/Choices[0]/And[1]/TimestampLessThanEquals",
        ),
        (
            "a rule nested under Or",
            deciding(json!([{
                "Or": [{ "Variable": "$.ts", "TimestampEquals": "2024-13-01T00:00:00Z" }],
                "Next": "Done",
            }])),
            "/States/Decide/Choices[0]/Or[0]/TimestampEquals",
        ),
        (
            "the single rule Not negates",
            deciding(json!([{
                "Not": { "Variable": "$.ts", "TimestampGreaterThanEquals": "$.since" },
                "Next": "Done",
            }])),
            "/States/Decide/Choices[0]/Not/TimestampGreaterThanEquals",
        ),
        (
            "a Choice state under another name",
            json!({
                "StartAt": "Gate",
                "States": {
                    "Gate": {
                        "Type": "Choice",
                        "Choices": [rule("TimestampEquals", "$myvar")],
                        "Default": "Done",
                    },
                    "Done": { "Type": "Pass", "End": true },
                },
            }),
            "/States/Gate/Choices[0]/TimestampEquals",
        ),
        (
            "a Choice state of a Map's item processor",
            json!({
                "StartAt": "Each",
                "States": {
                    "Each": {
                        "Type": "Map",
                        "ItemProcessor": {
                            "StartAt": "Item",
                            "States": {
                                "Item": {
                                    "Type": "Choice",
                                    "Choices": [rule("TimestampLessThan", "$myvar")],
                                    "Default": "Done",
                                },
                                "Done": { "Type": "Pass", "End": true },
                            },
                        },
                        "End": true,
                    },
                },
            }),
            "/States/Each/ItemProcessor/States/Item/Choices[0]/TimestampLessThan",
        ),
    ];

    let emulator = Emulator::new();
    for (case, definition, location) in rows {
        let body = validated(&emulator, case, &definition).await;
        assert_eq!(
            result_of(&body),
            VALIDATION_RESULT_FAIL,
            "case {case:?}: expected {VALIDATION_RESULT_FAIL}, got {body:?}"
        );
        let expected = vec![subject(location)];
        assert_eq!(
            reported(&body),
            expected,
            "case {case:?}: expected exactly {expected:?}, got {:?}",
            reported(&body)
        );
    }
}

/// The control: an operand the profile admits is served, and so is a path — and the
/// variable shorthand with it — at the `*Path` form of the same comparators, which is where
/// the language reads the operand from the data.
///
/// The offsets and the fractional second are the profile's own forms
/// (`2024-03-01T12:00:00Z`, `+01:00`, `-04:00`, `.123`), so each is an instant such an
/// operand may be written as.
#[tokio::test]
async fn an_instant_the_profile_admits_is_served() {
    // (case, the rules the Choice state holds)
    let rows: Vec<(&str, Value)> = vec![
        (
            "the recorded literal, in UTC",
            json!([rule("TimestampEquals", "2024-01-01T00:00:00Z")]),
        ),
        (
            "an instant with a positive offset",
            json!([rule("TimestampLessThan", "2024-03-01T13:00:00+01:00")]),
        ),
        (
            "an instant with a negative offset",
            json!([rule("TimestampGreaterThan", "2024-03-01T08:00:00-04:00")]),
        ),
        (
            "an instant carrying a fractional second",
            json!([rule("TimestampLessThanEquals", "2024-03-01T12:00:00.123Z")]),
        ),
        (
            "the earliest and the latest a year may be written as",
            json!([
                rule("TimestampGreaterThanEquals", "0001-01-01T00:00:00Z"),
                rule("TimestampLessThanEquals", "9999-12-31T23:59:59Z"),
            ]),
        ),
        (
            "a path at the Path form of the comparator",
            json!([rule("TimestampEqualsPath", "$.since")]),
        ),
        (
            "the variable shorthand at the Path form",
            json!([rule("TimestampLessThanPath", "$tsVar")]),
        ),
        (
            "the context object at the Path form",
            json!([rule("TimestampGreaterThanPath", "$$.Execution.StartTime")]),
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, rules)) in rows.into_iter().enumerate() {
        let definition = deciding(rules);
        let body = validated(&emulator, case, &definition).await;
        assert_eq!(
            (result_of(&body), reported(&body).len()),
            (VALIDATION_RESULT_OK, 0),
            "case {case:?}: expected a clean verification, got {body:?}"
        );

        let (status, code, message) =
            created(&emulator, &format!("an-instant-{index}"), &definition).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the definition to be served, got {status} {code} with \
             {message:?}"
        );
    }
}
