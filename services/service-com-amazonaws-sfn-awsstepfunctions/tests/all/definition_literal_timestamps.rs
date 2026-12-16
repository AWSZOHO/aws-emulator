// SPDX-License-Identifier: CC0-1.0

//! What the Amazon States Language admits at a field whose value it declares as a LITERAL
//! instant: an RFC3339 timestamp, and nothing else.
//!
//! Driven end to end over this service's own wire protocol through the production router,
//! so what is asserted is what a signed SDK request observes — the `diagnostics[]`
//! `ValidateStateMachineDefinition` reports and the refusal `CreateStateMachine` answers
//! for the SAME definition, which cannot disagree because one walk answers both.
//!
//! The rule under test, over a table whose rows differ along the FIELD the instant is
//! written at and along the TEXT written there, rather than along one definition:
//!
//! 1. a field the language declares as a literal instant — a `Wait` state's `Timestamp`,
//!    and the operand of each timestamp comparator of a `Choice` rule — carrying text that
//!    denotes no instant is `FAIL` with one `SCHEMA_VALIDATION_FAILED` ERROR at that
//!    field, and `CreateStateMachine` refuses the same definition;
//! 2. an instant the profile admits is accepted at every one of those fields, a numeric
//!    UTC offset included, so the rule is about the TEXT and not about the field;
//! 3. the `*Path` form of the same field reads its instant from the state's data and the
//!    JSONata form evaluates to one, so neither is judged as a literal at all.
//!
//! The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`) is the one
//! `state_machine_lifecycle` builds and the validation readers are
//! `definition_validation`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::{
    COMPARISON_OPERATORS, NOT_AN_RFC3339_TIMESTAMP_MESSAGE, SCHEMA_VALIDATION_FAILED,
};
use service_com_amazonaws_sfn_awsstepfunctions::state::{
    INVALID_STATE_MACHINE_DEFINITION, SEVERITY_ERROR, VALIDATION_RESULT_FAIL,
    VALIDATION_RESULT_OK,
};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

/// The comparison operators of a `Choice` rule whose operand the language declares as a
/// literal instant: the timestamp family, without the `*Path` form of each.
///
/// The catalog is the Amazon States Language's own ("Choice Rules": the timestamp
/// comparators), and every name in it is checked against the operator set the service
/// carries ([`COMPARISON_OPERATORS`]) by the first test below, so a name misspelled here
/// is reported rather than silently skipped. `TimestampGreaterThanEquals` is the entry the
/// issue this suite was written for did not cite.
const TIMESTAMP_COMPARATORS: &[&str] = &[
    "TimestampEquals",
    "TimestampGreaterThan",
    "TimestampGreaterThanEquals",
    "TimestampLessThan",
    "TimestampLessThanEquals",
];

/// Text the RFC3339 profile ADMITS: the instant as UTC, the same instant written at a
/// numeric offset, and one carrying a fraction of a second.
const INSTANTS: &[&str] = &[
    "2024-01-01T00:00:00Z",
    "2024-03-01T14:00:00+02:00",
    "2024-03-01T12:00:00.250Z",
];

/// Text that denotes NO instant: a date with no time, a date-time with no offset, the
/// variable shorthand a definition would have to write as the `*Path` form instead, text
/// that is no date at all, nothing at all, and the embedded-expression form, which is the
/// literal it is written as everywhere the query language is JSONPath (the language's own
/// default) — the complement of the JSONata row the control below carries.
const NOT_INSTANTS: &[&str] = &[
    "2024-11-22",
    "2024-11-22T10:15:00",
    "$myvar",
    "yesterday",
    "",
    "{% $states.input.at %}",
];

/// A definition whose `Wait` state waits until the instant `written`.
fn waiting(written: &str) -> Value {
    json!({
        "StartAt": "W",
        "States": {
            "W": { "Type": "Wait", "Timestamp": written, "Next": "Done" },
            "Done": { "Type": "Succeed" },
        },
    })
}

/// A definition whose `Choice` rule tests `$.at` with `comparator` against `written`.
fn choosing(comparator: &str, written: &str) -> Value {
    json!({
        "StartAt": "C",
        "States": {
            "C": {
                "Type": "Choice",
                "Choices": [{ "Variable": "$.at", comparator: written, "Next": "Done" }],
                "Default": "Done",
            },
            "Done": { "Type": "Succeed" },
        },
    })
}

/// Every position a definition writes a literal instant at: the definition built around
/// one piece of text, and the pointer of the field that carries it.
fn positions(written: &str) -> Vec<(String, Value, String)> {
    let mut at = vec![(
        "a Wait state's Timestamp".to_string(),
        waiting(written),
        "/States/W/Timestamp".to_string(),
    )];
    for comparator in TIMESTAMP_COMPARATORS.iter().copied() {
        at.push((
            format!("a Choice rule's {comparator}"),
            choosing(comparator, written),
            format!("/States/C/Choices[0]/{comparator}"),
        ));
    }
    at
}

/// Every diagnostic a validation of `definition` reported, as
/// `(severity, code, message, location)`, beside the result it reported.
async fn reported(
    emulator: &Emulator,
    case: &str,
    definition: &Value,
) -> (String, Vec<(String, String, String, String)>) {
    let body = validate(emulator, case, &json!({ "definition": definition.to_string() })).await;
    let found = diagnostics(&body)
        .iter()
        .map(|found| {
            (
                string(found, "severity"),
                string(found, "code"),
                string(found, "message"),
                string(found, "location"),
            )
        })
        .collect();
    (result_of(&body).to_string(), found)
}

/// What `CreateStateMachine` answers for `definition`, as `(status, code, message)`.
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

/// Text denoting no instant is reported at the field that carries it, at every field the
/// language declares a literal instant at, and the create of the same definition is
/// refused with that diagnostic.
#[tokio::test]
async fn text_that_denotes_no_instant_is_reported_at_the_field_that_carries_it() {
    let emulator = Emulator::new();
    // The catalog this suite spans is the service's own operator set, so a comparator
    // named here that the service does not carry would be judged as nothing at all.
    for comparator in TIMESTAMP_COMPARATORS {
        assert!(
            COMPARISON_OPERATORS.contains(comparator),
            "case {comparator:?}: expected the comparator to be one the service carries, got \
             {COMPARISON_OPERATORS:?}"
        );
    }

    let mut index = 0;
    for written in NOT_INSTANTS.iter().copied() {
        for (field, definition, location) in positions(written) {
            let case = format!("{field} carrying {written:?}");
            let (result, found) = reported(&emulator, &case, &definition).await;
            assert_eq!(
                result, VALIDATION_RESULT_FAIL,
                "case {case:?}: expected the definition to fail verification, got {found:?}"
            );
            assert_eq!(
                found,
                vec![(
                    SEVERITY_ERROR.to_string(),
                    SCHEMA_VALIDATION_FAILED.to_string(),
                    NOT_AN_RFC3339_TIMESTAMP_MESSAGE.to_string(),
                    location.clone(),
                )],
                "case {case:?}: expected the one timestamp diagnostic at {location:?}, got \
                 {found:?}"
            );

            index += 1;
            let (status, code, message) =
                created(&emulator, &format!("no-instant-{index}"), &definition).await;
            assert_eq!(
                (status, code.as_str()),
                (400, "InvalidDefinition"),
                "case {case:?}: expected 400 InvalidDefinition, got {status} {code} with \
                 {message:?}"
            );
            let subject = format!(
                "{INVALID_STATE_MACHINE_DEFINITION}: \
                 '{SCHEMA_VALIDATION_FAILED}: {NOT_AN_RFC3339_TIMESTAMP_MESSAGE} at {location}'"
            );
            assert_eq!(
                message, subject,
                "case {case:?}: expected the refusal {subject:?}, got {message:?}"
            );
        }
    }
}

/// An instant the profile admits is accepted at every one of those fields, and so is the
/// `*Path` form that reads one out of the state's data and the JSONata expression that
/// evaluates to one.
#[tokio::test]
async fn an_instant_the_profile_admits_is_accepted_wherever_one_is_written() {
    let emulator = Emulator::new();

    for written in INSTANTS.iter().copied() {
        for (field, definition, _) in positions(written) {
            let case = format!("{field} carrying {written:?}");
            let (result, found) = reported(&emulator, &case, &definition).await;
            assert_eq!(
                (result.as_str(), found.len()),
                (VALIDATION_RESULT_OK, 0),
                "case {case:?}: expected the instant to verify, got {found:?}"
            );
        }
    }

    // The other two forms the same instant is written in: the `*Path` member that selects
    // it from the state's data, and the JSONata expression that evaluates to it. Neither
    // is a literal, so neither is read as one — whatever text it carries.
    //
    // The JSONata form is admitted only where the state machine's query language says the
    // field holds an expression; the complement — the same text in a JSONPath definition,
    // where it is the literal it is written as — is the last row of the table above.
    let others: Vec<(&str, Value)> = vec![
        (
            "a Wait state's TimestampPath",
            json!({
                "StartAt": "W",
                "States": {
                    "W": { "Type": "Wait", "TimestampPath": "$.at", "Next": "Done" },
                    "Done": { "Type": "Succeed" },
                },
            }),
        ),
        (
            "a Choice rule's TimestampEqualsPath",
            json!({
                "StartAt": "C",
                "States": {
                    "C": {
                        "Type": "Choice",
                        "Choices": [{
                            "Variable": "$.at",
                            "TimestampEqualsPath": "$.deadline",
                            "Next": "Done",
                        }],
                        "Default": "Done",
                    },
                    "Done": { "Type": "Succeed" },
                },
            }),
        ),
        (
            "a JSONata Wait state's Timestamp",
            json!({
                "QueryLanguage": "JSONata",
                "StartAt": "W",
                "States": {
                    "W": { "Type": "Wait", "Timestamp": "{% $states.input.at %}", "Next": "Done" },
                    "Done": { "Type": "Succeed" },
                },
            }),
        ),
    ];
    for (case, definition) in others {
        let (result, found) = reported(&emulator, case, &definition).await;
        assert_eq!(
            (result.as_str(), found.len()),
            (VALIDATION_RESULT_OK, 0),
            "case {case:?}: expected the read form to verify, got {found:?}"
        );
    }
}
