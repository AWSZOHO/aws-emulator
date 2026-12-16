// SPDX-License-Identifier: CC0-1.0

//! What the ASL static validator reports about the fields of the language it declares
//! as ALTERNATIVES, about the members it declares as holding something, and about the
//! states a workflow can reach — driven end to end over this service's own wire
//! protocol (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`)
//! through the production router.
//!
//! The rules under test, each over a table whose rows differ along what the rule
//! generalises over rather than along the one definition that exposed it:
//!
//! 1. of a group of fields the language declares as ALTERNATIVES and requires one of,
//!    an object carries exactly one: carrying NONE earns one `SCHEMA_VALIDATION_FAILED`
//!    ERROR located at the object and naming the whole group, carrying two earns the
//!    sentence for the other side of the same rule, and carrying one earns neither;
//! 2. what `CreateStateMachine` refuses such a definition with is the diagnostic the
//!    validation reports for it, stated as the one subject of the refusal;
//! 3. a member the language declares as HOLDING something — an array of entries, a map
//!    of members — and the definition left empty earns the fixed empty-value sentence,
//!    located at the member and naming nothing else;
//! 4. a state no execution can REACH from the machine's entry point is reported,
//!    whether something names it or not;
//! 5. a figure the language BOUNDS is held to that bound wherever the schema declares
//!    it — on a state, and on an object the state carries;
//! 6. one rule of a `Choice` state states exactly one COMPARISON OPERATOR, which is the
//!    same alternative-field rule over a group of a rule rather than of a state: a rule
//!    stating several tests and a rule stating none each earn the sentence for their side
//!    of it, and a rule whose test is what it nests or the JSONata condition it carries
//!    earns neither.
//!
//! The harness (`Emulator`, `error_code`, `ROLE_ARN`) is the one `state_machine_lifecycle`
//! builds and the validation readers are `definition_validation`'s; `tests/all/main.rs`
//! is this binary's crate root, so each is reached through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::{
    COMPARISON_OPERATORS, EMPTY_VALUE_MESSAGE, MISSING_TRANSITION_TARGET,
    SCHEMA_VALIDATION_FAILED,
};
use service_com_amazonaws_sfn_awsstepfunctions::state::{
    INVALID_STATE_MACHINE_DEFINITION, SEVERITY_ERROR, VALIDATION_RESULT_FAIL, VALIDATION_RESULT_OK,
};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

/// The `Resource` a `Task` state under test names.
const RESOURCE: &str = "arn:aws:states:::aws-sdk:sts:getCallerIdentity";

/// The sentence the service states a group of alternatives an object carries NONE of
/// with: the whole group, bracketed, in the order the service lists it.
fn one_of_group(fields: &str) -> String {
    format!("This object should have only one of the following fields: [{fields}]")
}

/// The sentence the service states the other side of the same rule with: an object
/// carrying MORE than one field of the group.
fn only_one_of(fields: &str) -> String {
    format!("There should only be one of the following fields: [{fields}]")
}

/// One ERROR diagnostic as the wire reports it.
fn error_at(code: &str, message: &str, location: &str) -> Value {
    json!({
        "severity": SEVERITY_ERROR,
        "code": code,
        "message": message,
        "location": location,
    })
}

/// Every `(message, location)` pair a validation of `definition` reported.
async fn reported(emulator: &Emulator, case: &str, definition: &Value) -> Vec<(String, String)> {
    let body = validate(emulator, case, &json!({ "definition": definition.to_string() })).await;
    diagnostics(&body)
        .iter()
        .map(|found| (string(found, "message"), string(found, "location")))
        .collect()
}

/// What `CreateStateMachine` answers for `definition`, as `(status, code, message)`.
async fn created(emulator: &Emulator, name: &str, definition: &Value) -> (u16, String, String) {
    let (status, body) = emulator
        .call(
            "CreateStateMachine",
            &json!({
                "name": name,
                "definition": definition.to_string(),
                "roleArn": ROLE_ARN,
            }),
        )
        .await;
    (status, error_code(&body), string(&body, "message"))
}

/// The whole `InvalidDefinition` message states one SUBJECT per problem the walk
/// found; this is the subject such a group earns, which the refusal quotes verbatim.
fn stated_subject(message: &str, location: &str) -> String {
    format!("{SCHEMA_VALIDATION_FAILED}: {message} at {location}")
}

/// A state machine declaring the one state `state` under the name `name`, with a
/// `Succeed` state beside it for anything the state transitions to.
fn machine(name: &str, state: Value) -> Value {
    json!({
        "StartAt": name,
        "States": { name: state, "Done": { "Type": "Succeed" } },
    })
}

// ---------------------------------------------------------------------------
// Rule 1: a required group of alternatives is carried exactly once
// ---------------------------------------------------------------------------

/// One state and a group of alternatives the language requires one field of: the state
/// carrying none of the group, the state carrying two of it, and the state carrying
/// exactly one.
struct Group {
    case: &'static str,
    /// The group as the diagnostic lists it.
    fields: &'static str,
    /// The state declaring none of the group's fields.
    none: Value,
    /// The same state declaring TWO of them, which every group has: two fields that
    /// are different things to declare, and two names for one and the same thing.
    two: Value,
    /// The same state declaring exactly one, which is accepted.
    one: Value,
}

/// The groups of state fields the language requires one of, each at a state of a type
/// that declares them.
///
/// The rows differ along WHICH group is at stake — the two ways any continuing state
/// says where the execution goes, the four ways a `Wait` state says how long it waits,
/// and the two names a `Map` state's processor is declared under — along the state TYPE
/// that declares the group (a `Pass`, a `Task`, a `Wait`, a `Map`), and so along the
/// number of fields the sentence names (two and four).
fn groups() -> Vec<Group> {
    vec![
        Group {
            case: "the two ways a Pass state says where the execution goes",
            fields: "Next, End",
            none: json!({ "Type": "Pass" }),
            two: json!({ "Type": "Pass", "Next": "Done", "End": true }),
            one: json!({ "Type": "Pass", "Next": "Done" }),
        },
        Group {
            case: "the same group at a Task state",
            fields: "Next, End",
            none: json!({ "Type": "Task", "Resource": RESOURCE }),
            two: json!({
                "Type": "Task",
                "Resource": RESOURCE,
                "Next": "Done",
                "End": true,
            }),
            one: json!({ "Type": "Task", "Resource": RESOURCE, "Next": "Done" }),
        },
        Group {
            case: "the same group at a Map state",
            fields: "Next, End",
            none: json!({
                "Type": "Map",
                "ItemProcessor": { "StartAt": "I", "States": { "I": { "Type": "Pass", "End": true } } },
            }),
            two: json!({
                "Type": "Map",
                "ItemProcessor": { "StartAt": "I", "States": { "I": { "Type": "Pass", "End": true } } },
                "Next": "Done",
                "End": true,
            }),
            one: json!({
                "Type": "Map",
                "ItemProcessor": { "StartAt": "I", "States": { "I": { "Type": "Pass", "End": true } } },
                "Next": "Done",
            }),
        },
        Group {
            case: "the four ways a Wait state says how long it waits",
            fields: "SecondsPath, Seconds, TimestampPath, Timestamp",
            none: json!({ "Type": "Wait", "Next": "Done" }),
            two: json!({
                "Type": "Wait",
                "Seconds": 1,
                "Timestamp": "2026-01-01T00:00:00Z",
                "Next": "Done",
            }),
            one: json!({ "Type": "Wait", "Seconds": 1, "Next": "Done" }),
        },
        Group {
            case: "the two names a Map state's processor is declared under",
            fields: "ItemProcessor, Iterator",
            none: json!({ "Type": "Map", "Next": "Done" }),
            // The two names are the same work under the language's current and its
            // earlier spelling, so a state writing both has declared its processor
            // twice over and the language says which of the two it meant in neither —
            // the same rule as every other group here, from the too-many side.
            two: json!({
                "Type": "Map",
                "ItemProcessor": { "StartAt": "I", "States": { "I": { "Type": "Pass", "End": true } } },
                "Iterator": { "StartAt": "L", "States": { "L": { "Type": "Pass", "End": true } } },
                "Next": "Done",
            }),
            one: json!({
                "Type": "Map",
                "Iterator": { "StartAt": "I", "States": { "I": { "Type": "Pass", "End": true } } },
                "Next": "Done",
            }),
        },
    ]
}

/// A state carrying NONE of a group the language requires one field of is reported at
/// the state, with the sentence that names the whole group — and the same state
/// carrying exactly one of them passes verification.
#[tokio::test]
async fn a_required_group_of_alternatives_is_reported_when_a_state_carries_none() {
    let emulator = Emulator::new();

    for group in groups() {
        let Group {
            case,
            fields,
            none,
            two: _,
            one,
        } = group;
        let definition = machine("Work", none);
        let found = reported(&emulator, case, &definition).await;
        assert!(
            found.contains(&(one_of_group(fields), "/States/Work".to_string())),
            "case {case:?}: expected the group {fields:?} reported at /States/Work, got {found:?}"
        );
        // The sentence is the one for a group carried NO times, and not the one for a
        // group carried too many times: the two sides of the rule are told apart.
        assert!(
            !found
                .iter()
                .any(|(message, _)| *message == only_one_of(fields)),
            "case {case:?}: expected no too-many-fields sentence, got {found:?}"
        );

        // The complement: the same state carrying exactly one field of the group is
        // reported nothing at all, so the rule is about the group and not the state.
        let complete = machine("Work", one);
        let body = validate(
            &emulator,
            case,
            &json!({ "definition": complete.to_string() }),
        )
        .await;
        assert_eq!(
            (result_of(&body), diagnostics(&body).as_slice()),
            (VALIDATION_RESULT_OK, [].as_slice()),
            "case {case:?}: a state carrying one field of the group passes, got {body:?}"
        );
    }
}

/// A state carrying TWO fields of such a group earns the other sentence of the same
/// rule, at the same place.
#[tokio::test]
async fn a_group_of_alternatives_carried_twice_is_reported_as_one_too_many() {
    let emulator = Emulator::new();

    for group in groups() {
        let Group {
            case,
            fields,
            none: _,
            two,
            one: _,
        } = group;
        let definition = machine("Work", two);
        let found = reported(&emulator, case, &definition).await;
        assert!(
            found.contains(&(only_one_of(fields), "/States/Work".to_string())),
            "case {case:?}: expected the too-many sentence for {fields:?} at /States/Work, got \
             {found:?}"
        );
    }
}

/// What `CreateStateMachine` refuses such a definition with is the diagnostic the
/// validation reports for it, rendered as one subject of the refusal.
#[tokio::test]
async fn a_create_states_the_group_sentence_the_validation_reports() {
    let emulator = Emulator::new();

    for (index, group) in groups().into_iter().enumerate() {
        let Group {
            case,
            fields,
            none,
            two: _,
            one: _,
        } = group;
        let definition = machine("Work", none);
        let (status, code, message) =
            created(&emulator, &format!("group-none-{index}"), &definition).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected 400 InvalidDefinition, got {status} {code} with {message:?}"
        );
        assert!(
            message.starts_with(INVALID_STATE_MACHINE_DEFINITION),
            "case {case:?}: expected the refusal to open with the definition clause, got \
             {message:?}"
        );
        let subject = stated_subject(&one_of_group(fields), "/States/Work");
        assert!(
            message.contains(&subject),
            "case {case:?}: expected the refusal to state {subject:?}, got {message:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 3: a member that holds something is not left empty
// ---------------------------------------------------------------------------

/// A member the language declares as HOLDING something, left empty, is reported with
/// the fixed empty-value sentence at that member — and the sentence names nothing else,
/// whichever member it is about.
///
/// The rows differ along WHICH member of the schema was left empty (the rules of a
/// `Choice`, the rules nested under one rule's `And` and `Or`, the branches of a
/// `Parallel`, the errors a retrier takes over, the states of a machine), along the
/// KIND of value it holds (an array of rules, an array of machines, an array of names,
/// a map of states) and along how deeply the member sits in the document.
#[tokio::test]
async fn a_member_the_language_fills_is_not_left_empty() {
    // (case, the definition, the location the empty member sits at)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "a Choice state deciding with no rules",
            machine(
                "Work",
                json!({ "Type": "Choice", "Choices": [], "Default": "Done" }),
            ),
            "/States/Work/Choices",
        ),
        (
            "a rule whose And tests no condition",
            machine(
                "Work",
                json!({
                    "Type": "Choice",
                    "Choices": [{ "And": [], "Next": "Done" }],
                    "Default": "Done",
                }),
            ),
            "/States/Work/Choices[0]/And",
        ),
        (
            "a rule whose Or tests no condition",
            machine(
                "Work",
                json!({
                    "Type": "Choice",
                    "Choices": [{ "Or": [], "Next": "Done" }],
                    "Default": "Done",
                }),
            ),
            "/States/Work/Choices[0]/Or",
        ),
        (
            "a Parallel state running no branch",
            machine("Work", json!({ "Type": "Parallel", "Branches": [], "End": true })),
            "/States/Work/Branches",
        ),
        (
            "a retrier taking over no error",
            machine(
                "Work",
                json!({
                    "Type": "Task",
                    "Resource": RESOURCE,
                    "Retry": [{ "ErrorEquals": [] }],
                    "End": true,
                }),
            ),
            "/States/Work/Retry[0]/ErrorEquals",
        ),
        (
            "a catcher taking over no error",
            machine(
                "Work",
                json!({
                    "Type": "Task",
                    "Resource": RESOURCE,
                    "Catch": [{ "ErrorEquals": [], "Next": "Done" }],
                    "End": true,
                }),
            ),
            "/States/Work/Catch[0]/ErrorEquals",
        ),
        (
            "a state machine declaring no state",
            json!({ "StartAt": "Work", "States": {} }),
            "/States",
        ),
        (
            "a nested machine's branch declaring no state",
            machine(
                "Work",
                json!({
                    "Type": "Parallel",
                    "Branches": [{ "StartAt": "B", "States": {} }],
                    "End": true,
                }),
            ),
            "/States/Work/Branches[0]/States",
        ),
    ];

    let emulator = Emulator::new();
    for (case, definition, location) in rows {
        let body = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        assert_eq!(
            result_of(&body),
            VALIDATION_RESULT_FAIL,
            "case {case:?}: an empty member is an error, so verification fails, got {body:?}"
        );
        let expected = error_at(SCHEMA_VALIDATION_FAILED, EMPTY_VALUE_MESSAGE, location);
        assert!(
            diagnostics(&body).contains(&expected),
            "case {case:?}: expected the diagnostic {expected:?}, got {body:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 4: a state nothing in the definition names is reported
// ---------------------------------------------------------------------------

/// A state NOTHING in the definition names — neither the machine's `StartAt` nor a
/// transition of any state it declares — is reported, and a state something does name is
/// not, however the definition's transitions run.
///
/// The rows differ along WHAT names the state, or fails to: nothing at all, a pair of
/// states that name only each other, a longer chain of them, and a state named only by a
/// state nothing names — against the control of a definition every state of which is
/// named, through a `Next`, a `Choice` rule, a `Default` and a catcher. The recorded shape
/// of this rule is the CHAIN: its head is reported and the states that head names are not.
/// The island rows — states that name one another and nothing else, which earn no
/// diagnostic — are the half that follows from that reading rather than from a recording of
/// their own, so a recording of an island is what would correct them.
#[tokio::test]
async fn a_state_nothing_names_is_reported() {
    // (case, the definition, the states expected to be reported unreachable)
    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "a state nothing in the definition names",
            json!({
                "StartAt": "Start",
                "States": {
                    "Start": { "Type": "Succeed" },
                    "Orphan": { "Type": "Succeed" },
                },
            }),
            vec!["Orphan"],
        ),
        (
            // Each of the two is named by the other, so neither is a state nothing names.
            "two states that name only each other",
            json!({
                "StartAt": "Start",
                "States": {
                    "Start": { "Type": "Succeed" },
                    "Island": { "Type": "Pass", "Next": "Shore" },
                    "Shore": { "Type": "Pass", "Next": "Island" },
                },
            }),
            vec![],
        ),
        (
            "a longer cycle of states that name only one another",
            json!({
                "StartAt": "Start",
                "States": {
                    "Start": { "Type": "Succeed" },
                    "A1": { "Type": "Pass", "Next": "B1" },
                    "B1": { "Type": "Pass", "Next": "C1" },
                    "C1": { "Type": "Pass", "Next": "A1" },
                },
            }),
            vec![],
        ),
        (
            // The head of the chain is named by nothing and is reported; the state it
            // names is named, so what is wrong there is the head alone.
            "a state named only by a state nothing names",
            json!({
                "StartAt": "Start",
                "States": {
                    "Start": { "Type": "Succeed" },
                    "Caller": { "Type": "Pass", "Next": "Called" },
                    "Called": { "Type": "Succeed" },
                },
            }),
            vec!["Caller"],
        ),
        (
            "every state named, through a Next, a rule, a Default and a catcher",
            json!({
                "StartAt": "Start",
                "States": {
                    "Start": { "Type": "Pass", "Next": "Decide" },
                    "Decide": {
                        "Type": "Choice",
                        "Choices": [{ "Variable": "$.n", "NumericEquals": 1, "Next": "Work" }],
                        "Default": "Done",
                    },
                    "Work": {
                        "Type": "Task",
                        "Resource": RESOURCE,
                        "Catch": [{ "ErrorEquals": ["States.ALL"], "Next": "Rescue" }],
                        "End": true,
                    },
                    "Rescue": { "Type": "Succeed" },
                    "Done": { "Type": "Succeed" },
                },
            }),
            vec![],
        ),
    ];

    let emulator = Emulator::new();
    for (case, definition, unreachable) in rows {
        let body = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        let found = diagnostics(&body);
        let reported_unreachable: Vec<String> = found
            .iter()
            .filter(|found| string(found, "message").ends_with("is not reachable."))
            .map(|found| string(found, "location"))
            .collect();
        let expected: Vec<String> = unreachable
            .iter()
            .map(|name| format!("/States/{name}"))
            .collect();
        assert_eq!(
            reported_unreachable, expected,
            "case {case:?}: expected exactly the unreachable states {expected:?}, got {found:?}"
        );
        for name in &unreachable {
            let expected = error_at(
                MISSING_TRANSITION_TARGET,
                &format!("State \"{name}\" is not reachable."),
                &format!("/States/{name}"),
            );
            assert!(
                found.contains(&expected),
                "case {case:?}: expected the diagnostic {expected:?}, got {found:?}"
            );
        }
        // A definition every state of which IS named carries no problem at all, so
        // the rule reports the states nothing names and nothing else.
        if unreachable.is_empty() {
            assert_eq!(
                (result_of(&body), found.as_slice()),
                (VALIDATION_RESULT_OK, [].as_slice()),
                "case {case:?}: expected a definition every state of which is named to pass, \
                 got {body:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 5: a bounded figure is held to its bound wherever it is written
// ---------------------------------------------------------------------------

/// A figure the language bounds is reported at the figure itself, wherever the schema
/// declares it: on a state, and on an object a state carries.
///
/// The rows differ along WHERE the figure is written (a `Wait` state's own member, a
/// `Map` state's item batcher, its item reader's own configuration), along WHICH end of
/// the range the figure is past (the smallest value, the largest), and along the figure
/// being inside the bound, exactly on it, or one past it.
#[tokio::test]
async fn a_bounded_figure_is_judged_wherever_the_schema_declares_it() {
    // (case, the state, the figure's location, the sentence or `None` for accepted)
    let batcher = |members: Value| {
        json!({
            "Type": "Map",
            "ItemProcessor": { "StartAt": "I", "States": { "I": { "Type": "Pass", "End": true } } },
            "ItemBatcher": members,
            "End": true,
        })
    };
    let reader = |members: Value| {
        json!({
            "Type": "Map",
            "ItemProcessor": { "StartAt": "I", "States": { "I": { "Type": "Pass", "End": true } } },
            "ItemReader": {
                "Resource": "arn:aws:states:::s3:getObject",
                "ReaderConfig": members,
            },
            "End": true,
        })
    };
    let rows: Vec<(&str, Value, &str, Option<String>)> = vec![
        (
            "a batch of no items at all",
            batcher(json!({ "MaxItemsPerBatch": 0 })),
            "/States/Work/ItemBatcher/MaxItemsPerBatch",
            Some("Minimum value is 1".to_string()),
        ),
        (
            "a batch of the smallest number of items the language admits",
            batcher(json!({ "MaxItemsPerBatch": 1 })),
            "/States/Work/ItemBatcher/MaxItemsPerBatch",
            None,
        ),
        (
            "a batch of no bytes at all",
            batcher(json!({ "MaxInputBytesPerBatch": 0 })),
            "/States/Work/ItemBatcher/MaxInputBytesPerBatch",
            Some("Minimum value is 1".to_string()),
        ),
        (
            "a reader limited to no item at all",
            reader(json!({ "MaxItems": 0 })),
            "/States/Work/ItemReader/ReaderConfig/MaxItems",
            Some("Minimum value is 1".to_string()),
        ),
        (
            "a reader limited to the smallest number of items the language admits",
            reader(json!({ "MaxItems": 1 })),
            "/States/Work/ItemReader/ReaderConfig/MaxItems",
            None,
        ),
        (
            "a wait of a negative length",
            json!({ "Type": "Wait", "Seconds": -1, "End": true }),
            "/States/Work/Seconds",
            Some("Minimum value is 0".to_string()),
        ),
        (
            "a wait of none at all, which the language admits",
            json!({ "Type": "Wait", "Seconds": 0, "End": true }),
            "/States/Work/Seconds",
            None,
        ),
        (
            "a wait of the longest window the language publishes",
            json!({ "Type": "Wait", "Seconds": 99_999_999i64, "End": true }),
            "/States/Work/Seconds",
            None,
        ),
        (
            "a wait one second past that window",
            json!({ "Type": "Wait", "Seconds": 100_000_000i64, "End": true }),
            "/States/Work/Seconds",
            Some("Maximum value is 99999999".to_string()),
        ),
    ];

    let emulator = Emulator::new();
    for (case, state, location, broken) in rows {
        let definition = machine("Work", state);
        let found = reported(&emulator, case, &definition).await;
        match broken {
            Some(message) => assert!(
                found.contains(&(message.clone(), location.to_string())),
                "case {case:?}: expected {message:?} at {location:?}, got {found:?}"
            ),
            None => assert!(
                !found.iter().any(|(_, at)| at == location),
                "case {case:?}: expected nothing reported at {location:?}, got {found:?}"
            ),
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 6: a Choice rule states exactly one comparison operator
// ---------------------------------------------------------------------------

/// The comparison operators as the diagnostic about the group lists them: the one
/// catalogue the validator states the group from, so the test cannot disagree with the
/// service about which fields the group holds or about the order it names them in.
fn operators() -> String {
    COMPARISON_OPERATORS.join(", ")
}

/// One rule of a `Choice` state states exactly one comparison operator: a rule stating
/// SEVERAL tests of the value it names, and a rule stating no test at all, each earn one
/// `SCHEMA_VALIDATION_FAILED` ERROR located at the RULE and naming the whole group —
/// while a rule stating exactly one, and a rule whose test is the rules it nests or the
/// JSONata condition it carries, earn none.
///
/// It is the alternative-field rule of rule 1 over a group of a RULE rather than of a
/// state, so the two sides of it are stated by the same two sentences
/// ([`one_of_group`], [`only_one_of`]).
///
/// The rows differ along how many operators the rule states (none, two, three), along
/// WHICH operators they are (one family's two orderings, two families at once, a
/// comparator beside the `*Path` form that reads its operand), along where the rule sits
/// (the state's own array, a position in it other than the first, nested under `And`,
/// nested under `Not`) and along what else states the rule's test (`And`, `Or`, `Not`, a
/// JSONata `Condition`).
#[tokio::test]
async fn a_choice_rule_states_exactly_one_comparison_operator() {
    let emulator = Emulator::new();
    let group = operators();

    // The catalogue is the comparison operators of a Choice rule and nothing else: the
    // rules below state a test with one of them, so a group that named a member saying
    // where the execution goes, nesting rules or describing the rule would be naming the
    // wrong fields.
    for member in ["And", "Or", "Not", "Next", "Variable", "Condition", "Comment"] {
        assert!(
            !COMPARISON_OPERATORS.contains(&member),
            "the comparison operators name no {member:?}, got {COMPARISON_OPERATORS:?}"
        );
    }

    // (case, the Choices array, the location the diagnostic sits at, the sentence)
    let rows: Vec<(&str, Value, &str, String)> = vec![
        (
            "a rule stating two orderings of one family over the value it names",
            json!([{
                "Variable": "$.n",
                "NumericLessThan": 3,
                "NumericGreaterThan": 1,
                "Next": "Done",
            }]),
            "/States/Work/Choices[0]",
            only_one_of(&group),
        ),
        (
            "a rule stating tests of two families at once",
            json!([{
                "Variable": "$.n",
                "NumericEquals": 3,
                "IsString": true,
                "Next": "Done",
            }]),
            "/States/Work/Choices[0]",
            only_one_of(&group),
        ),
        (
            "a rule stating a comparator beside the form that reads its operand",
            json!([{
                "Variable": "$.s",
                "StringEquals": "go",
                "StringEqualsPath": "$.other",
                "Next": "Done",
            }]),
            "/States/Work/Choices[0]",
            only_one_of(&group),
        ),
        (
            "a rule stating three tests",
            json!([{
                "Variable": "$.s",
                "StringMatches": "go*",
                "IsPresent": true,
                "StringLessThanEquals": "zz",
                "Next": "Done",
            }]),
            "/States/Work/Choices[0]",
            only_one_of(&group),
        ),
        (
            "a rule naming a value and stating no test of it",
            json!([{ "Variable": "$.n", "Next": "Done" }]),
            "/States/Work/Choices[0]",
            one_of_group(&group),
        ),
        (
            "a rule stating neither a value nor a test",
            json!([{ "Next": "Done" }]),
            "/States/Work/Choices[0]",
            one_of_group(&group),
        ),
        (
            "a rule written after one the language admits",
            json!([
                { "Variable": "$.n", "NumericEquals": 1, "Next": "Done" },
                { "Variable": "$.n", "NumericEquals": 2, "IsNull": true, "Next": "Done" },
            ]),
            "/States/Work/Choices[1]",
            only_one_of(&group),
        ),
        (
            "a rule nested under And stating two tests",
            json!([{
                "And": [{ "Variable": "$.n", "NumericEquals": 1, "IsNumeric": true }],
                "Next": "Done",
            }]),
            "/States/Work/Choices[0]/And[0]",
            only_one_of(&group),
        ),
        (
            "a rule nested under Not stating no test",
            json!([{ "Not": { "Variable": "$.n" }, "Next": "Done" }]),
            "/States/Work/Choices[0]/Not",
            one_of_group(&group),
        ),
    ];

    for (index, (case, choices, location, message)) in rows.into_iter().enumerate() {
        let definition = machine(
            "Work",
            json!({ "Type": "Choice", "Choices": choices, "Default": "Done" }),
        );
        let found = reported(&emulator, case, &definition).await;
        assert_eq!(
            found,
            vec![(message.clone(), location.to_string())],
            "case {case:?}: expected exactly {message:?} at {location:?}, got {found:?}"
        );
        // And the create refuses the same definition, stating that diagnostic as its one
        // subject: one walk answers both.
        let (status, code, refused) =
            created(&emulator, &format!("operators-{index}"), &definition).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected 400 InvalidDefinition, got {status} {code} with {refused:?}"
        );
        let expected = format!(
            "{INVALID_STATE_MACHINE_DEFINITION}: '{}'",
            stated_subject(&message, location)
        );
        assert_eq!(
            refused, expected,
            "case {case:?}: expected the refusal {expected:?}, got {refused:?}"
        );
    }

    // The complement: a rule stating exactly one test, whichever operator states it, and
    // a rule whose test is stated by what it nests or by a JSONata condition.
    let admitted: Vec<(&str, Value)> = vec![
        (
            "a rule stating one string comparison",
            json!([{ "Variable": "$.s", "StringEquals": "go", "Next": "Done" }]),
        ),
        (
            "a rule stating one numeric ordering",
            json!([{ "Variable": "$.n", "NumericGreaterThanEquals": 3, "Next": "Done" }]),
        ),
        (
            "a rule stating one presence test",
            json!([{ "Variable": "$.s", "IsPresent": true, "Next": "Done" }]),
        ),
        (
            "a rule stating one test that reads its operand from the data",
            json!([{ "Variable": "$.at", "TimestampLessThanPath": "$.deadline", "Next": "Done" }]),
        ),
        (
            "a rule whose tests are the rules nested under its And",
            json!([{
                "And": [
                    { "Variable": "$.n", "NumericEquals": 1 },
                    { "Variable": "$.s", "StringEquals": "go" },
                ],
                "Next": "Done",
            }]),
        ),
        (
            "a rule whose tests are the rules nested under its Or",
            json!([{
                "Or": [
                    { "Variable": "$.n", "NumericEquals": 1 },
                    { "Variable": "$.n", "NumericEquals": 2 },
                ],
                "Next": "Done",
            }]),
        ),
        (
            "a rule whose test is the rule nested under its Not",
            json!([{ "Not": { "Variable": "$.n", "NumericEquals": 1 }, "Next": "Done" }]),
        ),
        (
            "a JSONata rule whose test is the condition it carries",
            json!([{ "Condition": "{% $states.input.n > 1 %}", "Next": "Done" }]),
        ),
    ];
    for (index, (case, choices)) in admitted.into_iter().enumerate() {
        let definition = machine(
            "Work",
            json!({ "Type": "Choice", "Choices": choices, "Default": "Done" }),
        );
        let body = validate(
            &emulator,
            case,
            &json!({ "definition": definition.to_string() }),
        )
        .await;
        assert_eq!(
            result_of(&body),
            VALIDATION_RESULT_OK,
            "case {case:?}: a rule stating exactly one test passes verification, got {body:?}"
        );
        let (status, body) = emulator
            .call(
                "CreateStateMachine",
                &json!({
                    "name": format!("one-operator-{index}"),
                    "definition": definition.to_string(),
                    "roleArn": ROLE_ARN,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the create to admit it, got {status} with {body:?}"
        );
    }
}
