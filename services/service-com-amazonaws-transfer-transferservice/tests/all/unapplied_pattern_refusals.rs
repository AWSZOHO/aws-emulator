// SPDX-License-Identifier: CC0-1.0

//! A modelled `@pattern` the framework's boundary validator DECLARES and cannot APPLY,
//! applied — read over the wire.
//!
//! RULE under test: a value outside the `@pattern` the model declares for the member it is
//! bound to is refused before anything is stored, with HTTP 400 `ValidationException` whose
//! message is this service's counted constraint envelope over one clause naming the member
//! PATH and the expression (without the anchors a Smithy pattern writes around it) and
//! quoting no value — for EVERY expression the model declares, including one the engine that
//! boundary validates with cannot compile, which it would otherwise treat as satisfied. A
//! value the expression admits is stored and reads back unchanged.
//!
//! One expression of this model is in that gap: the workflow description's character class,
//! which writes a literal hyphen beside a shorthand class
//! (`smithy_query(query="shape",shape="com.amazonaws.transfer#WorkflowDescription")`:
//! `@length` min 0 max 256, `@pattern` `^[\w- ]*$`). Without the rule a description AWS
//! refuses as invalid input is accepted here, and this emulator's state ends up holding a
//! workflow whose `Description` the real service could never store — so a client that
//! round-trips the definition to AWS fails there instead of here.
//!
//! The rows differ along what the class admits and excludes (word characters, the
//! underscore, the hyphen and the space inside it; punctuation, symbols and control
//! characters outside it), the position of the offending character, the length of the value
//! (the empty value, one character, the member's declared ceiling), and the member the clause
//! names — including a member of a step nested inside a list, whose expression the boundary
//! DOES apply, so what is asserted is one refusal class for both halves of the rule rather
//! than a second envelope for the half this service states itself.
//!
//! Every request goes over the real wire path (`POST /` with
//! `X-Amz-Target: TransferService.<Op>`) through the shared [`crate::harness`], so what is
//! asserted is what an SDK sees.

use serde_json::{json, Value};

use crate::harness::{member_of, Answer, Emulator, ACCOUNT, REGION};

/// The error code every constraint refusal of this service travels under.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// `WorkflowDescription`'s declared `@length` maximum — the bound a value AT the ceiling
/// shows is admitted while the expression still decides the characters.
const MAX_DESCRIPTION: usize = 256;

/// The requirement clause `WorkflowDescription`'s expression states: the model's expression
/// with the anchors a Smithy `@pattern` writes around it removed, which is how every
/// expression clause of this service is quoted.
const DESCRIPTION_PATTERN: &str = r"Member must satisfy regular expression pattern: [\w- ]*";

/// The requirement clause `WorkflowStepName`'s expression states — the same shorthand class
/// as the description's, written with its hyphen LAST, which is a spelling the boundary
/// validator's own engine compiles, so a clause about it comes from that walk
/// (`smithy_query(query="shape",shape="com.amazonaws.transfer#WorkflowStepName")`: `@length`
/// min 0 max 30, `@pattern` `^[\w-]*$`).
const STEP_NAME_PATTERN: &str = r"Member must satisfy regular expression pattern: [\w-]*";

/// The whole message a refusal of ONE constraint carries: the AWS envelope over the clause
/// naming the member path and the requirement, written here from the rule rather than from
/// the implementation.
fn one_violation(path: &str, requirement: &str) -> String {
    format!("1 validation error detected: Value at '{path}' failed to satisfy constraint: {requirement}")
}

/// A `CUSTOM` step that satisfies every documented requirement, so a row's own member is the
/// only thing wrong with the request. `Target` satisfies `CustomStepTarget`'s modelled
/// pattern `^arn:[a-z-]+:lambda:.*$`.
fn valid_step() -> Value {
    json!({
        "Type": "CUSTOM",
        "CustomStepDetails": {
            "Name": "callback-step",
            "Target": format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:workflow-callback"),
            "TimeoutSeconds": 120,
        },
    })
}

/// One `CreateWorkflow` carrying `description`.
async fn create(emulator: &Emulator, description: &str) -> Answer {
    emulator
        .call(
            "CreateWorkflow",
            json!({"Description": description, "Steps": [valid_step()]}),
        )
        .await
}

/// Assert `answer` is this service's constraint refusal stating `message`.
fn assert_refused(case: &str, answer: &Answer, message: &str) {
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, VALIDATION_EXCEPTION),
        "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {} with body {}",
        answer.status,
        answer.body
    );
    let stated = member_of(&answer.body, "message")
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        stated, message,
        "case {case:?}: expected the refusal to state {message:?}, got {stated:?}"
    );
}

/// The workflow ids the store holds, read back through `ListWorkflows`.
async fn listed_ids(emulator: &Emulator) -> Vec<String> {
    let answer = emulator.call("ListWorkflows", json!({})).await;
    assert_eq!(
        answer.status, 200,
        "expected ListWorkflows 200, got {} with body {}",
        answer.status, answer.body
    );
    answer
        .get("Workflows")
        .as_array()
        .map(|workflows| {
            workflows
                .iter()
                .filter_map(|workflow| {
                    member_of(workflow, "WorkflowId").as_str().map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// RULE: a description outside the declared class is refused with the one clause naming the
/// member and the expression, and nothing is stored for it; a description the class admits is
/// stored and reads back through `DescribeWorkflow` exactly as it was sent.
#[tokio::test]
async fn a_workflow_description_outside_its_declared_class_is_refused_and_stores_nothing() {
    let emulator = Emulator::new();

    // (case, the description the class ADMITS)
    let admitted: Vec<(&str, String)> = vec![
        ("word characters alone", "DailyIngest2024".to_string()),
        ("the underscore the class admits", "daily_ingest".to_string()),
        (
            "the hyphen and the space the class admits",
            "daily ingest - 2024".to_string(),
        ),
        ("the empty value the repetition admits", String::new()),
        ("one admitted character", "w".to_string()),
        (
            "a value at the declared length ceiling",
            "w".repeat(MAX_DESCRIPTION),
        ),
    ];

    let mut created: Vec<String> = Vec::new();
    for (case, description) in &admitted {
        let answer = create(&emulator, description).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected CreateWorkflow 200, got {} with body {}",
            answer.status, answer.body
        );
        let workflow_id = answer
            .get("WorkflowId")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateWorkflow returned no WorkflowId"))
            .to_string();

        // Read back through the implemented reader: the description the store holds is the
        // one the request sent.
        let described = emulator
            .call("DescribeWorkflow", json!({"WorkflowId": &workflow_id}))
            .await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected DescribeWorkflow 200, got {} with body {}",
            described.status, described.body
        );
        let stored = member_of(described.get("Workflow"), "Description")
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            stored,
            description.as_str(),
            "case {case:?}: expected the description stored as sent, got {stored:?}"
        );
        created.push(workflow_id);
    }

    // (case, the description outside the class)
    let refused: Vec<(&str, String)> = vec![
        ("a full stop", "daily.ingest".to_string()),
        ("a colon", "daily:ingest".to_string()),
        ("a slash", "daily/ingest".to_string()),
        ("a comma", "daily, ingest".to_string()),
        ("an exclamation mark at the end", "daily ingest!".to_string()),
        ("a bracket at the start", "(daily ingest)".to_string()),
        ("a tab, which the class does not admit", "daily\tingest".to_string()),
        ("a newline, which the class does not admit", "daily\ningest".to_string()),
        ("one excluded character alone", "!".to_string()),
        (
            "one excluded character among a ceiling's worth of admitted ones",
            format!("{}!", "w".repeat(MAX_DESCRIPTION - 1)),
        ),
    ];

    let expected = one_violation("description", DESCRIPTION_PATTERN);
    for (case, description) in &refused {
        let answer = create(&emulator, description).await;
        assert_refused(case, &answer, &expected);
    }

    // Nothing the refusals named was stored: the store holds exactly the workflows the
    // admitted descriptions created.
    let held = listed_ids(&emulator).await;
    assert_eq!(
        held.len(),
        created.len(),
        "expected the refused creates to store nothing, got {held:?} for the {} created",
        created.len()
    );
    for workflow_id in &created {
        assert!(
            held.contains(workflow_id),
            "expected {workflow_id} among the workflows held, got {held:?}"
        );
    }
}

/// RULE, the other half: an expression the boundary validator DOES compile is stated in the
/// same envelope, under the same code, naming the position the walk reports it at — so the
/// expressions this service applies itself and the ones the walk applies are one refusal
/// class and not two. The member chosen declares the same shorthand class as the
/// description's, spelled with its hyphen last, which is the spelling that engine compiles.
#[tokio::test]
async fn an_expression_the_boundary_applies_is_stated_in_the_same_envelope() {
    let emulator = Emulator::new();

    let answer = emulator
        .call(
            "CreateWorkflow",
            json!({
                "Description": "daily ingest",
                "Steps": [{
                    "Type": "CUSTOM",
                    "CustomStepDetails": {
                        "Name": "callback step!",
                        "Target": format!(
                            "arn:aws:lambda:{REGION}:{ACCOUNT}:function:workflow-callback"
                        ),
                        "TimeoutSeconds": 120,
                    },
                }],
            }),
        )
        .await;
    assert_refused(
        "a custom step name outside its modelled expression",
        &answer,
        &one_violation("steps.1.member.customStepDetails.name", STEP_NAME_PATTERN),
    );

    // And nothing was created by it.
    let held = listed_ids(&emulator).await;
    assert!(
        held.is_empty(),
        "expected the refused create to store nothing, got {held:?}"
    );
}
