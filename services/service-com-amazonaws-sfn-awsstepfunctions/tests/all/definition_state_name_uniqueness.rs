// SPDX-License-Identifier: CC0-1.0

//! What the Amazon States Language requires of a state NAME across a whole definition:
//! "state names must be unique within the scope of the whole state machine", so a name a
//! second state machine of the definition declares names two states of one workflow.
//!
//! Driven end to end over this service's own wire protocol through the production router,
//! so what is asserted is what a signed SDK request observes — the `diagnostics[]`
//! `ValidateStateMachineDefinition` reports and the refusal `CreateStateMachine` answers
//! for the SAME definition, which cannot disagree because one walk answers both.
//!
//! The rule under test, over a table whose rows differ along WHERE the repeated name is
//! declared rather than along one definition:
//!
//! 1. a definition declaring one name twice is `FAIL`, with one ERROR diagnostic of code
//!    `DUPLICATE_STATE_NAME` naming that name, located at the declaration that REPEATS it
//!    — the second one the definition writes, reading its machines depth first — and
//!    `CreateStateMachine` refuses the same definition, stating that diagnostic;
//! 2. the same shapes with a name apiece carry no such diagnostic and are created, so the
//!    rule is about the repeated NAME and not about nesting state machines at all.
//!
//! The harness (`Emulator`, `error_code`, `string`, `ROLE_ARN`) is the one
//! `state_machine_lifecycle` builds and the validation readers are
//! `definition_validation`'s; `tests/all/main.rs` picks this file up, so each is reached
//! through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::{
    duplicate_state_name_message, DUPLICATE_STATE_NAME,
};
use service_com_amazonaws_sfn_awsstepfunctions::state::{
    INVALID_STATE_MACHINE_DEFINITION, SEVERITY_ERROR, VALIDATION_RESULT_FAIL,
    VALIDATION_RESULT_OK,
};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

/// One row: a definition declaring one name twice, the name it repeats, where the repeat
/// is declared, and the same shape with a name apiece.
struct Row {
    case: &'static str,
    /// The definition that declares `repeated` twice.
    repeating: Value,
    /// The name declared twice.
    repeated: &'static str,
    /// The pointer of the declaration that repeats it.
    location: &'static str,
    /// The same shape, with every state named once.
    distinct: Value,
}

/// A `Pass` state going on to `next`.
fn passing(next: &str) -> Value {
    json!({ "Type": "Pass", "Next": next })
}

/// A state machine of one `Pass` state called `name`.
fn one_state_machine(name: &str) -> Value {
    json!({
        "StartAt": name,
        "States": { name: { "Type": "Pass", "End": true } },
    })
}

/// The rows: the same name declared twice at every position a definition declares a state
/// machine — a `Parallel` branch against the enclosing machine, two sibling branches, a
/// `Map` state's processor against the state that declares it, and a machine two levels
/// down — plus the depth a `Map` processor's own processor adds.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Parallel branch repeating a state of the machine around it",
            repeating: json!({
                "StartAt": "Work",
                "States": {
                    "Work": passing("Fan"),
                    "Fan": {
                        "Type": "Parallel",
                        "Branches": [one_state_machine("Work")],
                        "End": true,
                    },
                },
            }),
            repeated: "Work",
            location: "/States/Fan/Branches[0]/States/Work",
            distinct: json!({
                "StartAt": "Work",
                "States": {
                    "Work": passing("Fan"),
                    "Fan": {
                        "Type": "Parallel",
                        "Branches": [one_state_machine("InBranch")],
                        "End": true,
                    },
                },
            }),
        },
        Row {
            case: "two branches of one Parallel declaring the same name",
            repeating: json!({
                "StartAt": "Fan",
                "States": {
                    "Fan": {
                        "Type": "Parallel",
                        "Branches": [one_state_machine("Leg"), one_state_machine("Leg")],
                        "End": true,
                    },
                },
            }),
            repeated: "Leg",
            location: "/States/Fan/Branches[1]/States/Leg",
            distinct: json!({
                "StartAt": "Fan",
                "States": {
                    "Fan": {
                        "Type": "Parallel",
                        "Branches": [one_state_machine("Left"), one_state_machine("Right")],
                        "End": true,
                    },
                },
            }),
        },
        Row {
            case: "a Map processor repeating the name of the state that declares it",
            repeating: json!({
                "StartAt": "Each",
                "States": {
                    "Each": {
                        "Type": "Map",
                        "ItemProcessor": one_state_machine("Each"),
                        "End": true,
                    },
                },
            }),
            repeated: "Each",
            location: "/States/Each/ItemProcessor/States/Each",
            distinct: json!({
                "StartAt": "Each",
                "States": {
                    "Each": {
                        "Type": "Map",
                        "ItemProcessor": one_state_machine("Item"),
                        "End": true,
                    },
                },
            }),
        },
        Row {
            // The language's earlier spelling of the same member declares the same state
            // machine, so a name it repeats is the same defect.
            case: "a legacy Iterator repeating a state of the machine around it",
            repeating: json!({
                "StartAt": "Each",
                "States": {
                    "Each": {
                        "Type": "Map",
                        "Iterator": one_state_machine("Each"),
                        "End": true,
                    },
                },
            }),
            repeated: "Each",
            location: "/States/Each/Iterator/States/Each",
            distinct: json!({
                "StartAt": "Each",
                "States": {
                    "Each": {
                        "Type": "Map",
                        "Iterator": one_state_machine("Item"),
                        "End": true,
                    },
                },
            }),
        },
        Row {
            case: "a machine two levels down repeating a top-level state's name",
            repeating: json!({
                "StartAt": "Deep",
                "States": {
                    "Deep": {
                        "Type": "Parallel",
                        "Branches": [{
                            "StartAt": "Inner",
                            "States": {
                                "Inner": {
                                    "Type": "Map",
                                    "ItemProcessor": one_state_machine("Deep"),
                                    "End": true,
                                },
                            },
                        }],
                        "End": true,
                    },
                },
            }),
            repeated: "Deep",
            location: "/States/Deep/Branches[0]/States/Inner/ItemProcessor/States/Deep",
            distinct: json!({
                "StartAt": "Deep",
                "States": {
                    "Deep": {
                        "Type": "Parallel",
                        "Branches": [{
                            "StartAt": "Inner",
                            "States": {
                                "Inner": {
                                    "Type": "Map",
                                    "ItemProcessor": one_state_machine("Item"),
                                    "End": true,
                                },
                            },
                        }],
                        "End": true,
                    },
                },
            }),
        },
    ]
}

/// Every diagnostic a validation of `definition` reported, as
/// `(severity, code, message, location)`.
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

/// A definition declaring one name twice is reported FAIL with the duplicate-name
/// diagnostic at the declaration that repeats it, whichever state machine of the
/// definition declares that one.
#[tokio::test]
async fn a_name_declared_twice_is_reported_at_the_declaration_that_repeats_it() {
    let emulator = Emulator::new();

    for Row {
        case,
        repeating,
        repeated,
        location,
        distinct: _,
    } in rows()
    {
        let (result, found) = reported(&emulator, case, &repeating).await;
        assert_eq!(
            result, VALIDATION_RESULT_FAIL,
            "case {case:?}: expected the repeated name to fail verification, got {found:?}"
        );
        assert_eq!(
            found,
            vec![(
                SEVERITY_ERROR.to_string(),
                DUPLICATE_STATE_NAME.to_string(),
                duplicate_state_name_message(repeated),
                location.to_string(),
            )],
            "case {case:?}: expected the one duplicate-name diagnostic, got {found:?}"
        );
    }
}

/// The same shapes with a name apiece carry no duplicate-name diagnostic and are created,
/// so what the rule is about is the repeated NAME.
#[tokio::test]
async fn the_same_shapes_with_a_name_apiece_pass_verification() {
    let emulator = Emulator::new();

    for (index, Row { case, distinct, .. }) in rows().into_iter().enumerate() {
        let (result, found) = reported(&emulator, case, &distinct).await;
        assert_eq!(
            (result.as_str(), found.len()),
            (VALIDATION_RESULT_OK, 0),
            "case {case:?}: expected the distinct names to verify, got {found:?}"
        );
        let (status, code, message) =
            created(&emulator, &format!("distinct-names-{index}"), &distinct).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to be served, got {status} {code} with \
             {message:?}"
        );
    }
}

/// `CreateStateMachine` refuses a definition declaring one name twice, stating the
/// diagnostic the validation reports for it.
#[tokio::test]
async fn a_create_refuses_a_definition_that_declares_one_name_twice() {
    let emulator = Emulator::new();

    for (index, row) in rows().into_iter().enumerate() {
        let Row {
            case,
            repeating,
            repeated,
            location,
            distinct: _,
        } = row;
        let (status, code, message) =
            created(&emulator, &format!("repeated-names-{index}"), &repeating).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected 400 InvalidDefinition, got {status} {code} with {message:?}"
        );
        let subject = format!(
            "{INVALID_STATE_MACHINE_DEFINITION}: '{DUPLICATE_STATE_NAME}: {} at {location}'",
            duplicate_state_name_message(repeated)
        );
        assert_eq!(
            message, subject,
            "case {case:?}: expected the refusal {subject:?}, got {message:?}"
        );
    }
}
