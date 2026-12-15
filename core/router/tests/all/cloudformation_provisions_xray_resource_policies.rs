// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares an `AWS::XRay::ResourcePolicy` really stores the
//! policy in AWS X-Ray, and the name the stack publishes is the one that service lists it
//! under.
//!
//! The rule under test: **a resource of a type this emulator provisions is created in the
//! service that OWNS it, through that service's own public API, under the configuration the
//! template declared — so once the stack reports `CREATE_COMPLETE` the owning service's own
//! reads resolve the resource, a changed declaration reaches that same resource, a changed
//! NAME replaces it, and deleting the stack removes it there.** Two crates have to agree for
//! that to hold (CloudFormation makes the calls, X-Ray stores the policy and counts its
//! revisions), so the suite lives here rather than in either crate.
//!
//! The rows of the deploy table differ along what the rule generalises over: whether the
//! template NAMES the policy or leaves CloudFormation to generate its name, whether the
//! document is declared as the TEXT of a policy or as an inline document, whether the
//! lockout waiver is declared, which intrinsic the output publishes (`Ref`), the template
//! spelling (JSON or YAML) and the Region it deploys in.
//!
//! The update table's rows differ along WHICH property the second template changes: the
//! document, which the policy takes anew in place, and the name, which asks for a different
//! policy and replaces the resource.
//!
//! The refusal row is a document X-Ray itself will not take, which fails the RESOURCE and
//! rolls the stack back — never the `Template format error: Unrecognized resource types` a
//! type CloudFormation does not know is refused with, which no row here may ever see.
//!
//! Every wait polls the CONDITION the stack's own clock decides; nothing sleeps for a span
//! or asserts how long a step took.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery form encoder and the XML element readers this crate writes ONCE
// (`tests/all/query_wire.rs`).
use super::query_wire::{form_encode, opt_element, outputs_of, physical_ids_of};

/// How long a stack is given to reach a terminal status, and how long between two looks.
/// The deadline is only a safety net, far above the clock-owed span a stack transition
/// takes, so a loaded host cannot decide the outcome.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for a type AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The resource type under test.
const RESOURCE_POLICY: &str = "AWS::XRay::ResourcePolicy";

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
    router.register_service(service_com_amazonaws_xray_awsxray::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region`, which
/// is what routes the request and what each handler reads its Region from.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire, signed for `region`.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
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
        .header("host", format!("cloudformation.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation", region))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = String::from_utf8_lossy(response.body()).to_string();
    (status, payload)
}

/// Call one X-Ray operation over its restJson1 wire, signed for `region`.
async fn xray(router: &MultiServiceRouter, region: &str, uri: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(uri)
        .header("host", format!("xray.{region}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("xray", region))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// X-Ray's own report of the policy `name` names, or `None` where that service holds none:
/// read out of the account's listing, which is the read that service publishes.
async fn read_policy(router: &MultiServiceRouter, region: &str, name: &str) -> Option<Value> {
    let (status, answered) = xray(router, region, "/ListResourcePolicies", &json!({})).await;
    assert_eq!(
        status, 200,
        "ListResourcePolicies must answer 200, got {status} with body {answered}"
    );
    answered
        .get("ResourcePolicies")
        .and_then(Value::as_array)
        .and_then(|policies| {
            policies
                .iter()
                .find(|policy| policy.get("PolicyName").and_then(Value::as_str) == Some(name))
        })
        .cloned()
}

/// The stack's `StackStatus` once it is out of its `_IN_PROGRESS` statuses, with the whole
/// `DescribeStacks` answer it was read from.
async fn settled_stack(router: &MultiServiceRouter, region: &str, stack: &str) -> (String, String) {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (_, described) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack)]).await;
        let status = opt_element(&described, "StackStatus").unwrap_or_default();
        if !status.ends_with("_IN_PROGRESS") || Instant::now() >= deadline {
            return (status, described);
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The physical id the stack reports for `logical_id`.
async fn physical_id(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    logical_id: &str,
) -> String {
    let (status, resources) =
        cloudformation(router, region, "DescribeStackResources", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "DescribeStackResources must answer 200, got {status} with body {resources}"
    );
    physical_ids_of(&resources)
        .get(logical_id)
        .cloned()
        .unwrap_or_else(|| panic!("no physical id for {logical_id} in {resources}"))
}

/// The document a row expects X-Ray to hold: the text a declaration states as text, or the
/// one JSON document an inline declaration renders to.
fn assert_document(case: &str, declared: &Value, reported: &Value) {
    let held = reported
        .get("PolicyDocument")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no PolicyDocument in {reported}"));
    match declared {
        // A declaration stating the TEXT of a policy is stored byte for byte.
        Value::String(text) => assert_eq!(
            held, text,
            "case {case:?}: expected the declared document {text:?}, got {held:?}"
        ),
        // A declaration stating the document itself is stored as the JSON of it, so what the
        // policy says is what is compared rather than one writer's member order.
        document => {
            let parsed: Value = serde_json::from_str(held)
                .unwrap_or_else(|_| panic!("case {case:?}: {held:?} is not a JSON document"));
            assert_eq!(
                &parsed, document,
                "case {case:?}: expected the declared document {document}, got {held:?}"
            );
        }
    }
}

/// One row of the deploy table: a template, and what the rule says the policy it declares
/// must then be.
struct Row {
    case: &'static str,
    region: &'static str,
    /// The template body, in the form the row writes it (JSON or YAML).
    template: fn() -> String,
    /// The name the template declares, or `None` for a template that names no policy —
    /// whose policy carries the name CloudFormation generated.
    declared_name: Option<&'static str>,
    /// The document the template declares, as the template states it.
    declared_document: fn() -> Value,
}

/// The grant every row declares: an X-Ray resource policy lets another account send trace
/// data in.
fn grant(account: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "CrossAccountTraceIngestion",
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{account}:root") },
            "Action": ["xray:PutTraceSegments", "xray:PutTelemetryRecords"]
        }]
    })
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a named policy whose document is declared as text, read with Ref",
            region: "us-east-1",
            template: || {
                json!({
                    "AWSTemplateFormatVersion": "2010-09-09",
                    "Description": "an X-Ray resource policy",
                    "Resources": {
                        "TracePolicy": {
                            "Type": RESOURCE_POLICY,
                            "Properties": {
                                "PolicyName": "cross-account-traces",
                                "PolicyDocument": grant("111111111111").to_string()
                            }
                        }
                    },
                    "Outputs": {
                        "PolicyRef": { "Value": { "Ref": "TracePolicy" } }
                    }
                })
                .to_string()
            },
            declared_name: Some("cross-account-traces"),
            declared_document: || Value::String(grant("111111111111").to_string()),
        },
        Row {
            case: "a policy whose document is declared inline, with the lockout check waived",
            region: "eu-west-1",
            template: || {
                json!({
                    "Resources": {
                        "TracePolicy": {
                            "Type": RESOURCE_POLICY,
                            "Properties": {
                                "PolicyName": "inline.document+policy",
                                "PolicyDocument": grant("222222222222"),
                                "BypassPolicyLockoutCheck": true
                            }
                        }
                    },
                    "Outputs": {
                        "PolicyRef": { "Value": { "Ref": "TracePolicy" } }
                    }
                })
                .to_string()
            },
            declared_name: Some("inline.document+policy"),
            declared_document: || grant("222222222222"),
        },
        Row {
            case: "a policy in YAML that the template does not name, so CloudFormation names it",
            region: "ap-southeast-2",
            template: || {
                [
                    "Resources:",
                    "  TracePolicy:",
                    "    Type: AWS::XRay::ResourcePolicy",
                    "    Properties:",
                    &format!(
                        "      PolicyDocument: '{}'",
                        grant("333333333333").to_string().replace('\'', "''")
                    ),
                    "Outputs:",
                    "  PolicyRef:",
                    "    Value: !Ref TracePolicy",
                    "",
                ]
                .join("\n")
            },
            declared_name: None,
            declared_document: || Value::String(grant("333333333333").to_string()),
        },
    ]
}

#[tokio::test]
async fn a_stack_provisions_the_xray_resource_policy_its_template_declares() {
    let router = build_router();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let region = row.region;
        let stack_name = format!("xray-policy-stack-{index}");

        let (status, body) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[
                ("StackName", &stack_name),
                ("TemplateBody", &(row.template)()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );
        assert!(
            !body.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: a type AWS publishes must never be refused as unrecognized, got {body}"
        );

        let (stack_status, described) = settled_stack(&router, region, &stack_name).await;
        assert_eq!(
            stack_status, "CREATE_COMPLETE",
            "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {described}"
        );

        // The type's identity is the policy's NAME: the one the template asked for, or the
        // one CloudFormation generated for a template that named none.
        let identity = physical_id(&router, region, &stack_name, "TracePolicy").await;
        if let Some(declared) = row.declared_name {
            assert_eq!(
                identity, declared,
                "case {case:?}: expected the physical id to be the declared name"
            );
        } else {
            assert!(
                identity.starts_with(&stack_name) && identity.len() <= 128,
                "case {case:?}: expected a generated name inside the published 1..128 bound, got \
                 {identity:?}"
            );
        }
        assert_eq!(
            outputs_of(&described).get("PolicyRef"),
            Some(&identity),
            "case {case:?}: expected Ref to resolve to the policy name {identity:?}, got \
             {described}"
        );

        // X-Ray itself holds the policy, under that name, carrying the declared document and
        // the first revision of a policy nothing had written before.
        let reported = read_policy(&router, region, &identity)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: X-Ray holds no policy named {identity}"));
        assert_document(case, &(row.declared_document)(), &reported);
        assert_eq!(
            reported.get("PolicyRevisionId").and_then(Value::as_str),
            Some("1"),
            "case {case:?}: expected the first revision of a newly stored policy, got {reported}"
        );

        // Deleting the stack removes the policy X-Ray holds for it.
        let (status, body) =
            cloudformation(&router, region, "DeleteStack", &[("StackName", &stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {body}"
        );
        let (stack_status, _) = settled_stack(&router, region, &stack_name).await;
        assert!(
            stack_status.is_empty() || stack_status == "DELETE_COMPLETE",
            "case {case:?}: expected the stack to be deleted, got {stack_status:?}"
        );
        assert!(
            read_policy(&router, region, &identity).await.is_none(),
            "case {case:?}: expected X-Ray to hold no policy named {identity} once the stack was \
             deleted"
        );
    }
}

/// The one template the update table deploys, with the name and the document each revision
/// of it declares.
fn update_template(name: &str, account: &str) -> String {
    json!({
        "Resources": {
            "TracePolicy": {
                "Type": RESOURCE_POLICY,
                "Properties": {
                    "PolicyName": name,
                    "PolicyDocument": grant(account).to_string()
                }
            }
        },
        "Outputs": { "PolicyRef": { "Value": { "Ref": "TracePolicy" } } }
    })
    .to_string()
}

#[tokio::test]
async fn a_changed_document_reaches_the_policy_and_a_changed_name_replaces_it() {
    let router = build_router();
    let region = "us-east-2";
    let stack = "xray-policy-updates";

    let (status, body) = cloudformation(
        &router,
        region,
        "CreateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", &update_template("updated-policy", "111111111111")),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    let (stack_status, described) = settled_stack(&router, region, stack).await;
    assert_eq!(
        stack_status, "CREATE_COMPLETE",
        "expected the stack to reach CREATE_COMPLETE, got {described}"
    );

    // 1. A CHANGED DOCUMENT reaches the policy the stack already stored: the same name, the
    //    new grant, and the revision counted up — which is what says the policy was written
    //    anew rather than created a second time.
    let (status, body) = cloudformation(
        &router,
        region,
        "UpdateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", &update_template("updated-policy", "444444444444")),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from UpdateStack, got {status} with body {body}"
    );
    let (stack_status, described) = settled_stack(&router, region, stack).await;
    assert_eq!(
        stack_status, "UPDATE_COMPLETE",
        "expected the stack to reach UPDATE_COMPLETE, got {described}"
    );
    assert_eq!(
        physical_id(&router, region, stack, "TracePolicy").await,
        "updated-policy",
        "expected the in-place update to keep the policy's identity"
    );
    let reported = read_policy(&router, region, "updated-policy")
        .await
        .expect("X-Ray must still hold the policy");
    assert_document(
        "an in-place document change",
        &Value::String(grant("444444444444").to_string()),
        &reported,
    );
    assert_eq!(
        reported.get("PolicyRevisionId").and_then(Value::as_str),
        Some("2"),
        "expected the second revision of the policy the stack already had, got {reported}"
    );

    // 2. A CHANGED NAME asks for a different policy: the stack publishes the new name, X-Ray
    //    holds a policy under it at its own first revision, and the one it superseded is gone.
    let (status, body) = cloudformation(
        &router,
        region,
        "UpdateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", &update_template("renamed-policy", "444444444444")),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from the renaming UpdateStack, got {status} with body {body}"
    );
    let (stack_status, described) = settled_stack(&router, region, stack).await;
    assert_eq!(
        stack_status, "UPDATE_COMPLETE",
        "expected the renaming update to reach UPDATE_COMPLETE, got {described}"
    );
    assert_eq!(
        physical_id(&router, region, stack, "TracePolicy").await,
        "renamed-policy",
        "expected the rename to replace the resource with one of the new name"
    );
    assert_eq!(
        outputs_of(&described).get("PolicyRef"),
        Some(&"renamed-policy".to_string()),
        "expected Ref to resolve to the new name, got {described}"
    );
    let renamed = read_policy(&router, region, "renamed-policy")
        .await
        .expect("X-Ray must hold the renamed policy");
    assert_eq!(
        renamed.get("PolicyRevisionId").and_then(Value::as_str),
        Some("1"),
        "expected the replacement to be a policy of its own, got {renamed}"
    );
    // The cleanup of a replaced resource is due at an instant the stack records, so what is
    // waited for is the superseded policy being gone.
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    while read_policy(&router, region, "updated-policy").await.is_some() {
        assert!(
            Instant::now() < deadline,
            "expected the superseded policy to be deleted from X-Ray"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    // 3. And deleting the stack takes the policy in force with it.
    let (status, body) =
        cloudformation(&router, region, "DeleteStack", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from DeleteStack, got {status} with body {body}"
    );
    settled_stack(&router, region, stack).await;
    assert!(
        read_policy(&router, region, "renamed-policy").await.is_none(),
        "expected X-Ray to hold no policy once the stack was deleted"
    );
}

#[tokio::test]
async fn a_document_xray_refuses_fails_the_resource_and_rolls_the_stack_back() {
    let router = build_router();
    let region = "us-west-2";
    let stack = "xray-policy-refused";
    // A document that is not a policy at all, which X-Ray's own validation is what refuses.
    let template = json!({
        "Resources": {
            "TracePolicy": {
                "Type": RESOURCE_POLICY,
                "Properties": {
                    "PolicyName": "refused-policy",
                    "PolicyDocument": "this is not a policy document"
                }
            }
        }
    })
    .to_string();

    let (status, body) = cloudformation(
        &router,
        region,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", &template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "expected HTTP 200 from CreateStack, got {status} with body {body}"
    );
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "a type AWS publishes must never be refused as unrecognized, got {body}"
    );

    let (stack_status, described) = settled_stack(&router, region, stack).await;
    assert_eq!(
        stack_status, "ROLLBACK_COMPLETE",
        "expected the failed create to be rolled back, got {described}"
    );

    // The resource's own event carries X-Ray's refusal in the envelope this type's provider
    // words it in, so a client reads WHICH service refused the declaration and under which
    // class: that service states no message for this refusal, so what the provider quotes is
    // the sentence an SDK states in place of one, naming the code.
    let (_, events) =
        cloudformation(&router, region, "DescribeStackEvents", &[("StackName", stack)]).await;
    assert!(
        events.contains(
            "Invalid request provided: Service returned error code \
             MalformedPolicyDocumentException (Service: XRay, Status Code: 400"
        ),
        "expected the failed resource to report X-Ray's own refusal, got {events}"
    );
    assert!(
        events.contains("HandlerErrorCode: InvalidRequest"),
        "expected the failure to be classified as an invalid request, got {events}"
    );

    // And nothing was stored: a stack that rolled back publishes no policy.
    assert!(
        read_policy(&router, region, "refused-policy").await.is_none(),
        "expected X-Ray to hold no policy for a declaration it refused"
    );
}
