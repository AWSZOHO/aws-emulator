// SPDX-License-Identifier: CC0-1.0

//! The rule: a request this service refuses BEFORE any handler runs — a `@required`
//! member the request omitted, or a value outside a constraint the model declares — is
//! answered with an error the refused OPERATION's own model declares, so a generated
//! client can map every answer it gets onto an error it models.
//!
//! Which error that is comes from the operation's own error list
//! (`smithy_query(query="digest")`): every operation of this service declares
//! `ValidationException` (HTTP 400) and is refused under it, except the version read
//! `GetDeploymentPatternVersion`, whose list holds `InternalServerException` (500) and
//! `ResourceNotFoundException` (404) and nothing else. Each of that read's input members
//! NAMES a catalogue resource, and the catalogue publishes only names inside the form the
//! model declares, so a name outside that form names no entry it holds: the refusal is
//! the modelled `ResourceNotFoundException`, the same answer an in-form name the
//! catalogue does not publish gets (`tests/all/deployment_pattern_versions.rs` pins that
//! pair against each other, and `tests/all/not_found_resource_kind.rs` the message each
//! kind carries).
//!
//! Every assertion runs over a TABLE spanning the operations that take a constrained
//! name, each of their constrained members, and each way a value leaves the shape: below
//! every published minimum length, outside every published `@pattern`, above every
//! published maximum length, and absent altogether.

use serde_json::{json, Value};
use service_com_amazonaws_launchwizard_launchwizard::state::catalogue_pattern_versions;

use crate::deployment_update::{error_message, one_pattern_per_workload};
use crate::harness::Harness;

/// What an operation whose model declares `ValidationException` refuses a bad request
/// with (`smithy_query(query="shape",shape="ValidationException")`: `errorKind: client`,
/// `httpError: 400`).
const VALIDATION: (u16, &str) = (400, "ValidationException");

/// What the version read refuses one with: the one client error its model declares
/// (`smithy_query(query="shape",shape="ResourceNotFoundException")`: `errorKind: client`,
/// `httpError: 404`).
const NOT_FOUND: (u16, &str) = (404, "ResourceNotFoundException");

/// A well-formed `deploymentId` (len 2..128, `^[a-zA-Z0-9-]+$`), so a row about a BROKEN
/// member of a deployment read is not also about this one.
const SOME_DEPLOYMENT: &str = "no-such-deployment-9";

/// Values outside EVERY constrained name in the table below, each naming the requirement
/// it breaks.
///
/// The members these rows are written into are `workloadName` (len 1..100),
/// `deploymentPatternName` (len 1..256), `deploymentPatternVersionName` (len 5..30) and
/// `deploymentId` (len 2..128), each with a `@pattern` that admits no space — from
/// `smithy_query(query="operation",operation="GetWorkload,GetWorkloadDeploymentPattern,
/// ListDeploymentPatternVersions,GetDeploymentPatternVersion,GetDeployment")` — so one
/// below every minimum, one outside every pattern and one above every maximum leaves each
/// of them.
fn outside_every_shape() -> Vec<(&'static str, String)> {
    vec![
        (
            "empty, below every published minimum length",
            String::new(),
        ),
        (
            "a space no published pattern admits",
            "has space".to_string(),
        ),
        (
            "longer than every published maximum length",
            "x".repeat(300),
        ),
    ]
}

/// One refusal the table drives: the request, and the modelled error its operation
/// declares for it.
struct Row {
    case: String,
    path: &'static str,
    body: Value,
    expected: (u16, &'static str),
}

/// Every row: for each operation, each constrained member of its input is taken outside
/// the shape in each of the ways above and then omitted altogether, leaving every other
/// member a name the catalogue publishes — so each row is about the one member it breaks.
fn rows(workload: &str, pattern: &str, version: &str) -> Vec<Row> {
    let operations: Vec<(&'static str, (u16, &'static str), Value)> = vec![
        (
            "/getWorkload",
            VALIDATION,
            json!({"workloadName": workload}),
        ),
        (
            "/listWorkloadDeploymentPatterns",
            VALIDATION,
            json!({"workloadName": workload}),
        ),
        (
            "/getWorkloadDeploymentPattern",
            VALIDATION,
            json!({"workloadName": workload, "deploymentPatternName": pattern}),
        ),
        (
            "/listDeploymentPatternVersions",
            VALIDATION,
            json!({"workloadName": workload, "deploymentPatternName": pattern}),
        ),
        (
            "/getDeployment",
            VALIDATION,
            json!({"deploymentId": SOME_DEPLOYMENT}),
        ),
        (
            "/getDeploymentPatternVersion",
            NOT_FOUND,
            json!({
                "workloadName": workload,
                "deploymentPatternName": pattern,
                "deploymentPatternVersionName": version,
            }),
        ),
    ];
    let mut rows = Vec::new();
    for (path, expected, base) in operations {
        let members: Vec<String> = base
            .as_object()
            .expect("a request body is an object")
            .keys()
            .cloned()
            .collect();
        for member in members {
            for (label, value) in outside_every_shape() {
                let mut object = base
                    .as_object()
                    .expect("a request body is an object")
                    .clone();
                object.insert(member.clone(), json!(value));
                rows.push(Row {
                    case: format!("{path} with {member} {label}"),
                    path,
                    body: Value::Object(object),
                    expected,
                });
            }
            let mut object = base
                .as_object()
                .expect("a request body is an object")
                .clone();
            object.remove(&member);
            rows.push(Row {
                case: format!("{path} without {member}"),
                path,
                body: Value::Object(object),
                expected,
            });
        }
    }
    rows
}

#[tokio::test]
async fn a_refusal_names_an_error_the_operation_declares() {
    let harness = Harness::new();
    let catalogue = one_pattern_per_workload(&harness).await;
    assert!(
        !catalogue.is_empty(),
        "the catalogue must publish an entry for these rows to run against"
    );
    for (workload, pattern) in catalogue {
        let version = catalogue_pattern_versions(&workload)
            .last()
            .copied()
            .unwrap_or_else(|| panic!("case {workload:?}: the entry publishes no version"));
        for Row {
            case,
            path,
            body,
            expected: (status, code),
        } in rows(&workload, &pattern, version)
        {
            let answered = harness
                .expect_refused(&case, "POST", path, Some(&body), status, code)
                .await;
            let message = error_message(&answered);
            assert!(
                !message.is_empty(),
                "case {case:?}: a refusal must carry a message, got {answered}"
            );
        }
    }
}
