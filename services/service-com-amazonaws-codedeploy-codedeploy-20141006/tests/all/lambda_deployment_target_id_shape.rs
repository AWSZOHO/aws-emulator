// SPDX-License-Identifier: CC0-1.0

//! The SHAPE a Lambda deployment's target id has to take, and the refusal an id
//! outside it earns, over the wire.
//!
//! RULE (the shape): a Lambda deployment moves traffic on ONE alias of one
//! function, so what it deploys to is that alias — the target is named by the
//! function AND the alias, `<function-name>:<alias-name>`. An id that is not
//! that pair names no target of a Lambda deployment at all, so the reader that
//! models it, `GetDeploymentTarget`, refuses it 400
//! `InvalidInstanceNameException` stating the shape, before it looks any target
//! up; an id INSIDE the shape one of whose halves is no CodeDeploy resource name
//! is the one format refusal, `InvalidDeploymentTargetIdException`; and an id
//! that has the shape is answered for what it NAMES — this deployment's own
//! target, or `DeploymentTargetDoesNotExistException`. `BatchGetDeploymentTargets`
//! models no instance-name error (`smithy_query(query="operation",
//! operation="BatchGetDeploymentTargets")`), so it answers every departure from
//! the form with the format refusal it does model.
//!
//! RULE (no target id at all): a batch read whose `targetIds` list names no
//! target id is refused for the minimum the LIST has to carry, which is a
//! different fact from one id inside the list being blank, and is answered
//! before the deployment the request names is resolved.
//!
//! The harness is [`super::lambda_traffic_shifting`]'s — a function with
//! published versions and an alias, an AppSpec that shifts it, and a Lambda
//! deployment group — with Lambda mounted beside CodeDeploy on one engine; only
//! the cases here are new.

use serde_json::{json, Value};

use service_com_amazonaws_codedeploy_codedeploy_20141006 as codedeploy;

use crate::codedeploy_lifecycle::{error_code, terminal_deployment, Emulator};
use crate::lambda_traffic_shifting::{appspec_revision, function_with_alias, lambda_group};

/// What a target id of a Lambda deployment earns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The id the deployment resolved its target under: the target itself.
    Served,
    /// Outside the `<function-name>:<alias-name>` shape: the shape refusal,
    /// which states the shape back.
    Shape,
    /// Inside the shape, with a half that is no resource name: the one format
    /// refusal.
    Format,
    /// Inside the shape, naming no target of THIS deployment.
    NoSuchTarget,
}

/// One row: what the id is, and what it earns.
struct Row {
    case: &'static str,
    target_id: String,
    expected: Expected,
}

/// The fixed sentence CodeDeploy states the shape of a Lambda target id with,
/// around the id the request carried.
///
/// The id is quoted as a refusal of this service quotes a caller's value —
/// `state::echoed`, which bounds what a message repeats back — so a row may
/// carry an id longer than that bound and still be asserted whole.
fn shape_message(target_id: &str) -> String {
    format!(
        "Invalid id {} for Lambda deployment, valid Id should be in format \
         <function-name>:<alias-name>",
        codedeploy::state::echoed(target_id)
    )
}

/// RULE: see the module docs — the shape a Lambda target id takes is the
/// function and the alias traffic moves on, an id outside it is refused for its
/// shape, an id inside it with a half that is no resource name is refused for
/// the format, and an id that has the shape is answered for what it names.
///
/// Rows differ along how an id departs from the shape (no alias, no function, no
/// half at all, one qualifier too many), along the SIZE of each half (at the
/// resource-name bound and one character past it, in either half), along the
/// characters a half carries, and along what a well-shaped id names (this
/// deployment's target, another alias of its function, another function).
#[tokio::test]
async fn a_lambda_target_id_outside_the_function_alias_shape_is_refused_for_its_shape() {
    let emulator = Emulator::with_lambda();
    let function = "target-shape-orders";
    let alias = "serving";
    function_with_alias(&emulator, function, 2, alias).await;
    let application = format!("{function}-app");
    let group = lambda_group(&emulator, &application, None, &json!({})).await;
    let deployment = emulator
        .ok(
            "CreateDeployment",
            json!({
                "applicationName": application,
                "deploymentGroupName": group,
                "revision": appspec_revision(function, alias, "1", "2"),
            }),
        )
        .await["deploymentId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let info = terminal_deployment(&emulator, &deployment, "the shifted alias").await;
    assert_eq!(
        info["status"].as_str(),
        Some("Succeeded"),
        "expected the deployment of a function Lambda holds to succeed, got {info:?}"
    );

    // The longest a CodeDeploy resource name may be, as the model constrains
    // every name member (`smithy_query(query="shape",shape="ApplicationName")`:
    // `@length(min: 1, max: 100)`), and one character past it.
    let at_the_bound = "f".repeat(100);
    let past_the_bound = "f".repeat(101);
    let served = format!("{function}:{alias}");
    let rows: Vec<Row> = vec![
        Row {
            case: "the function and the alias traffic moved on",
            target_id: served.clone(),
            expected: Expected::Served,
        },
        Row {
            case: "another alias of the same function",
            target_id: format!("{function}:standby"),
            expected: Expected::NoSuchTarget,
        },
        Row {
            case: "another function under the same alias",
            target_id: format!("{function}-other:{alias}"),
            expected: Expected::NoSuchTarget,
        },
        Row {
            case: "a pair carrying the punctuation a resource name admits",
            target_id: "order_processor-1:blue.green".to_string(),
            expected: Expected::NoSuchTarget,
        },
        Row {
            case: "a pair at the name bound in both halves",
            target_id: format!("{at_the_bound}:{at_the_bound}"),
            expected: Expected::NoSuchTarget,
        },
        Row {
            case: "the bare name of the very function the deployment deployed",
            target_id: function.to_string(),
            expected: Expected::Shape,
        },
        Row {
            case: "a bare name no function of this account carries",
            target_id: "orderProcessor".to_string(),
            expected: Expected::Shape,
        },
        Row {
            case: "an id qualified twice",
            target_id: format!("{function}:{alias}:1"),
            expected: Expected::Shape,
        },
        Row {
            case: "an id naming no function",
            target_id: format!(":{alias}"),
            expected: Expected::Shape,
        },
        Row {
            case: "an id naming no alias",
            target_id: format!("{function}:"),
            expected: Expected::Shape,
        },
        Row {
            case: "an id of nothing but the separator",
            target_id: ":".to_string(),
            expected: Expected::Shape,
        },
        Row {
            case: "a bare name one character past the name bound",
            target_id: past_the_bound.clone(),
            expected: Expected::Shape,
        },
        Row {
            case: "a function one character past the name bound, qualified by an alias",
            target_id: format!("{past_the_bound}:{alias}"),
            expected: Expected::Format,
        },
        Row {
            case: "an alias one character past the name bound",
            target_id: format!("{function}:{}", "a".repeat(101)),
            expected: Expected::Format,
        },
        Row {
            case: "a function carrying a character no resource name has",
            target_id: format!("order processor:{alias}"),
            expected: Expected::Format,
        },
        Row {
            case: "an alias carrying a character no resource name has",
            target_id: format!("{function}:{alias}/1"),
            expected: Expected::Format,
        },
    ];

    for row in &rows {
        let case = row.case;
        let (status, body) = emulator
            .call(
                "GetDeploymentTarget",
                json!({"deploymentId": deployment, "targetId": row.target_id}),
            )
            .await;
        let message = body["message"].as_str().unwrap_or_default().to_string();
        match row.expected {
            Expected::Served => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the id the deployment resolved to be readable, got \
                     {status} {body:?}"
                );
                assert_eq!(
                    body["deploymentTarget"]["lambdaTarget"]["targetId"].as_str(),
                    Some(row.target_id.as_str()),
                    "case {case:?}: expected the target to be answered under the id asked for, \
                     got {body:?}"
                );
            }
            Expected::Shape => {
                assert_eq!(
                    (status, error_code(&body).as_str(), message.as_str()),
                    (
                        400,
                        "InvalidInstanceNameException",
                        shape_message(&row.target_id).as_str()
                    ),
                    "case {case:?}: expected the shape refusal stating the shape, got {status} \
                     {body:?}"
                );
            }
            Expected::Format => {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, "InvalidDeploymentTargetIdException"),
                    "case {case:?}: expected the format refusal, got {status} {body:?}"
                );
            }
            Expected::NoSuchTarget => {
                assert_eq!(
                    (status, error_code(&body).as_str()),
                    (400, "DeploymentTargetDoesNotExistException"),
                    "case {case:?}: expected the lookup miss, got {status} {body:?}"
                );
            }
        }

        // The batch reader is held to the same FORM — an id outside it names no
        // target anywhere — but answers it with the format refusal it models,
        // the instance-name error being one only the single-target reader
        // declares. An id that has the form and names no target of this
        // deployment is left out of the answer rather than refused.
        let (status, body) = emulator
            .call(
                "BatchGetDeploymentTargets",
                json!({"deploymentId": deployment, "targetIds": [row.target_id]}),
            )
            .await;
        let targets = body["deploymentTargets"].as_array().cloned();
        match row.expected {
            Expected::Served => assert_eq!(
                (status, targets.as_ref().map(Vec::len)),
                (200, Some(1)),
                "case {case:?}: expected the batch reader to answer the one target, got {status} \
                 {body:?}"
            ),
            Expected::NoSuchTarget => assert_eq!(
                (status, targets.as_ref().map(Vec::len)),
                (200, Some(0)),
                "case {case:?}: expected the batch reader to answer no target, got {status} \
                 {body:?}"
            ),
            Expected::Shape | Expected::Format => assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "InvalidDeploymentTargetIdException"),
                "case {case:?}: expected the batch reader's format refusal, got {status} {body:?}"
            ),
        }
    }
}

/// RULE: a `targetIds` list that names no target id at all is refused for the
/// minimum the LIST has to carry, while a blank id INSIDE a list is refused for
/// that id — and both are answered before the deployment the request names is
/// resolved, so a caller learns what it left out rather than which deployment it
/// asked about.
///
/// Rows differ along what the list carries: nothing, one blank id, and a blank
/// id beside a well-formed one.
#[tokio::test]
async fn a_batch_read_naming_no_target_id_is_refused_for_the_list() {
    let emulator = Emulator::new();
    // A well-formed deployment id no deployment has: these refusals precede the
    // lookup, so the answer is about the list rather than the deployment.
    let deployment = "d-ZZZZZZZZZ";
    let cases: &[(&str, Value, &str)] = &[
        (
            "a list carrying nothing",
            json!([]),
            "At least one Target Id is required",
        ),
        (
            "a list carrying one empty id",
            json!([""]),
            "Deployment target ID is missing",
        ),
        (
            "a list carrying one blank id",
            json!(["   "]),
            "Deployment target ID is missing",
        ),
        (
            "a blank id beside a well-formed one",
            json!(["handler:live", "  "]),
            "Deployment target ID is missing",
        ),
    ];

    for (case, target_ids, expected) in cases {
        let (status, body) = emulator
            .call(
                "BatchGetDeploymentTargets",
                json!({"deploymentId": deployment, "targetIds": target_ids}),
            )
            .await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                body["message"].as_str().unwrap_or_default()
            ),
            (400, "DeploymentTargetIdRequiredException", *expected),
            "case {case:?}: expected a 400 DeploymentTargetIdRequiredException stating \
             {expected:?}, got {status} {body:?}"
        );
    }
}
