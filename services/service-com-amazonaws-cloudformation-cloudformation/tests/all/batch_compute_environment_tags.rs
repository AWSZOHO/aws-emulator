// SPDX-License-Identifier: CC0-1.0

//! The TAGS a stack's `AWS::Batch::ComputeEnvironment` carries, and what a declaration that
//! restates them asks for.
//!
//! RULE under test: **the tags a stack's resource carries are the ones that were ASKED for —
//! the declaration's own `Tags` and the stack's — with the three records CloudFormation keeps
//! about a resource it provisioned (`aws:cloudformation:stack-name`, `…:stack-id`,
//! `…:logical-id`) among them only for a type whose provider records them; and a declaration
//! restating a property that type fixes when the resource is MADE asks for a different
//! resource, which CloudFormation replaces, the replacement's create carrying the new
//! values.** `AWS::Batch::ComputeEnvironment` is such a type on both halves: its provider
//! records none of the three, and its tag set is fixed when the environment is made, so a tag
//! change is a replacement rather than a write to the environment the stack already has.
//!
//! The rows differ along what the rule generalises over — how the tag set changes: one key's
//! VALUE restated, a key ADDED, a key RENAMED, so the count and the key form vary with it.
//! Each asserts the same two things: no `aws:cloudformation:*` key is ever on the environment,
//! and the environment the stack publishes after the change is a NEW one carrying the new set,
//! the one it replaced being gone from AWS Batch.
//!
//! Two services have to agree for the rule to hold (CloudFormation decides the tag set and the
//! replacement, AWS Batch holds the environment and answers for it), so AWS Batch is mounted
//! beside CloudFormation on the one engine, the way the other suites of this target that
//! deploy another service's resource do: the suite belongs to the crate whose provisioning
//! catalogue decides both halves. The in-place half of the same rule — a property AWS Batch's
//! own update call CAN take — is `core/router/tests/all/cloudformation_batch_in_place_updates.rs`.
//!
//! Nothing here waits out a span: every stack is polled until it rests in a terminal status or
//! a generous deadline passes.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The readings of an awsQuery answer, the form encoder and the `Outputs` pairing this target
// already has, rather than a second copy carried here.
use crate::harness::xml_text;
use crate::replaced_resource_minted_identity::outputs_of;
use crate::stack_lifecycle::form_encode;

/// The Region every request below is signed for, and so the Region of every ARN minted for it.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The `StackStatus` a completed create and a completed update rest in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// How long a wait for a stack to reach a terminal status may run before the suite calls it a
/// failure. Generous by design: what is asserted is WHICH status the stack rests in and what
/// AWS Batch then holds, not how fast the host got there.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait before looking at the stack again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The three tag keys CloudFormation records about a resource it provisioned, for the types
/// whose provider records them — spelled out here rather than imported, so a wrong constant in
/// the implementation cannot make this suite pass.
const STACK_PROVENANCE_TAG_KEYS: &[&str] = &[
    "aws:cloudformation:stack-name",
    "aws:cloudformation:stack-id",
    "aws:cloudformation:logical-id",
];

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_batch_awsbatchv20160810::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request and what each handler reads its Region from. The signature is never checked:
/// this router runs with request authentication off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one AWS Batch operation over its restJson1 wire.
async fn batch(router: &MultiServiceRouter, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", format!("batch.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("batch"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// The ONE `ComputeEnvironmentDetail` AWS Batch holds for `arn`, or `None` where it holds none
/// — that reader takes a LIST and answers the records it found, so an environment that service
/// no longer holds comes back as an empty list.
async fn environment_record(
    router: &MultiServiceRouter,
    case: &str,
    arn: &str,
) -> Option<Value> {
    let (code, answered) = batch(
        router,
        "/v1/describecomputeenvironments",
        &json!({ "computeEnvironments": [arn] }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeComputeEnvironments must answer 200 for {arn}, got {code} \
         {answered}"
    );
    answered
        .get("computeEnvironments")
        .and_then(Value::as_array)
        .and_then(|records| records.first())
        .cloned()
}

/// The `tags` map AWS Batch holds for the compute environment `arn`.
async fn environment_tags(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let record = environment_record(router, case, arn)
        .await
        .unwrap_or_else(|| {
            panic!("case {case:?}: AWS Batch holds no compute environment for {arn}")
        });
    record.get("tags").cloned().unwrap_or_else(|| json!({}))
}

/// The stack as `DescribeStacks` answers it once its operation has reached a terminal status —
/// looked at again until it rests there or [`TERMINAL_DEADLINE`] passes, so what the suite
/// asserts never turns on how fast the host ran.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (code, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks must answer 200, got {code} {described}"
        );
        let reported = xml_text(&described, "StackStatus").unwrap_or_default();
        if !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stack} to rest in a terminal status within \
             {TERMINAL_DEADLINE:?}, last read {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Deploy or re-deploy `template` as `stack` through `action`, and assert it settles `expected`,
/// answering the stack's own outputs.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    stack: &str,
    template: &str,
    expected: &str,
) -> BTreeMap<String, String> {
    let (code, answered) = cloudformation(
        router,
        action,
        &[("StackName", stack), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: {action} must answer 200, got {code} {answered}"
    );
    let described = settled_stack(router, case, stack).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled, expected,
        "case {case:?}: expected {action} to settle {expected}, got {settled:?} ({described})"
    );
    outputs_of(case, &described)
}

/// A template whose one resource is an UNNAMED `AWS::Batch::ComputeEnvironment` carrying
/// `tags`, publishing the handle the stack gives it.
///
/// Unnamed on purpose: the name is CloudFormation's to decide, so a REPLACEMENT gets one of its
/// own and the two environments are told apart by the handle the stack publishes. The
/// `ServiceRole` is named because the service-linked role AWS Batch substitutes covers a
/// `MANAGED` environment only.
fn tagged_environment_template(tags: &Value) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "CE": {
                "Type": "AWS::Batch::ComputeEnvironment",
                "Properties": {
                    "Type": "UNMANAGED",
                    "State": "ENABLED",
                    "ServiceRole":
                        format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBatchServiceRole"),
                    "Tags": tags,
                },
            },
        },
        "Outputs": {
            "CERef": {"Value": {"Ref": "CE"}},
        },
    })
    .to_string()
}

#[tokio::test]
async fn a_compute_environment_tag_change_replaces_it_and_carries_no_stack_provenance_tags() {
    // (case, the stack, the tags declared first, the tags the update declares)
    let rows: &[(&str, &str, Value, Value)] = &[
        (
            "one tag's value restated",
            "batch-ce-tag-value",
            json!({"sim-env": "v1"}),
            json!({"sim-env": "v2"}),
        ),
        (
            "a second tag added beside the first",
            "batch-ce-tag-added",
            json!({"team": "platform"}),
            json!({"team": "platform", "tier": "prod"}),
        ),
        (
            "the tag key renamed, its value kept",
            "batch-ce-tag-renamed",
            json!({"owner": "orders"}),
            json!({"owner-team": "orders"}),
        ),
    ];

    for (case, stack, before_tags, after_tags) in rows {
        let router = build_router();

        let outputs = deployed(
            &router,
            case,
            "CreateStack",
            stack,
            &tagged_environment_template(before_tags),
            CREATE_COMPLETE,
        )
        .await;
        let before = outputs
            .get("CERef")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no CERef output in {outputs:?}"));
        let held = environment_tags(&router, case, &before).await;
        assert_eq!(
            &held, before_tags,
            "case {case:?}: expected exactly the declared tags on {before}, got {held}"
        );

        let outputs = deployed(
            &router,
            case,
            "UpdateStack",
            stack,
            &tagged_environment_template(after_tags),
            UPDATE_COMPLETE,
        )
        .await;
        let after = outputs
            .get("CERef")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no CERef output in {outputs:?}"));
        assert_ne!(
            after, before,
            "case {case:?}: a tag change is a REPLACEMENT, so the stack must publish another \
             environment than {before}"
        );
        let held = environment_tags(&router, case, &after).await;
        assert_eq!(
            &held, after_tags,
            "case {case:?}: expected exactly the newly declared tags on {after}, got {held}"
        );
        for key in STACK_PROVENANCE_TAG_KEYS {
            assert!(
                held.get(*key).is_none(),
                "case {case:?}: this type's provider records no {key}, got {held}"
            );
        }
        assert_eq!(
            environment_record(&router, case, &before).await,
            None,
            "case {case:?}: the environment the update replaced is taken down in the cleanup \
             phase, so AWS Batch must hold nothing for {before}"
        );
    }
}
