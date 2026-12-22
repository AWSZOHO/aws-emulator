// SPDX-License-Identifier: CC0-1.0

//! The bounds the MODEL puts on members nested too deep for the framework's constraint
//! walk, enforced by the handlers that write them.
//!
//! RULE: a `@length` the model declares on a member nested inside a union or a nested
//! structure binds the request exactly as one on a top-level member does — the framework's
//! boundary walk does not descend into it, so the handler refuses a value outside it rather
//! than storing a resource no read of it could report. The same holds for a per-kind
//! maximum the member's own DOCUMENTATION states where its `@length` cannot: a sandbox
//! mounts "up to 4 configurations. The maximum is 2 Amazon Simple Storage Service (Amazon
//! S3) Files access points and 2 Amazon Elastic File System (Amazon EFS) access points"
//! (`smithy_query(query="doc",shape="ToolsFileSystemConfigurations")`), which a list of
//! three S3 Files access points breaks while staying well inside the ten entries its
//! `@length` admits.
//!
//! The suites below drive one such member each, through the wire path: the sandbox file
//! systems both `CreateBrowser` and `CreateCodeInterpreter` take, the rating dimensions of
//! an evaluator (`EvaluationDimensions`, `@length(1..50)`) and the fallback lists of a
//! gateway rule (`FallbackTriggers$errors` `@length(1..3)`, `$statusCodes` `@length(1..10)`,
//! `Fallback$targetFallback` `@length(1..2)`). Each table spans the bound: inside it,
//! exactly at it, and one past it.

use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{authorization, error_code, router, text};

/// The role a gateway names. `roleArn` is `@required` and is not what these rules read.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/GatewayRole";

/// How long a row waits for a condition the clock owes, and how long it pauses between two
/// looks: the wait is for the CONDITION, so a slower host only looks again.
const POLL_DEADLINE: Duration = Duration::from_secs(60);
const POLL_PAUSE: Duration = Duration::from_millis(25);

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let response = router
        .dispatch(request.body(payload).expect("a well-formed request"))
        .await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One `s3FilesConfiguration` entry, mounted at a path of its own. The ARNs are the forms
/// `S3FilesAccessPointArn` and `S3FilesFileSystemArn` publish
/// (`smithy_query(query="shape",shape="S3FilesConfiguration")`).
fn s3_files(index: usize) -> Value {
    let file_system = format!("fs-{:017x}", 0xa0000 + index);
    let access_point = format!("fsap-{:017x}", 0xb0000 + index);
    json!({"s3FilesConfiguration": {
        "accessPointArn": format!(
            "arn:aws:s3files:us-east-1:000000000000:file-system/{file_system}/access-point/{access_point}"
        ),
        "mountPath": format!("/mnt/s3-{index}"),
        "fileSystemArn": format!(
            "arn:aws:s3files:us-east-1:000000000000:file-system/{file_system}"
        ),
    }})
}

/// One `efsConfiguration` entry, mounted at a path of its own, with the ARN forms
/// `EfsAccessPointArn` and `EfsFileSystemArn` publish.
fn efs(index: usize) -> Value {
    let file_system = format!("fs-{:08x}", 0xc0000 + index);
    let access_point = format!("fsap-{:08x}", 0xd0000 + index);
    json!({"efsConfiguration": {
        "accessPointArn": format!(
            "arn:aws:elasticfilesystem:us-east-1:000000000000:access-point/{access_point}"
        ),
        "mountPath": format!("/mnt/efs-{index}"),
        "fileSystemArn": format!(
            "arn:aws:elasticfilesystem:us-east-1:000000000000:file-system/{file_system}"
        ),
    }})
}

/// RULE: a sandbox session mounts at most two Amazon S3 Files access points and at most two
/// Amazon EFS access points, whichever sandbox family the create belongs to, and whatever
/// the list's own `@length` would admit.
#[tokio::test]
async fn a_sandbox_mounts_at_most_two_access_points_of_each_kind() {
    // (case, the configurations, the refusal sentence — `None` where the list is admitted)
    let rows: Vec<(&str, Vec<Value>, Option<&str>)> = vec![
        ("no file system at all", vec![], None),
        ("one S3 Files access point", vec![s3_files(0)], None),
        ("two S3 Files access points", vec![s3_files(0), s3_files(1)], None),
        (
            "a third S3 Files access point",
            vec![s3_files(0), s3_files(1), s3_files(2)],
            Some("At most 2 S3 Files access point configurations are allowed"),
        ),
        ("two EFS access points", vec![efs(0), efs(1)], None),
        (
            "a third EFS access point",
            vec![efs(0), efs(1), efs(2)],
            Some("At most 2 EFS access point configurations are allowed"),
        ),
        (
            "two of each kind, the documented maximum of four",
            vec![s3_files(0), s3_files(1), efs(0), efs(1)],
            None,
        ),
        (
            "two EFS access points and three S3 Files ones",
            vec![efs(0), efs(1), s3_files(0), s3_files(1), s3_files(2)],
            Some("At most 2 S3 Files access point configurations are allowed"),
        ),
    ];

    // Both families that take the member, so neither can admit a sandbox the other refuses.
    let families: [(&str, &str); 2] = [
        ("CreateCodeInterpreter", "/code-interpreters"),
        ("CreateBrowser", "/browsers"),
    ];

    for (family, uri) in families {
        let router = router();
        for (index, (case, configurations, refusal)) in rows.iter().enumerate() {
            let body = json!({
                "name": format!("sandbox{index}"),
                "networkConfiguration": {"networkMode": "PUBLIC"},
                "filesystemConfigurations": configurations,
            });
            let (status, answered) = send(&router, "PUT", uri, Some(&body)).await;
            match refusal {
                None => assert_eq!(
                    status, 202,
                    "case {case:?} ({family}): expected the create to be accepted, got {status} \
                     ({answered})"
                ),
                Some(sentence) => {
                    assert_eq!(
                        (status, error_code(&answered).as_str(), text(&answered, "message")),
                        (400, "ValidationException", (*sentence).to_string()),
                        "case {case:?} ({family}): expected the modelled 400 naming the maximum, \
                         got {status} ({answered})"
                    );
                }
            }
        }
    }
}

/// One `EvaluationDimension`, named after its index, with the one rating scale a dimension
/// needs.
fn dimension(index: usize) -> Value {
    json!({
        "dimensionName": format!("dimension{index}"),
        "dimensionInstruction": "rate the answer",
        "dimensionRatingScale": {"categorical": [
            {"definition": "the answer is right", "label": "good"},
            {"definition": "the answer is wrong", "label": "bad"}
        ]},
    })
}

/// An `evaluatorConfig` whose multi-dimensional rating scale holds `count` dimensions.
fn multi_dimensional(count: usize) -> Value {
    json!({"llmAsAJudge": {
        "instructions": "Rate the answer given {context}.",
        "ratingScale": {"multiDimensional": (0..count).map(dimension).collect::<Vec<Value>>()},
        "modelConfig": {"bedrockEvaluatorModelConfig": {"modelId": "amazon.nova-lite-v1:0"}},
    }})
}

/// RULE: a multi-dimensional rating scale holds between one and fifty dimensions —
/// `EvaluationDimensions`' own `@length(1..50)` — and a list outside that range is refused
/// in the words the framework states a length violation in.
#[tokio::test]
async fn an_evaluators_rating_scale_holds_the_modelled_number_of_dimensions() {
    let router = router();

    // (case, how many dimensions, the requirement clause the refusal states — `None` where
    // the list is admitted)
    let rows: [(&str, usize, Option<&str>); 5] = [
        (
            "no dimension at all",
            0,
            Some("Member must have length greater than or equal to 1"),
        ),
        ("one dimension", 1, None),
        ("two dimensions", 2, None),
        ("the published maximum", 50, None),
        (
            "one dimension past the maximum",
            51,
            Some("Member must have length less than or equal to 50"),
        ),
    ];

    for (index, (case, count, requirement)) in rows.into_iter().enumerate() {
        let body = json!({
            "evaluatorName": format!("dimensions{index}"),
            "evaluatorConfig": multi_dimensional(count),
            "level": "TRACE",
        });
        let (status, answered) = send(&router, "POST", "/evaluators/create", Some(&body)).await;
        match requirement {
            None => assert_eq!(
                status, 202,
                "case {case:?}: expected the create to be accepted, got {status} ({answered})"
            ),
            Some(requirement) => {
                let expected = format!(
                    "1 validation error detected: Value at \
                     'evaluatorConfig.llmAsAJudge.ratingScale.multiDimensional' failed to \
                     satisfy constraint: {requirement}"
                );
                assert_eq!(
                    (status, error_code(&answered).as_str(), text(&answered, "message")),
                    (400, "ValidationException", expected),
                    "case {case:?}: expected the modelled 400 stating the length requirement, \
                     got {status} ({answered})"
                );
            }
        }
    }
}

/// Create a gateway and read it until it reports `READY`: a rule write is refused until the
/// gateway is routable, so the suite waits for that condition first.
async fn ready_gateway(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(
        router,
        "POST",
        "/gateways/",
        Some(&json!({"name": name, "roleArn": ROLE_ARN, "authorizerType": "AWS_IAM"})),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup {name:?}: expected HTTP 202 from CreateGateway, got {status} ({created})"
    );
    let id = text(&created, "gatewayId");
    let started = Instant::now();
    loop {
        let (_, read) = send(router, "GET", &format!("/gateways/{id}/"), None).await;
        if text(&read, "status") == "READY" || started.elapsed() > POLL_DEADLINE {
            return id;
        }
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// `FallbackError`'s whole value list (`smithy_query(query="shape",shape="FallbackError")`),
/// which a `triggerOn` names a subset of.
const FALLBACK_ERRORS: [&str; 3] = ["CONNECTION_ERROR", "FIRST_BYTE_TIMEOUT", "UNROUTABLE"];

/// A rule action routing statically to one target, with the fallback `fallback` describes.
fn route_with_fallback(fallback: Value) -> Value {
    json!({"routeToTarget": {"staticRoute": {
        "targetName": "orders",
        "fallback": fallback,
    }}})
}

/// One fallback target by name, which `Fallback$targetFallback` holds between one and two
/// of.
fn fallback_target(index: usize) -> Value {
    json!({"targetName": format!("spare{index}")})
}

/// A rule action routing over a WEIGHTED route whose one leg carries `fallback` — the same
/// configuration one level deeper than a static route carries it.
fn weighted_with_fallback(fallback: Value) -> Value {
    json!({"routeToTarget": {"weightedRoute": {"trafficSplit": [
        {
            "name": "primary",
            "weight": 50,
            "targetName": "orders",
            "fallback": fallback,
        },
        {"name": "secondary", "weight": 50, "targetName": "orders"},
    ]}}})
}

/// RULE: the lists a gateway rule's fallback carries are bounded by the model — the errors
/// and the status codes a `triggerOn` names, and the fallback targets a `fallback` names —
/// and a rule naming more than one of them admits is refused with the modelled
/// `ValidationException` and nothing is stored.
#[tokio::test]
async fn a_gateway_rules_fallback_lists_are_held_to_the_modelled_bounds() {
    let router = router();
    let gateway_id = ready_gateway(&router, "fallbackgw").await;

    // (case, the fallback the action carries, whether the rule is admitted)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "one error",
            json!({
                "triggerOn": {"errors": [FALLBACK_ERRORS[0]]},
                "targetFallback": [fallback_target(0)],
            }),
            true,
        ),
        (
            "every error the enum declares",
            json!({
                "triggerOn": {"errors": FALLBACK_ERRORS},
                "targetFallback": [fallback_target(0)],
            }),
            true,
        ),
        (
            "one error past the maximum",
            json!({
                "triggerOn": {"errors": [
                    FALLBACK_ERRORS[0], FALLBACK_ERRORS[1], FALLBACK_ERRORS[2], FALLBACK_ERRORS[0]
                ]},
                "targetFallback": [fallback_target(0)],
            }),
            false,
        ),
        (
            "four errors, one of them outside the enum's value list",
            json!({
                "triggerOn": {"errors": [
                    FALLBACK_ERRORS[0], FALLBACK_ERRORS[1], FALLBACK_ERRORS[2], "SERVER_ERROR"
                ]},
                "targetFallback": [fallback_target(0)],
            }),
            false,
        ),
        (
            "no error at all, the list carried but empty",
            json!({
                "triggerOn": {"errors": []},
                "targetFallback": [fallback_target(0)],
            }),
            false,
        ),
        (
            "ten status codes, the published maximum",
            json!({
                "triggerOn": {"statusCodes": [
                    "500", "501", "502", "503", "504", "505", "429", "4XX", "5XX", "400"
                ]},
                "targetFallback": [fallback_target(0)],
            }),
            true,
        ),
        (
            "eleven status codes",
            json!({
                "triggerOn": {"statusCodes": [
                    "500", "501", "502", "503", "504", "505", "429", "4XX", "5XX", "400", "401"
                ]},
                "targetFallback": [fallback_target(0)],
            }),
            false,
        ),
        (
            "two fallback targets, the published maximum",
            json!({"targetFallback": [fallback_target(0), fallback_target(1)]}),
            true,
        ),
        (
            "three fallback targets",
            json!({"targetFallback": [
                fallback_target(0), fallback_target(1), fallback_target(2)
            ]}),
            false,
        ),
        (
            "a fallback target whose own triggerOn names four errors",
            json!({"targetFallback": [{
                "targetName": "spare0",
                "triggerOn": {"errors": [
                    FALLBACK_ERRORS[0], FALLBACK_ERRORS[1], FALLBACK_ERRORS[2], FALLBACK_ERRORS[1]
                ]},
            }]}),
            false,
        ),
    ];

    for (index, (case, fallback, admitted)) in rows.into_iter().enumerate() {
        // Both routes a rule's action can carry, so neither admits a fallback the other
        // refuses: a static route, and a weighted route whose one leg carries the same
        // fallback one level deeper.
        for (route, action) in [
            ("a static route", route_with_fallback(fallback.clone())),
            ("a weighted route", weighted_with_fallback(fallback.clone())),
        ] {
            let body = json!({
                "priority": (index + 1) * 10 + usize::from(route == "a weighted route"),
                "actions": [action],
            });
            let (status, answered) = send(
                &router,
                "POST",
                &format!("/gateways/{gateway_id}/rules"),
                Some(&body),
            )
            .await;
            if admitted {
                assert_eq!(
                    status, 202,
                    "case {case:?} ({route}): expected the rule to be created, got {status} \
                     ({answered})"
                );
            } else {
                assert_eq!(
                    (status, error_code(&answered).as_str()),
                    (400, "ValidationException"),
                    "case {case:?} ({route}): expected the modelled 400 for a fallback list \
                     outside its bound, got {status} ({answered})"
                );
                assert!(
                    text(&answered, "message").contains("fallback"),
                    "case {case:?} ({route}): the refusal must name the member path that \
                     failed, got {}",
                    text(&answered, "message")
                );
            }
        }
    }
}
