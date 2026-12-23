// SPDX-License-Identifier: CC0-1.0

//! The modelled `@default`s of the upstream model, end to end over HTTP.
//!
//! The rule, one level above any one member: a member the wire may omit because the model
//! declares a `@default` for it is reported by a READ of the resource with THAT MODELLED
//! value — not with the zero value of the type it is rendered as — and with the caller's own
//! value when the request named one. The default belongs to the member, not to the
//! operation, so the rule holds wherever the member sits and whatever its type.
//!
//! The rows differ along what the rule generalises over: the resource family (browser,
//! gateway, harness), the member's type (a boolean, an integer, an enum), how deep in the
//! request it sits (at the top of the request, one structure down, or a structure inside a
//! union inside a list), and whether the request named a value or left the member to its
//! default. The defaults asserted here are the ones the model declares for those members
//! (`smithy_query(query="shape", shape="RecordingConfig,HarnessHookLambdaTarget,\
//! CreateGatewayRequest")`: `enabled` false, `timeoutSeconds` 60, `failureMode` `deny`,
//! `protocolType` `MCP`), and the rows that name a value instead name one the model admits
//! beside the default (`HarnessHookFailureMode` is `allow | deny`, and
//! `HarnessHookLambdaTarget$timeoutSeconds` is `@range(1..900)`).
//!
//! Two of the rows carry the weight of the rule: `timeoutSeconds` and `failureMode` are
//! rendered as an `i32` and a `String`, whose zero values — 0 and the empty string — are
//! NOT what the model declares, so a read reporting the modelled 60 and `deny` can only come
//! from the model.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region the rows sign for.
const REGION: &str = "us-east-1";

/// The account the emulator mints its ARNs under, and the one the roles and functions these
/// rows name belong to.
const ACCOUNT: &str = "000000000000";

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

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
        .header("host", "bedrock-agentcore-control.amazonaws.com")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=deadbeef"
            ),
        );
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One row: a create, and the members a read of what it created must report.
struct Row {
    /// What the row is, named in every assertion it makes.
    case: &'static str,
    /// The create's request line.
    method: &'static str,
    uri: &'static str,
    /// The create's body, carrying the member under test or leaving it out.
    body: Value,
    /// The status the create answers with.
    created: u16,
    /// Where the create reports the id a read addresses the resource by.
    id_pointer: &'static str,
    /// The read's URI, with `{id}` standing for that id.
    read_uri: &'static str,
    /// The members the read must report, as (JSON pointer, value).
    reported: Vec<(&'static str, Value)>,
}

/// A `CreateBrowser` body carrying `extra` beyond the members the operation requires.
fn browser(name: &str, extra: Value) -> Value {
    let mut body = json!({
        "name": name,
        "networkConfiguration": {"networkMode": "PUBLIC"},
        "executionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/BrowserRole"),
    });
    for (member, value) in extra.as_object().expect("the extra members are an object") {
        body[member] = value.clone();
    }
    body
}

/// A `CreateGateway` body that names no `protocolType`, so the member is left to the
/// default the model declares for it.
fn gateway(name: &str) -> Value {
    json!({
        "name": name,
        "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/GatewayRole"),
        "authorizerType": "CUSTOM_JWT",
        "authorizerConfiguration": {"customJWTAuthorizer": {
            "discoveryUrl": "https://idp.example.test/.well-known/openid-configuration",
            "allowedClients": ["client-1"],
        }},
    })
}

/// A `CreateHarness` body whose single hook points at a Lambda target configured as `target`
/// says.
fn harness_with_hook(name: &str, target: Value) -> Value {
    json!({
        "harnessName": name,
        "executionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/HarnessRole"),
        "model": {"bedrockModelConfig": {"modelId": "amazon.nova-pro-v1:0"}},
        "hooks": [{"beforeInvocation": {"name": "audit", "target": {"lambda": target}}}],
    })
}

/// The Lambda function a hook target names, inside `HarnessLambdaFunctionArn`'s pattern.
fn hook_function_arn() -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:HookTarget")
}

/// Where a `GetHarness` response reports the two defaulted members of the single hook's
/// Lambda target.
const HOOK_TIMEOUT: &str = "/harness/hooks/0/beforeInvocation/target/lambda/timeoutSeconds";
const HOOK_FAILURE_MODE: &str = "/harness/hooks/0/beforeInvocation/target/lambda/failureMode";

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a browser whose recording configuration names no flag",
            method: "PUT",
            uri: "/browsers",
            body: browser("defaultrecording", json!({"recording": {}})),
            created: 202,
            id_pointer: "/browserId",
            read_uri: "/browsers/{id}",
            reported: vec![("/recording/enabled", json!(false))],
        },
        Row {
            case: "a browser that turns recording on",
            method: "PUT",
            uri: "/browsers",
            body: browser("enabledrecording", json!({"recording": {"enabled": true}})),
            created: 202,
            id_pointer: "/browserId",
            read_uri: "/browsers/{id}",
            reported: vec![("/recording/enabled", json!(true))],
        },
        Row {
            case: "a browser that turns signing on",
            method: "PUT",
            uri: "/browsers",
            body: browser("enabledsigning", json!({"browserSigning": {"enabled": true}})),
            created: 202,
            id_pointer: "/browserId",
            read_uri: "/browsers/{id}",
            reported: vec![("/browserSigning/enabled", json!(true))],
        },
        Row {
            case: "a gateway that names no protocol type",
            method: "POST",
            uri: "/gateways/",
            body: gateway("defaultprotocol"),
            created: 202,
            id_pointer: "/gatewayId",
            read_uri: "/gateways/{id}/",
            reported: vec![("/protocolType", json!("MCP"))],
        },
        Row {
            case: "a hook target that names neither its timeout nor its failure mode",
            method: "POST",
            uri: "/harnesses",
            body: harness_with_hook("defaulthook", json!({"arn": hook_function_arn()})),
            created: 201,
            id_pointer: "/harness/harnessId",
            read_uri: "/harnesses/{id}",
            reported: vec![(HOOK_TIMEOUT, json!(60)), (HOOK_FAILURE_MODE, json!("deny"))],
        },
        Row {
            case: "a hook target that names both",
            method: "POST",
            uri: "/harnesses",
            body: harness_with_hook(
                "configuredhook",
                json!({
                    "arn": hook_function_arn(),
                    "timeoutSeconds": 900,
                    "failureMode": "allow",
                }),
            ),
            created: 201,
            id_pointer: "/harness/harnessId",
            read_uri: "/harnesses/{id}",
            reported: vec![(HOOK_TIMEOUT, json!(900)), (HOOK_FAILURE_MODE, json!("allow"))],
        },
    ]
}

/// RULE: a member the model gives a `@default` reads back with that modelled default when
/// the create named no value for it, and with the caller's value when the create named one.
#[tokio::test]
async fn a_defaulted_member_reads_back_as_the_model_declares_it() {
    let router = router();

    for row in rows() {
        let case = row.case;
        let (status, created) = send(&router, row.method, row.uri, Some(&row.body)).await;
        assert_eq!(
            status, row.created,
            "case {case:?}: expected HTTP {} from the create, got {status} ({created})",
            row.created
        );
        let id = created
            .pointer(row.id_pointer)
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected an id at {}, got {created}",
                    row.id_pointer
                )
            });

        let (status, read) = send(&router, "GET", &row.read_uri.replace("{id}", id), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the read, got {status} ({read})"
        );
        for (pointer, expected) in &row.reported {
            let actual = read.pointer(pointer).cloned().unwrap_or(Value::Null);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected {pointer} to read back as {expected}, got {actual}"
            );
        }
    }
}
