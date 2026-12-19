// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the CONSTRAINTS the model declares on the members of one
//! `OperationUpdate`, which a checkpoint carries nested inside `Updates`.
//!
//! The rule asserted here, over a table spanning the class: **the `@length` MAXIMUM the model
//! declares for a member of an update is judged against the value the request carried before the
//! checkpoint is applied to anything** — so a value wider than one is refused `400
//! ValidationException` naming that member's path and the requirement it broke, exactly as the
//! framework's own boundary walk states one, and nothing of such a checkpoint reaches the
//! execution's history. Of a member nested inside a list element that walk reaches the enum, the
//! `@pattern` and the length MINIMUM, which it states itself; the maximum is the one this
//! operation states.
//!
//! The declarations come from the model
//! (`smithy_query(query="shape", shape="OperationUpdate")`): `Id` and `ParentId` are
//! `@length(min: 1, max: 64)`, `Name` is `@length(min: 1, max: 256)` and `SubType` is
//! `@length(min: 1, max: 32)`.
//!
//! The rows differ along what the rule generalises over: WHICH member carries the over-wide
//! value, and where in the list of updates the offending update sits — and each member is also
//! driven AT its own maximum, which is a value the checkpoint applies.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::durable_execution_checkpoints::{checkpoint, current_token, start_execution};
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ROLE,
};

/// The `EventType` the start of an execution and the start of a step take
/// (`smithy_query(query="shape",shape="EventType")`).
const EVENT_EXECUTION_STARTED: &str = "ExecutionStarted";
/// See [`EVENT_EXECUTION_STARTED`].
const EVENT_STEP_STARTED: &str = "StepStarted";

/// The `@length` maxima the model declares for the update's own text members.
const OPERATION_ID_MAX: usize = 64;
/// See [`OPERATION_ID_MAX`].
const OPERATION_NAME_MAX: usize = 256;
/// See [`OPERATION_ID_MAX`].
const SUB_TYPE_MAX: usize = 32;

/// A durable function nothing invokes: its executions are started through the state the
/// `Invoke` handler registers one in, so it needs no runnable handler.
async fn create_durable_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "lambda_function.lambda_handler",
            "Timeout": 30,
            "DurableConfig": { "ExecutionTimeout": 3_600 },
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// `GetDurableExecutionHistory` on `arn`.
async fn history(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!(
            "/2025-12-01/durable-executions/{}/history",
            arn.replace('/', "%2F")
        ),
        &Value::Null,
    )
    .await
}

/// The `EventType` of every event a history answer reports.
fn event_types(answer: &Answer) -> Vec<String> {
    answer
        .json()
        .get("Events")
        .and_then(Value::as_array)
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["EventType"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The `message` of a wire error, under either casing this model's error shapes spell it.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_else(|| String::from_utf8_lossy(&answer.body).to_string())
}

/// One row: the updates the checkpoint carries, and the clause the offending value earns.
struct ConstraintRow {
    case: &'static str,
    updates: Value,
    /// The member path the clause is stated at, as a violation path spells it.
    path: String,
    /// The value the clause quotes.
    quoted: String,
    /// The requirement the value broke, as the framework words it.
    requirement: String,
}

/// `Member must have length less than or equal to <bound>`, the framework's own wording.
fn at_most(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// The rows: each member one character past its own maximum — plus one offending update carried
/// after a well-formed one, so the clause names the position it really sits at.
fn constraint_rows() -> Vec<ConstraintRow> {
    let over_id = "i".repeat(OPERATION_ID_MAX + 1);
    let over_name = "n".repeat(OPERATION_NAME_MAX + 1);
    let over_sub_type = "s".repeat(SUB_TYPE_MAX + 1);
    vec![
        ConstraintRow {
            case: "an operation id one character past its maximum",
            updates: json!([{ "Id": over_id, "Type": "STEP", "Action": "START" }]),
            path: "updates.1.member.id".to_string(),
            quoted: over_id.clone(),
            requirement: at_most(OPERATION_ID_MAX),
        },
        ConstraintRow {
            case: "a parent id one character past its maximum",
            updates: json!([{
                "Id": "step-1", "ParentId": over_id, "Type": "STEP", "Action": "START",
            }]),
            path: "updates.1.member.parentId".to_string(),
            quoted: over_id.clone(),
            requirement: at_most(OPERATION_ID_MAX),
        },
        ConstraintRow {
            case: "an operation name one character past its maximum",
            updates: json!([{
                "Id": "step-1", "Name": over_name, "Type": "STEP", "Action": "START",
            }]),
            path: "updates.1.member.name".to_string(),
            quoted: over_name.clone(),
            requirement: at_most(OPERATION_NAME_MAX),
        },
        ConstraintRow {
            case: "a subtype one character past its maximum",
            updates: json!([{
                "Id": "step-1", "SubType": over_sub_type, "Type": "STEP", "Action": "START",
            }]),
            path: "updates.1.member.subType".to_string(),
            quoted: over_sub_type.clone(),
            requirement: at_most(SUB_TYPE_MAX),
        },
        ConstraintRow {
            case: "an offending update carried after a well-formed one",
            updates: json!([
                { "Id": "step-1", "Type": "STEP", "Action": "START" },
                { "Id": "step-2", "ParentId": over_id, "Type": "STEP", "Action": "START" },
            ]),
            path: "updates.2.member.parentId".to_string(),
            quoted: over_id,
            requirement: at_most(OPERATION_ID_MAX),
        },
    ]
}

#[tokio::test]
async fn a_value_outside_an_updates_own_declared_form_is_refused_before_the_checkpoint() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-update-constraints";
    create_durable_function(&router, &engine, function).await;

    for (index, row) in constraint_rows().iter().enumerate() {
        let name = format!("constraint-{index}");
        let arn = start_execution(&engine, function, &name, b"{}");
        let carried = current_token(&engine, function, &name)
            .unwrap_or_else(|| panic!("case {:?}: a running execution holds a token", row.case));
        let answered = checkpoint(
            &router,
            &arn,
            &json!({ "CheckpointToken": carried, "Updates": row.updates }),
        )
        .await;
        let expected = format!(
            "1 validation error detected: Value '{}' at '{}' failed to satisfy constraint: {}",
            row.quoted, row.path, row.requirement
        );
        assert_eq!(
            (answered.status, message(&answered)),
            (400, expected.clone()),
            "case {:?}: expected the boundary's own clause {expected:?}, got {} {}",
            row.case,
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        assert!(
            answered.error_code().contains("ValidationException"),
            "case {:?}: expected ValidationException, got {:?}",
            row.case,
            answered.error_code()
        );
        // Nothing of a refused checkpoint is applied: the history is still the one event the
        // start wrote.
        let after = event_types(&history(&router, &arn).await);
        assert_eq!(
            after,
            vec![EVENT_EXECUTION_STARTED.to_string()],
            "case {:?}: no update of a refused checkpoint may be applied, got {after:?}",
            row.case
        );
    }

    // …and a value AT each member's own maximum is a checkpoint this service applies, so what is
    // refused above is the value past the bound and not the member.
    let name = "constraint-at-the-bounds";
    let arn = start_execution(&engine, function, name, b"{}");
    let carried =
        current_token(&engine, function, name).expect("a running execution holds a token");
    let answered = checkpoint(
        &router,
        &arn,
        &json!({
            "CheckpointToken": carried,
            "Updates": [{
                "Id": "i".repeat(OPERATION_ID_MAX),
                "ParentId": "p".repeat(OPERATION_ID_MAX),
                "Name": "n".repeat(OPERATION_NAME_MAX),
                "SubType": "s".repeat(SUB_TYPE_MAX),
                "Type": "STEP",
                "Action": "START",
            }],
        }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case \"every member at its own maximum\": expected the checkpoint to be applied, got {} \
         {}",
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    let after = event_types(&history(&router, &arn).await);
    assert_eq!(
        after,
        vec![
            EVENT_EXECUTION_STARTED.to_string(),
            EVENT_STEP_STARTED.to_string()
        ],
        "case \"every member at its own maximum\": expected the update to be recorded, got \
         {after:?}"
    );
}
