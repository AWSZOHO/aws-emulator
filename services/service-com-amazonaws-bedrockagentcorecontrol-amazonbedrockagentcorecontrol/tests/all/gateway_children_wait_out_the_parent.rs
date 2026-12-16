// SPDX-License-Identifier: CC0-1.0

//! What a client that creates a gateway and goes on working meets when it reaches for one of
//! that gateway's CHILDREN — a rule or a target — before the gateway has finished coming up.
//!
//! RULE: a child of a gateway is addressed only THROUGH the gateway
//! (`/gateways/{gatewayIdentifier}/rules/{ruleId}`,
//! `/gateways/{gatewayIdentifier}/targets/{targetId}/`), so every operation on one is judged
//! against the PARENT's lifecycle status before the child id is resolved: while the clock
//! still owes the gateway its transition out of `CREATING`, the call is refused the modelled
//! `ValidationException` (HTTP 400,
//! `smithy_query(query="operation",operation="DeleteGatewayRule")`) naming the status the
//! gateway is in, whether or not the gateway holds the child the path named — and that window
//! lasts through the calls the client makes after its create, not for one call. A caller told
//! instead that the CHILD is missing reads that as a teardown already done and stops; a caller
//! told the gateway is not ready yet waits for it and retries.
//!
//! The two families word that one refusal in their own sentences, which is why both are
//! driven here: the rule family names the gateway the path carried and the status it is in,
//! the target family names the operation and that status, and neither sentence is the other's.
//!
//! Nothing here writes to the store: every row drives the service over the wire and lets the
//! service's own clock decide what the gateway reports, so a window that closed inside the
//! calls a client makes fails these rows. The ORDER of the gate against the child lookup is
//! pinned on a held due instant in `tests/all/gateway_rule_status_precedes_the_rule_lookup.rs`
//! and `tests/all/gateway_target_status_precedes_the_target_lookup.rs`; the SIZE of the window
//! those rows hold open is pinned in `tests/all/gateway_transient_window.rs`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The Region every row signs for.
const REGION: &str = "us-east-1";

/// A role ARN inside `RoleArn`'s pattern `^arn:aws(-[^:]+)?:iam::([0-9]{12})?:role/.+$`.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/GatewayRole";

/// The status the clock owes a freshly created gateway, as `GatewayStatus` spells it
/// (`smithy_query(query="shape",shape="GatewayStatus")`).
const READY: &str = "READY";

/// The status a freshly created gateway reports until that transition comes due.
const CREATING: &str = "CREATING";

/// How the rule family's refusal spells that status: a sentence that talks ABOUT the status
/// names it as a word, where the target family's quotes the enum token itself.
const CREATING_IN_PROSE: &str = "Creating";

/// A `gatewayIdentifier` inside `GatewayIdentifier`'s published pattern
/// `^([0-9a-z][-]?){1,100}-[0-9a-z]{10}$` that nothing here ever creates.
const ABSENT_GATEWAY_ID: &str = "no-such-gateway-9876543210";

/// How long a poll loop keeps looking for the clock-owed transition. Generous on purpose: the
/// loop waits for the CONDITION, so only a gateway that never settles at all fails it.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop pauses before looking again.
const POLL_PAUSE: Duration = Duration::from_millis(20);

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

/// One answer: the HTTP status, the error class the protocol put in its header, and the body.
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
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
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    Answer {
        status: response.status().as_u16(),
        error_type,
        body: if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        },
    }
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A rule routing statically to one target, at a priority inside `GatewayRulePriority`'s
/// published `@range 1..1000000`.
fn rule_body() -> Value {
    json!({
        "priority": 7,
        "actions": [{"routeToTarget": {"staticRoute": {"targetName": "orders"}}}],
    })
}

/// An MCP target carrying an inline OpenAPI schema — one of `TargetConfiguration`'s shapes.
fn target_body() -> Value {
    json!({
        "name": "childwaittarget",
        "targetConfiguration": {
            "mcp": {"openApiSchema": {"inlinePayload": "{\"openapi\":\"3.0.0\"}"}}
        }
    })
}

/// A call a client makes on one of its gateway's children.
#[derive(Clone, Copy, Debug)]
enum Child {
    /// `DELETE /gateways/{gatewayIdentifier}/rules/{ruleId}`, for a `ruleId` inside
    /// `GatewayRuleId`'s published pattern
    /// `^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`.
    DeleteRule(&'static str),
    /// `DELETE /gateways/{gatewayIdentifier}/targets/{targetId}/`, for a `targetId` inside
    /// `TargetId`'s published pattern `^[0-9a-zA-Z]{10}$`.
    DeleteTarget(&'static str),
    /// `POST /gateways/{gatewayIdentifier}/rules`.
    CreateRule,
    /// `POST /gateways/{gatewayIdentifier}/targets/`.
    CreateTarget,
}

impl Child {
    /// The operation this call asks for, which every assertion of the row names.
    fn operation(self) -> &'static str {
        match self {
            Child::DeleteRule(_) => "DeleteGatewayRule",
            Child::DeleteTarget(_) => "DeleteGatewayTarget",
            Child::CreateRule => "CreateGatewayRule",
            Child::CreateTarget => "CreateGatewayTarget",
        }
    }

    /// The request itself, against `gateway`.
    fn request(self, gateway: &str) -> (&'static str, String, Option<Value>) {
        match self {
            Child::DeleteRule(rule) => (
                "DELETE",
                format!("/gateways/{gateway}/rules/{rule}"),
                None,
            ),
            Child::DeleteTarget(target) => (
                "DELETE",
                format!("/gateways/{gateway}/targets/{target}/"),
                None,
            ),
            Child::CreateRule => (
                "POST",
                format!("/gateways/{gateway}/rules"),
                Some(rule_body()),
            ),
            Child::CreateTarget => (
                "POST",
                format!("/gateways/{gateway}/targets/"),
                Some(target_body()),
            ),
        }
    }

    /// The sentence the child's own family refuses the call with while the parent gateway is
    /// in `status`: the rule family names the gateway the path carried and the status as a
    /// word, the target family the operation and the status as its enum token.
    fn refusal(self, gateway: &str, status: &str) -> String {
        match self {
            Child::DeleteRule(_) | Child::CreateRule => format!(
                "Gateway {gateway} is not in {READY} state. Current status: {CREATING_IN_PROSE}",
            ),
            Child::DeleteTarget(_) | Child::CreateTarget => {
                format!(
                    "Cannot perform operation {} when gateway is in {status} status",
                    self.operation()
                )
            }
        }
    }
}

/// One call the client makes between its own create and the child call, none of which is what
/// moves the transition.
#[derive(Clone, Copy)]
struct Visit {
    /// The operation the visit asks for, which its assertion names.
    step: &'static str,
    /// Its path, where `{gateway}` stands for the created gateway's own path.
    uri: &'static str,
    /// The HTTP status it answers.
    answers: u16,
}

const READ: Visit = Visit {
    step: "GetGateway",
    uri: "{gateway}",
    answers: 200,
};
const LIST: Visit = Visit {
    step: "ListGateways",
    uri: "/gateways/",
    answers: 200,
};
const READ_ABSENT: Visit = Visit {
    step: "GetGateway on a gateway nothing minted",
    uri: "/gateways/no-such-gateway-9876543210/",
    answers: 404,
};

/// Create a gateway and hand back its `gatewayId`, while the clock still owes it its
/// transition out of `CREATING`.
async fn creating_gateway(router: &MultiServiceRouter, name: &str) -> String {
    let created = send(
        router,
        "POST",
        "/gateways/",
        Some(&json!({"name": name, "roleArn": ROLE_ARN, "authorizerType": "AWS_IAM"})),
    )
    .await;
    assert_eq!(
        (created.status, text(&created.body, "status").as_str()),
        (202, CREATING),
        "setup {name:?}: CreateGateway is accepted and reports the transient status, got {} ({})",
        created.status,
        created.body
    );
    text(&created.body, "gatewayId")
}

/// Read the gateway again until it reports `READY`, or the deadline passes — the transition is
/// the clock's, so the loop waits for that CONDITION rather than for a span of its own.
async fn gateway_ready(router: &MultiServiceRouter, gateway: &str) {
    let started = Instant::now();
    loop {
        let answer = send(router, "GET", &format!("/gateways/{gateway}/"), None).await;
        if text(&answer.body, "status") == READY {
            return;
        }
        assert!(
            started.elapsed() <= POLL_DEADLINE,
            "setup {gateway:?}: the gateway never reported {READY}, last answer {} ({})",
            answer.status,
            answer.body
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// RULE: through every call a client makes after its own create, an operation on one of the
/// gateway's children is refused the modelled 400 naming the PARENT's status — the id of the
/// child it addressed decides nothing while the gateway is still coming up.
///
/// The rows differ along what the rule generalises over: the child family (rule, target), the
/// kind of call (a removal of a child, a create of one), the child id the path carried (the
/// all-zero rule id, every digit at its maximum, two target ids nothing minted) and the WORK
/// the client does between its create and that call (none, one read, a listing with a read and
/// a refusal, and a longer run of all three) — because none of that is what the refusal turns
/// on. Each row gets its own gateway, so the window it meets is the one its own create armed.
#[tokio::test]
async fn a_child_call_is_refused_for_the_parents_status_through_the_work_a_client_does() {
    let router = router();

    // (case, the work the client does before it reaches for the child)
    let work: [(&str, &[Visit]); 4] = [
        ("no other work", &[]),
        ("one read of the gateway", &[READ]),
        (
            "a listing, a read and a refusal",
            &[LIST, READ, READ_ABSENT],
        ),
        (
            "eight calls before coming back",
            &[READ, LIST, READ_ABSENT, READ, LIST, READ, READ_ABSENT, LIST],
        ),
    ];

    // The child calls themselves, over both families and both kinds of call.
    let children = [
        Child::DeleteRule("00000000-0000-0000-0000-000000000000"),
        Child::DeleteRule("ffffffff-ffff-ffff-ffff-ffffffffffff"),
        Child::DeleteTarget("Zz99QqAa00"),
        Child::DeleteTarget("0123456789"),
        Child::CreateRule,
        Child::CreateTarget,
    ];

    let mut index = 0;
    for (work_case, visits) in work {
        for child in children {
            let case = format!("{} after {work_case}", child.operation());
            let gateway = creating_gateway(&router, &format!("childwait{index}")).await;
            index += 1;

            for visit in visits {
                let uri = visit.uri.replace("{gateway}", &format!("/gateways/{gateway}/"));
                let answered = send(&router, "GET", &uri, None).await;
                assert_eq!(
                    answered.status, visit.answers,
                    "case {case:?}: the interleaved {} answers {}, got {} ({})",
                    visit.step, visit.answers, answered.status, answered.body
                );
            }

            let (method, uri, body) = child.request(&gateway);
            let answer = send(&router, method, &uri, body.as_ref()).await;
            let expected = child.refusal(&gateway, CREATING);
            assert_eq!(
                (
                    answer.status,
                    answer.error_type.as_str(),
                    text(&answer.body, "message")
                ),
                (400, "ValidationException", expected.clone()),
                "case {case:?}: the parent is still coming up, so the call is the modelled 400 \
                 {expected:?}, got {} {} ({})",
                answer.status,
                answer.error_type,
                answer.body
            );
        }
    }
    assert_eq!(
        index, 24,
        "case \"the table\": every row of the table ran, got {index} rows"
    );
}

/// RULE, the other half: the refusal is the PARENT's status and nothing else, so once the
/// clock has settled the gateway the same calls reach the child — a removal naming a child the
/// gateway does not hold is answered by that child family's own not-found sentence, and a
/// create of a child is served.
///
/// The rows are the same four calls the table above refuses, so the only thing that changed
/// between them is the status the parent reports.
#[tokio::test]
async fn the_same_calls_reach_the_child_once_the_clock_has_settled_the_parent() {
    let router = router();
    let gateway = creating_gateway(&router, "childwaitsettled").await;
    gateway_ready(&router, &gateway).await;

    const ABSENT_RULE: &str = "0123abcd-4567-89ef-0123-456789abcdef";
    const ABSENT_TARGET: &str = "Zz99QqAa00";

    // (case, the call, the HTTP status it answers, the error class, the message)
    let rows: [(&str, Child, u16, &str, String); 4] = [
        (
            "a rule the gateway does not hold",
            Child::DeleteRule(ABSENT_RULE),
            404,
            "ResourceNotFoundException",
            format!("GatewayRule {ABSENT_RULE} not found"),
        ),
        (
            "a target the gateway does not hold",
            Child::DeleteTarget(ABSENT_TARGET),
            404,
            "ResourceNotFoundException",
            "Failed to retrieve target because it doesn't exist. Retry the request with a \
             different resource identifier."
                .to_string(),
        ),
        ("a rule the gateway takes", Child::CreateRule, 202, "", String::new()),
        (
            "a target the gateway takes",
            Child::CreateTarget,
            202,
            "",
            String::new(),
        ),
    ];

    for (case, child, answers, error_type, message) in rows {
        let (method, uri, body) = child.request(&gateway);
        let answer = send(&router, method, &uri, body.as_ref()).await;
        assert_eq!(
            (
                answer.status,
                answer.error_type.as_str(),
                text(&answer.body, "message")
            ),
            (answers, error_type, message.clone()),
            "case {case:?}: {} against a settled parent answers {answers} {error_type:?} \
             {message:?}, got {} {} ({})",
            child.operation(),
            answer.status,
            answer.error_type,
            answer.body
        );
    }
}

/// RULE: a gateway the service does not hold at all is the GATEWAY family's own not-found,
/// which is judged before any status gate — so the parent-state refusal is never how an
/// unknown `gatewayIdentifier` is reported.
#[tokio::test]
async fn an_unknown_parent_is_the_gateway_familys_own_not_found() {
    let router = router();

    for child in [
        Child::DeleteRule("00000000-0000-0000-0000-000000000000"),
        Child::DeleteTarget("Zz99QqAa00"),
    ] {
        let (method, uri, body) = child.request(ABSENT_GATEWAY_ID);
        let answer = send(&router, method, &uri, body.as_ref()).await;
        assert_eq!(
            (
                answer.status,
                answer.error_type.as_str(),
                text(&answer.body, "message")
            ),
            (
                404,
                "ResourceNotFoundException",
                "Failed to retrieve gateway because it doesn't exist. Retry the request with a \
                 different resource identifier."
                    .to_string()
            ),
            "case {:?}: an unknown gatewayIdentifier is the gateway family's 404, got {} {} ({})",
            child.operation(),
            answer.status,
            answer.error_type,
            answer.body
        );
    }
}
