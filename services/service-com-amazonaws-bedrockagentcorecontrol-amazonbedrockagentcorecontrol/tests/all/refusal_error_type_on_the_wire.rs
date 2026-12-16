// SPDX-License-Identifier: CC0-1.0

//! What a REFUSAL of this service looks like where a client reads it: on the `restJson1`
//! wire, through [`MultiServiceRouter::dispatch`], so the protocol, the boundary constraint
//! validation and the handlers are all exercised.
//!
//! ONE RULE: a refused request is answered at the status the model gives the error shape it
//! is refused with, that shape is named BOTH in the `x-amzn-errortype` header the protocol
//! resolves an error by and in the body's `__type`, and the `message` is the sentence AWS
//! words for that error class, whose variable parts are read off the request and off stored
//! state:
//!
//! * an operation on a gateway's TARGETS attempted while the gateway that serves them has
//!   not reached a terminal status is `ValidationException` at HTTP 400 (`smithy_query(
//!   query="operation",operation="CreateGatewayTarget,SynchronizeGatewayTargets")` — both
//!   declare it with `httpError` 400 and `message` `@required`), worded "Cannot perform
//!   operation <OperationName> when gateway is in <STATUS> status": the operation named is
//!   the one the REQUEST asked for and the status is the one the parent gateway holds in
//!   STATE, spelled as the raw token its enum declares (`smithy_query(query="shape",
//!   shape="GatewayStatus")`);
//! * a `gatewayIdentifier` this account holds no gateway under is the modelled
//!   `ResourceNotFoundException` at HTTP 404 instead, so the two refusals of one route are
//!   pinned side by side;
//! * a route addressing ONE payment connector reports the CONNECTOR for a pair that resolves
//!   to nothing, whichever half of the pair is the gap: the write of it
//!   (`DeletePaymentConnector`, HTTP 404 `ResourceNotFoundException`) scoped by both path
//!   ids under the labels this surface names them with, the `@readonly` read of it in the
//!   unlabelled sentence — never the parent manager, which only a route whose subject IS the
//!   manager reports.
//!
//! The per-rule suites beside this one pin each message over its own family
//! (`gateway_target_state_refusal_wording.rs` over every status a gateway can refuse from,
//! `payment_connector_not_found_wording.rs` over the five connector routes); what this suite
//! adds is the wire FACET those read off the body alone — the `x-amzn-errortype` header,
//! which is what a client's generated error deserializer branches on — asserted across both
//! families, both error shapes and both statuses at once.
//!
//! The rows differ along what the rule generalises over: the operation attempted, the error
//! shape it is refused with, that shape's modelled status, which variable parts the message
//! carries (none, an operation name and a status, one id, two ids), and the shape of the
//! identifiers the request carries (the shortest the model admits, an underscore stem, the
//! longest stem the pattern's repetition admits).

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every request in this suite is signed for.
const REGION: &str = "us-east-1";

/// An IAM role ARN inside the modelled `RoleArn` pattern
/// `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/GatewayRole";

/// A `targetId` inside `TargetId`'s pattern `^[0-9a-zA-Z]{10}$` that nothing here creates:
/// the gateway's own status is judged before the target a path names is resolved, so a row
/// about a gateway holding no target still has an id to address.
const ABSENT_TARGET_ID: &str = "ZZZZ999999";

/// One answer: the HTTP status, the error shape the `x-amzn-errortype` header names, the
/// error shape the body's `__type` names, and the parsed body.
struct Answer {
    status: u16,
    error_type: String,
    code: String,
    body: Value,
}

impl Answer {
    /// The `message` the body carries, or the empty string when it carries none.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The service over its own engine, the way `core/router/src/lib.rs` mounts it.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service, which is what the router routes on.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

/// The last segment of a `__type` / `x-amzn-errortype` value, which both carry the error
/// shape's name in, optionally qualified by its namespace.
fn shape_name(value: &str) -> String {
    value
        .split(':')
        .next()
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
        .to_string()
}

async fn send(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<&Value>) -> Answer {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(shape_name)
        .unwrap_or_default();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    let code = parsed
        .get("__type")
        .and_then(Value::as_str)
        .map(shape_name)
        .unwrap_or_default();
    Answer {
        status,
        error_type,
        code,
        body: parsed,
    }
}

/// A `CreateGateway` body: the three members the operation makes `@required`.
fn gateway_body(name: &str) -> Value {
    json!({"name": name, "roleArn": ROLE_ARN, "authorizerType": "AWS_IAM"})
}

/// A `CreateGatewayTarget` body whose tools its own configuration declares, so nothing but
/// the gateway's state and the path decide the answer.
fn target_body(name: &str) -> Value {
    json!({
        "name": name,
        "targetConfiguration": {
            "mcp": {"openApiSchema": {"inlinePayload": "{\"openapi\":\"3.0.0\"}"}}
        }
    })
}

/// Create a gateway and answer with its `gatewayId`, WITHOUT waiting for the transition the
/// clock owes it: the status a create leaves it in is what the gating rows are about.
async fn creating_gateway(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let created = send(router, "POST", "/gateways/", Some(&gateway_body(name))).await;
    assert_eq!(
        (created.status, created.body.get("status").and_then(Value::as_str)),
        (202, Some("CREATING")),
        "setup {case:?}: the gateway must be created and still CREATING for this row to say \
         anything, got {} ({})",
        created.status,
        created.body
    );
    created
        .body
        .get("gatewayId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup {case:?}: the create reports no gatewayId, got {}", created.body))
        .to_string()
}

/// What one row attempts.
enum Attempt {
    /// A target created on a gateway this row's setup left in `CREATING`.
    CreateTargetOnCreatingGateway,
    /// The same gateway's targets synchronized, which is refused in the same sentence under
    /// its own operation name.
    SynchronizeTargetsOnCreatingGateway,
    /// A target created under a `gatewayIdentifier` no gateway of this account answers to.
    CreateTargetOnAbsentGateway { gateway: &'static str },
    /// The DELETE of one payment connector, addressed by a pair that resolves to nothing.
    DeleteConnector {
        manager: &'static str,
        connector: &'static str,
    },
    /// The `@readonly` READ of the same connector.
    ReadConnector {
        manager: &'static str,
        connector: &'static str,
    },
}

/// One row: what it attempts, and the refusal the rule owes it.
struct Row {
    case: &'static str,
    attempt: Attempt,
    status: u16,
    shape: &'static str,
    /// The message, with the row's own identifiers substituted in — never a literal taken
    /// from one recorded run.
    message: String,
}

/// Identifiers inside the modelled patterns that nothing here creates. `PaymentManagerId` is
/// `length 12..211` with `^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$`, `PaymentConnectorId` the
/// same with `_` admitted in the stem, and `GatewayIdentifier`
/// `^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$` (`smithy_query(query="shape",shape=\
/// "PaymentManagerId,PaymentConnectorId,GatewayIdentifier")`).
const ABSENT_GATEWAY: &str = "nosuchgateway-0123456789";
const ABSENT_MANAGER: &str = "nosuchmanager-0123456789";
const SHORTEST_CONNECTOR: &str = "a-0123456789";
const UNDERSCORE_CONNECTOR: &str = "my_connector-0123456789";

/// The sentence every operation of this service owes for a resource it could not look up,
/// which names the resource's own noun and echoes no identifier
/// (`src/state.rs::resource_not_found`).
fn lookup_failed(resource: &str) -> String {
    format!(
        "Failed to retrieve {resource} because it doesn't exist. Retry the request with a \
         different resource identifier."
    )
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a target created while the gateway is still being created",
            attempt: Attempt::CreateTargetOnCreatingGateway,
            status: 400,
            shape: "ValidationException",
            message: "Cannot perform operation CreateGatewayTarget when gateway is in CREATING \
                      status"
                .to_string(),
        },
        Row {
            case: "targets synchronized while the gateway is still being created",
            attempt: Attempt::SynchronizeTargetsOnCreatingGateway,
            status: 400,
            shape: "ValidationException",
            message: "Cannot perform operation SynchronizeGatewayTargets when gateway is in \
                      CREATING status"
                .to_string(),
        },
        Row {
            case: "a target created under a gatewayIdentifier no gateway answers to",
            attempt: Attempt::CreateTargetOnAbsentGateway {
                gateway: ABSENT_GATEWAY,
            },
            status: 404,
            shape: "ResourceNotFoundException",
            message: lookup_failed("gateway"),
        },
        Row {
            case: "the shortest connector id the model admits, deleted under a manager that is \
                   not there either",
            attempt: Attempt::DeleteConnector {
                manager: ABSENT_MANAGER,
                connector: SHORTEST_CONNECTOR,
            },
            status: 404,
            shape: "ResourceNotFoundException",
            message: format!(
                "Payment connector not found: connectorId={SHORTEST_CONNECTOR}, \
                 managerId={ABSENT_MANAGER}"
            ),
        },
        Row {
            case: "a connector id whose stem carries an underscore, deleted under a manager that \
                   is not there either",
            attempt: Attempt::DeleteConnector {
                manager: ABSENT_MANAGER,
                connector: UNDERSCORE_CONNECTOR,
            },
            status: 404,
            shape: "ResourceNotFoundException",
            message: format!(
                "Payment connector not found: connectorId={UNDERSCORE_CONNECTOR}, \
                 managerId={ABSENT_MANAGER}"
            ),
        },
        Row {
            case: "the same pair READ rather than deleted",
            attempt: Attempt::ReadConnector {
                manager: ABSENT_MANAGER,
                connector: UNDERSCORE_CONNECTOR,
            },
            status: 404,
            shape: "ResourceNotFoundException",
            message: format!("Payment connector not found: {UNDERSCORE_CONNECTOR}"),
        },
    ]
}

/// THE RULE, over every row: the modelled status, the shape named in the header AND in
/// `__type`, and AWS's sentence for that error class.
#[tokio::test]
async fn a_refusal_names_its_shape_in_the_header_and_in_the_body() {
    for (index, row) in rows().into_iter().enumerate() {
        let Row {
            case,
            attempt,
            status,
            shape,
            message,
        } = row;
        let router = router();

        let refused = match attempt {
            Attempt::CreateTargetOnCreatingGateway => {
                let gateway =
                    creating_gateway(&router, case, &format!("errortyperow{index}")).await;
                send(
                    &router,
                    "POST",
                    &format!("/gateways/{gateway}/targets/"),
                    Some(&target_body("refusedtarget")),
                )
                .await
            }
            Attempt::SynchronizeTargetsOnCreatingGateway => {
                let gateway =
                    creating_gateway(&router, case, &format!("errortyperow{index}")).await;
                send(
                    &router,
                    "PUT",
                    &format!("/gateways/{gateway}/synchronizeTargets"),
                    Some(&json!({"targetIdList": [ABSENT_TARGET_ID]})),
                )
                .await
            }
            Attempt::CreateTargetOnAbsentGateway { gateway } => {
                send(
                    &router,
                    "POST",
                    &format!("/gateways/{gateway}/targets/"),
                    Some(&target_body("refusedtarget")),
                )
                .await
            }
            Attempt::DeleteConnector { manager, connector } => {
                send(
                    &router,
                    "DELETE",
                    &format!("/payments/managers/{manager}/connectors/{connector}"),
                    None,
                )
                .await
            }
            Attempt::ReadConnector { manager, connector } => {
                send(
                    &router,
                    "GET",
                    &format!("/payments/managers/{manager}/connectors/{connector}"),
                    None,
                )
                .await
            }
        };

        assert_eq!(
            refused.status, status,
            "case {case:?}: expected HTTP {status}, got {} ({})",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_type, shape,
            "case {case:?}: expected the x-amzn-errortype header to name {shape}, got {:?} ({})",
            refused.error_type, refused.body
        );
        assert_eq!(
            refused.code, shape,
            "case {case:?}: expected __type to name {shape}, got {:?} ({})",
            refused.code, refused.body
        );
        assert_eq!(
            refused.message(),
            message,
            "case {case:?}: expected {message:?}, got {:?}",
            refused.message()
        );
    }
}

/// A refused request WRITES nothing: the target a gating refusal turned away is not there to
/// be listed afterwards, so the refusal is a pre-condition and not a cosmetic answer over a
/// create that happened anyway.
#[tokio::test]
async fn a_target_refused_by_the_gateways_status_is_never_stored() {
    let case = "a target refused while the gateway is still being created";
    let router = router();
    let gateway = creating_gateway(&router, case, "refusedwritesnothing").await;

    let refused = send(
        &router,
        "POST",
        &format!("/gateways/{gateway}/targets/"),
        Some(&target_body("neverstored")),
    )
    .await;
    assert_eq!(
        (refused.status, refused.error_type.as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected the modelled 400 ValidationException, got {} {:?} ({})",
        refused.status,
        refused.error_type,
        refused.body
    );
    assert!(
        refused.body.get("targetId").is_none(),
        "case {case:?}: a refused create reports no target, got {}",
        refused.body
    );

    // The gateway's own listing of its targets is the reader that would hold one had the
    // refused create written it (`GET /gateways/{gatewayIdentifier}/targets/`, `items`
    // `@required`, `smithy_query(query="operation",operation="ListGatewayTargets")`).
    let listed = send(&router, "GET", &format!("/gateways/{gateway}/targets/"), None).await;
    let items = listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .map(Vec::len);
    assert_eq!(
        (listed.status, items),
        (200, Some(0)),
        "case {case:?}: the gateway holds no target after the refusal, got {} ({})",
        listed.status,
        listed.body
    );
}
