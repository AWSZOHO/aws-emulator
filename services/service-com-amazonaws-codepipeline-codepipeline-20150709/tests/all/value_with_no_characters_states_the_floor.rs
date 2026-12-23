// SPDX-License-Identifier: CC0-1.0

//! What a refusal states about a value that carries NO characters, driven end to end over
//! the wire this service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! THE RULE: a member whose value carries no characters at all is reported against the
//! LENGTH FLOOR alone — the expression such a member declares is a requirement of the
//! characters its value carries, so a value carrying none is held to the floor that says it
//! must carry something, and the refusal counts that one clause. A value that DOES carry
//! characters is reported against every constraint it breaks, the expression among them.
//!
//! The rows span what the rule generalises over: the operation and the member (a top-level
//! member, a member reached through a nested structure, and a member whose floor the model
//! leaves unstated and this service supplies), how many members of one request carry nothing,
//! and — as the boundary of the rule — a value of ONE character inside the expression (served
//! rather than refused), a value of one character OUTSIDE it (the expression clause alone),
//! and a value past the member's ceiling that the expression also refuses (both clauses).
//!
//! The harness comes from `tests/all/pipeline_lifecycle.rs`, so every assertion goes through
//! the same router the production emulator builds.

use serde_json::{json, Value};
use service_com_amazonaws_codepipeline_codepipeline_20150709::state::RESOURCE_ARN_MIN_LENGTH;

use crate::pipeline_lifecycle::{declaration, Emulator};

/// The pipeline every row addresses, created first so a refusal cannot be a lookup failing.
const FIXTURE: &str = "floor-alone";

/// The stage of [`declaration`] whose transition the `reason` rows disable.
const STAGE: &str = "Build";

/// The `@pattern` `DisabledReason` declares, as a refusal quotes it: the expression without
/// the `^`/`$` anchors the model spells it with
/// (`smithy_query(query="shape", shape="DisableStageTransitionInput")` reports `reason` ->
/// `DisabledReason`, `length 1..300`, pattern `^[a-zA-Z0-9!@ \(\)\.\*\?\-]+$`).
const REASON_PATTERN: &str = r"[a-zA-Z0-9!@ \(\)\.\*\?\-]+";

/// The longest `DisabledReason` the model takes, from that same shape.
const REASON_MAX_LENGTH: usize = 300;

/// One failure as this service frames it: the member path and the requirement, and nothing
/// of the value.
fn clause(member: &str, requirement: &str) -> String {
    format!("Value at '{member}' failed to satisfy constraint: {requirement}")
}

/// The requirement clause for a value under its member's length floor.
fn floor_requirement(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement clause for a value outside its member's expression.
fn pattern_requirement(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The whole message for `clauses`: AWS's counted envelope over them, joined by `"; "`.
fn envelope(clauses: &[String]) -> String {
    match clauses.len() {
        1 => format!("1 validation error detected: {}", clauses[0]),
        count => format!("{count} validation errors detected: {}", clauses.join("; ")),
    }
}

/// A whole `DisableStageTransition` request carrying `reason`.
fn disable(reason: &str) -> Value {
    json!({
        "pipelineName": FIXTURE,
        "stageName": STAGE,
        "transitionType": "Inbound",
        "reason": reason,
    })
}

/// An emulator holding the fixture pipeline.
async fn emulator_with_fixture() -> Emulator {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreatePipeline",
            &json!({ "pipeline": declaration(FIXTURE) }),
        )
        .await;
    emulator
}

/// RULE: a value carrying no characters is reported against the length floor alone, on every
/// member that declares one, however the member is reached.
#[tokio::test]
async fn a_value_carrying_no_characters_is_reported_against_the_floor_alone() {
    let emulator = emulator_with_fixture().await;

    // (case, operation, request, the clauses the refusal states)
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "a top-level member whose target declares a floor and an expression",
            "DisableStageTransition",
            disable(""),
            vec![clause("reason", &floor_requirement(1))],
        ),
        (
            "another operation's top-level member",
            "GetPipeline",
            json!({"name": ""}),
            vec![clause("name", &floor_requirement(1))],
        ),
        (
            "a member reached through a nested structure",
            "ListPipelineExecutions",
            json!({"pipelineName": FIXTURE,
                   "filter": {"succeededInStage": {"stageName": ""}}}),
            vec![clause(
                "filter.succeededInStage.stageName",
                &floor_requirement(1),
            )],
        ),
        (
            "a member whose floor the model leaves unstated",
            "ListTagsForResource",
            json!({"resourceArn": ""}),
            vec![clause(
                "resourceArn",
                &format!(
                    "Member must have length greater than or equal to \
                     {RESOURCE_ARN_MIN_LENGTH}"
                ),
            )],
        ),
        (
            "two members of one request carrying nothing",
            "RetryStageExecution",
            json!({"pipelineName": "", "stageName": "",
                   "pipelineExecutionId": "00000000-0000-4000-8000-00000000000a",
                   "retryMode": "FAILED_ACTIONS"}),
            vec![
                clause("pipelineName", &floor_requirement(1)),
                clause("stageName", &floor_requirement(1)),
            ],
        ),
    ];

    for (case, operation, body, clauses) in rows {
        let expected = envelope(&clauses);
        let (status, code, message) = emulator.refusal(operation, &body).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?} on {operation}: expected the floor stated alone, got {status} \
             {code} {message:?}"
        );
        assert!(
            !message.contains("regular expression pattern"),
            "case {case:?} on {operation}: a value carrying no characters is matched against \
             no expression, got {message:?}"
        );
    }
}

/// The BOUNDARY of that rule: a value that carries characters is held to the expression —
/// served where it matches, reported against the expression where it does not, and against
/// the expression and the ceiling where it breaks both.
#[tokio::test]
async fn a_value_that_carries_characters_is_held_to_the_expression() {
    let emulator = emulator_with_fixture().await;

    // The shortest value the expression admits: one character, at the floor exactly, so the
    // rule above cannot be passing by refusing everything short.
    emulator.ok("DisableStageTransition", &disable("a")).await;
    emulator
        .ok(
            "EnableStageTransition",
            &json!({"pipelineName": FIXTURE, "stageName": STAGE,
                    "transitionType": "Inbound"}),
        )
        .await;

    // (case, the reason, the clauses the refusal states)
    let rows: Vec<(&str, String, Vec<String>)> = vec![
        (
            "one character outside the expression",
            "/".to_string(),
            vec![clause("reason", &pattern_requirement(REASON_PATTERN))],
        ),
        (
            "a longer value outside the expression",
            "held/pending#review".to_string(),
            vec![clause("reason", &pattern_requirement(REASON_PATTERN))],
        ),
        (
            "a value one character past the ceiling",
            "a".repeat(REASON_MAX_LENGTH + 1),
            vec![clause(
                "reason",
                &format!("Member must have length less than or equal to {REASON_MAX_LENGTH}"),
            )],
        ),
        (
            "a value past the ceiling that the expression refuses too",
            "a/".repeat(REASON_MAX_LENGTH),
            vec![
                clause("reason", &pattern_requirement(REASON_PATTERN)),
                clause(
                    "reason",
                    &format!("Member must have length less than or equal to {REASON_MAX_LENGTH}"),
                ),
            ],
        ),
    ];

    for (case, reason, clauses) in rows {
        let expected = envelope(&clauses);
        let (status, code, message) = emulator.refusal("DisableStageTransition", &disable(&reason)).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?}: expected the clauses a value carrying characters earns, got \
             {status} {code} {message:?}"
        );
    }
}
