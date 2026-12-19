// SPDX-License-Identifier: CC0-1.0

//! What the VALUE of a reference field (a member whose name ends in `.$`) may be: a
//! JSONPath, or an intrinsic-function call that reads as a CALL.
//!
//! The rule under test: a reference field's value is evaluated, so it is either a path
//! or an invocation written as `States.<Name>(<arguments>)` — a named function, an
//! argument list that opens and closes, and quoting that terminates. Text that only
//! opens with an intrinsic's prefix without reading as a call of one could never be
//! evaluated, whatever data a run reaches it with, so it is reported where the
//! definition is SUBMITTED: `ValidateStateMachineDefinition` answers 200 with `result`
//! `FAIL` and one `SCHEMA_VALIDATION_FAILED` error naming the field, and
//! `CreateStateMachine` refuses the same definition.
//!
//! What a definition is judged by here is only what holds whatever the data turns out to
//! be: whether the function NAME is one this service carries, and whether it was handed
//! the arguments that function takes, is what evaluating it answers
//! (`tests/all/intrinsic_argument_rules.rs`).
//!
//! The harness (`Emulator`, `error_code`, `string`) is `state_machine_lifecycle`'s and
//! the validation reader is `definition_validation`'s; `tests/all/main.rs` picks this
//! file up, so both are reached through `crate::<sibling>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::SCHEMA_VALIDATION_FAILED;
use service_com_amazonaws_sfn_awsstepfunctions::state::{
    SEVERITY_ERROR, VALIDATION_RESULT_FAIL, VALIDATION_RESULT_OK,
};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

/// One definition: a single `Pass` state whose `Parameters` bind `field` to `written`.
///
/// The state's name and the field's name are the two variable parts of what a refusal
/// says, so each row chooses both.
fn one_reference_field(state: &str, field: &str, written: &Value) -> String {
    json!({
        "StartAt": state,
        "States": {
            state: {
                "Type": "Pass",
                "Parameters": { field: written },
                "End": true,
            },
        },
    })
    .to_string()
}

/// What a refusal states about a reference field whose value is neither of the two
/// forms: the sentence, with the submitted field's own name in it.
fn expected_message(field: &str) -> String {
    format!(
        "The value for the field '{field}' must be a valid JSONPath or a valid intrinsic function \
         call"
    )
}

/// What `CreateStateMachine` answers for `definition`: the status, the error code and the
/// message.
async fn created(emulator: &Emulator, name: &str, definition: &str) -> (u16, String, String) {
    let (status, answered) = emulator
        .call(
            "CreateStateMachine",
            &json!({ "name": name, "definition": definition, "roleArn": ROLE_ARN }),
        )
        .await;
    let message = match status {
        200 => String::new(),
        _ => string(&answered, "message"),
    };
    (status, error_code(&answered), message)
}

/// Text that opens with an intrinsic's prefix without reading as a call of one is
/// reported, naming the field that holds it and the node whose schema failed.
///
/// The rows differ along WHAT about the text stops it reading as a call — an argument
/// list that is never opened, one that is never closed, a quoted string that never ends,
/// a parenthesis closed once too often, a prefix with no function name after it — and
/// along the state name and the field name the diagnostic takes from the submitted
/// definition.
#[tokio::test]
async fn text_that_is_no_intrinsic_call_is_reported_against_the_field_that_holds_it() {
    // (case, the state's name, the field's name, what the field holds)
    let rows: Vec<(&str, &str, &str, Value)> = vec![
        (
            "an argument list that is never closed",
            "TaskState",
            "msg.$",
            json!("States.Format('Hello {}'"),
        ),
        (
            "an argument list that is never closed, after an argument",
            "Build",
            "made.$",
            json!("States.Array(1, 2"),
        ),
        (
            "a quoted string that never ends",
            "Greet",
            "line.$",
            json!("States.Format('still going)"),
        ),
        (
            "no argument list at all",
            "Bare",
            "out.$",
            json!("States.Format"),
        ),
        (
            "a parenthesis closed once too often",
            "Extra",
            "x.$",
            json!("States.Array(1))"),
        ),
        (
            "the prefix with no function name after it",
            "Nameless",
            "y.$",
            json!("States.(1)"),
        ),
        (
            "a nested invocation that is never closed",
            "Nested",
            "deep.$",
            json!("States.Array(States.Format('{}', $.n)"),
        ),
    ];

    let emulator = Emulator::new();
    for (index, (case, state, field, written)) in rows.iter().enumerate() {
        let definition = one_reference_field(state, field, written);
        let validated = validate(
            &emulator,
            case,
            &json!({ "definition": definition, "severity": SEVERITY_ERROR }),
        )
        .await;
        assert_eq!(
            result_of(&validated),
            VALIDATION_RESULT_FAIL,
            "case {case:?}: expected {VALIDATION_RESULT_FAIL}, got {validated:?}"
        );
        let found = diagnostics(&validated);
        assert_eq!(
            found.len(),
            1,
            "case {case:?}: expected exactly one diagnostic, got {found:?}"
        );
        let reported = (
            string(&found[0], "severity"),
            string(&found[0], "code"),
            string(&found[0], "message"),
            string(&found[0], "location"),
        );
        let expected = (
            SEVERITY_ERROR.to_string(),
            SCHEMA_VALIDATION_FAILED.to_string(),
            expected_message(field),
            format!("/States/{state}/Parameters"),
        );
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the diagnostic {expected:?}, got {reported:?}"
        );
        assert_eq!(
            validated.get("truncated").and_then(Value::as_bool),
            Some(false),
            "case {case:?}: one diagnostic is not a truncated list, got {validated:?}"
        );

        // And what this operation reports is what creating a state machine with the same
        // definition does: "the result value will be OK when your workflow definition can
        // be successfully created or updated".
        let (status, code, message) =
            created(&emulator, &format!("no-call-{index}"), &definition).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected 400 InvalidDefinition, got {status} {code} with {message:?}"
        );
        assert!(
            message.contains(&expected_message(field)),
            "case {case:?}: expected a refusal stating {:?}, got {message:?}",
            expected_message(field)
        );
    }
}

/// A reference field holding either of the two forms the language evaluates validates
/// clean, and a state machine is created with it.
///
/// The rows differ along the form (a path into the data, a path into the context object,
/// an invocation) and, for an invocation, along what makes its text a call: no arguments
/// at all, arguments of several forms, a nested invocation, and a quoted string carrying
/// the very marks that would otherwise unbalance it.
#[tokio::test]
async fn a_reference_field_holding_a_path_or_a_call_validates_clean() {
    // (case, what the field holds)
    let rows: Vec<(&str, Value)> = vec![
        (
            "an invocation of the recorded shape",
            json!("States.Format('Hello {}', $.name)"),
        ),
        ("an invocation with no arguments", json!("States.UUID()")),
        (
            "an invocation nested inside another",
            json!("States.Array(States.Format('{}', $.n))"),
        ),
        (
            "a quoted argument carrying an unbalanced parenthesis",
            json!("States.Format('oops :)')"),
        ),
        (
            "a quoted argument carrying the format braces",
            json!(r"States.Format('\{\}')"),
        ),
        ("a path into the state's data", json!("$.name")),
        ("a path into the context object", json!("$$.Execution.Name")),
    ];

    let emulator = Emulator::new();
    for (index, (case, written)) in rows.iter().enumerate() {
        let definition = one_reference_field("TaskState", "msg.$", written);
        let validated = validate(
            &emulator,
            case,
            &json!({ "definition": definition, "severity": SEVERITY_ERROR }),
        )
        .await;
        assert_eq!(
            (result_of(&validated), diagnostics(&validated).len()),
            (VALIDATION_RESULT_OK, 0),
            "case {case:?}: expected {VALIDATION_RESULT_OK} with no diagnostics, got {validated:?}"
        );
        let (status, code, message) =
            created(&emulator, &format!("a-call-{index}"), &definition).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from CreateStateMachine, got {status} {code} with \
             {message:?}"
        );
    }
}
