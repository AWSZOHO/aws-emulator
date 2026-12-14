// SPDX-License-Identifier: CC0-1.0

//! How this data plane WORDS the refusals of its runtime, recommendation, memory-record and
//! identity surfaces, driven end to end over HTTP.
//!
//! THE RULES under test, one per surface:
//!
//! 1. a stop addressed to a runtime session that is not running names the SESSION the request
//!    carried and nothing else — a session no invocation established and one a stop already
//!    ended are the same answer, because neither is running;
//! 2. a recommendation lookup that missed names the identifier KEYED by the member that
//!    carried it, so the sentence states which identifier of the request did not resolve;
//! 3. a `@required` member the memory-record search did not carry is reported as a missing
//!    FIELD naming that member, while a member that IS carried and breaks a constraint of its
//!    own keeps the constraint envelope — "you sent no field" and "your value is wrong" are
//!    two refusals;
//! 4. a call of the identities CREDENTIAL surface that provides no credential provider to
//!    speak for is UNAUTHORIZED, ahead of the length and pattern that member's shape
//!    declares, and a call that provides one is judged on everything else.
//!
//! The rows span what each rule generalises over: which session the stop addressed and why it
//! is not running, which identifier a lookup missed on, which member of a search was absent
//! and at what depth, and which of the three credential operations was called with which form
//! of absent name.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves
//! with, so the status, the error code and the body a client sees are what is asserted.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control;

use super::harness::label;

/// The region every case signs for.
const REGION: &str = "us-east-1";

/// The header a runtime session travels in, on the request and on the response (source:
/// `smithy_query(query="operation", operation="StopRuntimeSession")`, member
/// `runtimeSessionId`).
const SESSION_HEADER: &str = "X-Amzn-Bedrock-AgentCore-Runtime-Session-Id";

/// The role a created runtime carries, inside `RoleArn`'s own pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/AgentRuntimeRole";

/// The `AgentManagedRuntimeType` the code deployment below names (source:
/// `smithy_query(query="shape", shape="AgentManagedRuntimeType")`).
const PYTHON_RUNTIME: &str = "PYTHON_3_12";

/// A `memoryId` inside the shape's own pattern (source: `smithy_query(query="operation",
/// operation="RetrieveMemoryRecords")`), which the refusals below never get far enough to
/// resolve.
const MEMORY: &str = "refusalmemory-0123456789";

/// The emulator: the DATA plane under test plus the CONTROL plane that owns agent runtimes,
/// over one shared engine, exactly as the router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(control::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// One HTTP exchange.
struct Call {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Call {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn header(&self, name: &str) -> String {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    }

    /// The modelled error code of a refusal: the `x-amzn-errortype` header restJson1 sets,
    /// else the body's `__type`. The header may be `shape`, `ns#shape` or `shape:url`, so the
    /// shape is read out of all three forms.
    fn error_code(&self) -> String {
        let header = self.header("x-amzn-errortype");
        let code = if header.is_empty() {
            self.json()
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        } else {
            header
        };
        let shape = code.split(':').next().unwrap_or_default();
        shape.rsplit(['#', '/']).next().unwrap_or_default().to_string()
    }

    /// The sentence a refusal carries, under either spelling of the key: the modelled
    /// `message`, or the capitalised `Message` the identity surface answers.
    fn message(&self) -> String {
        let body = self.json();
        for key in ["message", "Message"] {
            if let Some(text) = body.get(key).and_then(Value::as_str) {
                return text.to_string();
            }
        }
        String::new()
    }
}

/// Send one request to either plane; the HOST is what separates the two planes that share
/// this signing name.
async fn send(
    router: &MultiServiceRouter,
    host: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> Call {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(value.to_string())
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = router
        .dispatch(request.body(payload).expect("build the request"))
        .await;
    let (parts, body) = response.into_parts();
    Call {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// A request to the DATA plane under test.
async fn data_plane(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> Call {
    send(
        router,
        &format!("bedrock-agentcore.{REGION}.amazonaws.com"),
        method,
        path,
        headers,
        body,
    )
    .await
}

/// `PUT /runtimes/` on the CONTROL plane — `CreateAgentRuntime` — and the ARN it minted.
async fn create_runtime(router: &MultiServiceRouter, name: &str) -> String {
    let created = send(
        router,
        &format!("bedrock-agentcore-control.{REGION}.amazonaws.com"),
        "PUT",
        "/runtimes/",
        &[],
        Some(json!({
            "agentRuntimeName": name,
            "roleArn": ROLE_ARN,
            "agentRuntimeArtifact": {"codeConfiguration": {
                "code": {"s3": {"bucket": "agent-code", "prefix": "probe/"}},
                "runtime": PYTHON_RUNTIME,
                "entryPoint": ["main.py"],
            }},
            "networkConfiguration": {"networkMode": "PUBLIC"},
        })),
    )
    .await;
    assert_eq!(
        created.status,
        202,
        "setup: CreateAgentRuntime({name:?}) must be accepted, got {} with {:?}",
        created.status,
        created.json()
    );
    created.json()["agentRuntimeArn"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "setup: CreateAgentRuntime answered no ARN: {:?}",
                created.json()
            )
        })
        .to_string()
}

/// `POST /runtimes/{agentRuntimeArn}/stopruntimesession` (source:
/// `smithy_query(query="operation", operation="StopRuntimeSession")`).
async fn stop_session(router: &MultiServiceRouter, runtime: &str, session: &str) -> Call {
    data_plane(
        router,
        "POST",
        &format!("/runtimes/{}/stopruntimesession", label(runtime)),
        &[(SESSION_HEADER, session)],
        Some(json!({})),
    )
    .await
}

/// RULE 1: a stop addressed to a session that is not running is the modelled 404 naming that
/// session alone — whether no invocation ever established it or a stop already ended it.
#[tokio::test]
async fn a_stop_of_a_session_that_is_not_running_names_the_session_alone() {
    let router = emulator();
    let runtime = create_runtime(&router, "stopWordingProbe").await;

    // A session an invocation of the runtime established, which the first stop ends.
    let established = "stop-wording-session-0123456789012";
    let invoked = data_plane(
        &router,
        "POST",
        &format!("/runtimes/{}/commands", label(&runtime)),
        &[(SESSION_HEADER, established)],
        Some(json!({"command": "echo hi"})),
    )
    .await;
    assert_eq!(
        invoked.status,
        200,
        "setup: the invocation that establishes the session must be served, got {} with {}",
        invoked.status,
        String::from_utf8_lossy(&invoked.body)
    );
    let stopped = stop_session(&router, &runtime, established).await;
    assert_eq!(
        stopped.status,
        200,
        "setup: the stop of a running session must be served, got {} with {:?}",
        stopped.status,
        stopped.json()
    );

    // (case, the session the stop addresses)
    let rows: [(&str, &str); 3] = [
        ("a session a stop already ended", established),
        (
            "a session no invocation established",
            "stop-wording-unknown-000000000000",
        ),
        (
            "a session id of the longest form a caller may send",
            "stop-wording-long-session-id-which-goes-on-and-on-0123456789",
        ),
    ];
    for (case, session) in rows {
        let refused = stop_session(&router, &runtime, session).await;
        assert_eq!(
            (refused.status, refused.error_code(), refused.message()),
            (
                404,
                "ResourceNotFoundException".to_string(),
                format!("Session {session} not found or has been terminated")
            ),
            "case {case:?}: expected the 404 naming the session alone, got {} {:?} with {:?}",
            refused.status,
            refused.error_code(),
            refused.json()
        );
        assert!(
            !refused.message().contains(&runtime),
            "case {case:?}: expected the agent not to be named, got {:?}",
            refused.message()
        );
    }
}

/// RULE 2: a recommendation lookup that missed names the identifier keyed by the member that
/// carried it.
#[tokio::test]
async fn a_recommendation_lookup_that_missed_keys_the_identifier_by_its_member() {
    let router = emulator();

    // (case, the `recommendationId` the path carried — each inside the shape's own pattern,
    //  source: smithy_query query="operation" operation="GetRecommendation")
    let rows: [(&str, &str); 3] = [
        ("an id nothing minted", "absent_job-0A1B2C3D4E"),
        ("an id of one character before its suffix", "a-ZZZZZZZZZZ"),
        (
            "an id of the longest name the pattern admits",
            "a-recommendation-name-that-runs-to-the-published-0A1B2C3D4E",
        ),
    ];
    for (case, recommendation_id) in rows {
        let refused = data_plane(
            &router,
            "GET",
            &format!("/recommendations/{}", label(recommendation_id)),
            &[],
            None,
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code(), refused.message()),
            (
                404,
                "ResourceNotFoundException".to_string(),
                format!("Recommendation not found: recommendationId={recommendation_id}")
            ),
            "case {case:?}: expected the keyed identifier, got {} {:?} with {:?}",
            refused.status,
            refused.error_code(),
            refused.json()
        );
    }
}

/// RULE 3: the search criteria a request did not carry is reported as a missing FIELD, while
/// a member that IS carried and breaks its own constraint keeps the envelope.
#[tokio::test]
async fn an_absent_search_criteria_is_reported_as_the_missing_field_it_is() {
    let router = emulator();

    // (case, the body the retrieval carried, the sentence it earns)
    let rows: Vec<(&str, Value, String)> = vec![
        (
            "no search criteria at all",
            json!({}),
            "Missing required field: searchCriteria".to_string(),
        ),
        (
            "no search criteria beside a namespace",
            json!({"namespace": "/refusals/"}),
            "Missing required field: searchCriteria".to_string(),
        ),
        (
            "no search criteria beside a page size",
            json!({"maxResults": 5}),
            "Missing required field: searchCriteria".to_string(),
        ),
        (
            "criteria carried, with the query inside them absent",
            json!({"searchCriteria": {"topK": 5}}),
            "1 validation error detected: Value at 'searchCriteria.searchQuery' failed to \
             satisfy constraint: Member must not be null"
                .to_string(),
        ),
        (
            "criteria carried, with a value inside them above its range",
            json!({"searchCriteria": {"searchQuery": "glaze", "topK": 101}}),
            "1 validation error detected: Value at 'searchCriteria.topK' failed to satisfy \
             constraint: Member must have value less than or equal to 100"
                .to_string(),
        ),
    ];
    for (case, body, expected) in rows {
        let refused = data_plane(
            &router,
            "POST",
            &format!("/memories/{}/retrieve", label(MEMORY)),
            &[],
            Some(body),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code(), refused.message()),
            (400, "ValidationException".to_string(), expected.clone()),
            "case {case:?}: expected 400 ValidationException {expected:?}, got {} {:?} with {:?}",
            refused.status,
            refused.error_code(),
            refused.json()
        );
    }
}

/// RULE 4: a credential call that provides no credential provider to speak for is the
/// modelled 401 of that surface, naming the requirement; one that provides a name is judged
/// on everything else instead.
#[tokio::test]
async fn a_credential_call_that_names_no_provider_is_unauthorized() {
    let router = emulator();

    // The three operations of the surface, by the URI each binds (source:
    // smithy_query query="operation" operation="GetResourceApiKey" and the same for
    // GetResourceOauth2Token and GetResourcePaymentToken).
    let paths = [
        ("GetResourceApiKey", "/identities/api-key"),
        ("GetResourceOauth2Token", "/identities/oauth2/token"),
        ("GetResourcePaymentToken", "/identities/payment/token"),
    ];
    // (case, the body the call carried)
    let without_a_name: [(&str, Value); 4] = [
        (
            "an empty provider name",
            json!({"workloadIdentityToken": "a-token", "resourceCredentialProviderName": ""}),
        ),
        (
            "no provider name member at all",
            json!({"workloadIdentityToken": "a-token"}),
        ),
        (
            "a null provider name",
            json!({"workloadIdentityToken": "a-token", "resourceCredentialProviderName": null}),
        ),
        ("an empty request", json!({})),
    ];
    for (operation, path) in paths {
        for (case, body) in &without_a_name {
            let refused = data_plane(&router, "POST", path, &[], Some(body.clone())).await;
            assert_eq!(
                (
                    refused.status,
                    refused.error_code(),
                    refused.message(),
                    refused
                        .json()
                        .get("Message")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string()
                ),
                (
                    401,
                    "UnauthorizedException".to_string(),
                    "CredentialProviderName must be provided".to_string(),
                    "CredentialProviderName must be provided".to_string()
                ),
                "case {operation} with {case:?}: expected the modelled 401 naming the \
                 requirement, got {} {:?} with {:?}",
                refused.status,
                refused.error_code(),
                refused.json()
            );
        }

        // The control: a call that DOES provide a name is served past this refusal — it is
        // judged on the credential it presented and the provider it named, neither of which
        // is this sentence.
        let named = data_plane(
            &router,
            "POST",
            path,
            &[],
            Some(json!({
                "workloadIdentityToken": "a-token-no-issuance-stands-behind",
                "resourceCredentialProviderName": "a-provider",
                "scopes": ["read"],
                "oauth2Flow": "USER_FEDERATION",
                "paymentTokenRequest": {"paymentCredentialType": "API_KEY"},
            })),
        )
        .await;
        assert_ne!(
            named.status, 401,
            "case {operation} with a provider named: expected the call to be judged on \
             everything else, got {} with {:?}",
            named.status,
            named.json()
        );
        assert_ne!(
            named.message(),
            "CredentialProviderName must be provided",
            "case {operation} with a provider named: expected another refusal, got {:?}",
            named.json()
        );
    }
}
