// SPDX-License-Identifier: CC0-1.0

//! Whether a workload identity is the SERVICE's or the CALLER's, and what each mint of the
//! AgentCore identity plane answers for it.
//!
//! THE RULE under test: a workload identity the SERVICE minted for a resource of its own —
//! the identity an agent runtime's, a gateway's or a payment manager's create reports in
//! `workloadIdentityDetails` and runs that resource under — is linked to the service, so only
//! the service obtains its access token: every mint of this plane refuses a caller naming one
//! with the modelled `ValidationException` (HTTP 400, `smithy_query(query="operation",
//! operation="GetWorkloadAccessToken,GetWorkloadAccessTokenForUserId,\
//! GetWorkloadAccessTokenForJWT")`) and mints nothing, however wide the caller's own IAM
//! grants are. An identity a caller created for ITSELF through `CreateWorkloadIdentity` is
//! that caller's, and is minted for.
//!
//! The rows span what the rule generalises over: WHICH resource's create minted the identity
//! (a payment manager's, an agent runtime's — the two creates of the control plane that report
//! one here), WHICH mint is called (the workload's own, the one acting for a user id, the one
//! acting for a presented JWT), and what the identity IS to the caller (the service's, the
//! caller's own, or a name the account holds none of), since the three are different answers
//! and a client branches on which came back.
//!
//! The identity named in each case is read out of the `workloadIdentityArn` the resource's own
//! create reported, so the test asks for exactly the identity that create published rather
//! than a name it assumes.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! so the routes, the status codes and the `restJson1` error bodies are exercised and not just
//! the handler functions.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol as control;

/// The region every case signs for.
const REGION: &str = "us-east-1";

/// The role the resources below run under, in the form `RoleArn` publishes as its pattern.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/AgentCoreFixture";

/// The sentence AWS refuses a mint named for a service-linked identity with. Spelled out here
/// rather than read off the emulator, so the assertion states the expectation instead of
/// restating the code.
const LINKED_TO_SERVICE: &str =
    "WorkloadIdentity is linked to a service and cannot retrieve an access token by the caller.";

/// The sentence a mint for a name the account holds no identity under is refused with.
const NOT_THE_CALLERS: &str = "Workload Identity does not belong to caller account";

/// The three mint routes of this plane (source: smithy_query query="operation"
/// operation="GetWorkloadAccessToken,GetWorkloadAccessTokenForUserId,\
/// GetWorkloadAccessTokenForJWT": `http`).
const WORKLOAD_ROUTE: &str = "/identities/GetWorkloadAccessToken";
const USER_ID_ROUTE: &str = "/identities/GetWorkloadAccessTokenForUserId";
const JWT_ROUTE: &str = "/identities/GetWorkloadAccessTokenForJWT";

/// The emulator: the identity plane under test plus the CONTROL plane that owns workload
/// identities and the resources whose creates mint them, over one shared engine.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(control::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Send one request and return its status and parsed JSON body.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    route: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://bedrock-agentcore.{REGION}.amazonaws.com{route}"
        ))
        .header("host", format!("bedrock-agentcore.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit(['#', '/'])
        .next()
        .unwrap_or_default()
        .to_string()
}

fn message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The identity NAME a create published in its `workloadIdentityDetails`: the last segment of
/// `workloadIdentityArn`, which is how a caller learns the name to ask a token under
/// (`…:workload-identity-directory/default/workload-identity/{name}`).
fn published_identity_name(created: &Value) -> String {
    created["workloadIdentityDetails"]["workloadIdentityArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: the create published no workload identity: {created}"))
        .rsplit('/')
        .next()
        .expect("the ARN has a last segment")
        .to_string()
}

/// `CreatePaymentManager` on the CONTROL plane, which mints the identity the manager runs
/// under. Answers the name that identity is held under.
async fn payment_manager_identity(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(
        router,
        "POST",
        "/payments/managers",
        json!({"name": name, "authorizerType": "AWS_IAM", "roleArn": ROLE_ARN}),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreatePaymentManager({name:?}) must be accepted, got {status} with {created}"
    );
    published_identity_name(&created)
}

/// `CreateAgentRuntime` on the CONTROL plane, which mints the identity the runtime runs under.
/// Answers the name that identity is held under.
async fn agent_runtime_identity(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(
        router,
        "PUT",
        "/runtimes/",
        json!({
            "agentRuntimeName": name,
            "agentRuntimeArtifact": {"containerConfiguration": {
                "containerUri": "public.ecr.aws/agentcore/demo:v1"
            }},
            "networkConfiguration": {"networkMode": "PUBLIC"},
            "roleArn": ROLE_ARN,
        }),
    )
    .await;
    assert_eq!(
        status, 202,
        "setup: CreateAgentRuntime({name:?}) must be accepted, got {status} with {created}"
    );
    published_identity_name(&created)
}

/// `CreateWorkloadIdentity` on the CONTROL plane, which is how a caller comes to hold an
/// identity of its OWN.
async fn create_identity(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = send(
        router,
        "POST",
        "/identities/CreateWorkloadIdentity",
        json!({"name": name}),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: CreateWorkloadIdentity({name:?}) must answer 201, got {status} with {created}"
    );
    name.to_string()
}

/// A compact JWS the JWT mint is handed, carrying a subject and a window that is open.
fn presented_token() -> String {
    let seconds = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .expect("the clock is past the epoch")
            .as_secs(),
    )
    .expect("the instant fits an i64")
        + 600;
    format!(
        "{}.{}.{}",
        service_common::jwt::encode_base64url(br#"{"alg":"RS256","typ":"JWT","kid":"k1"}"#),
        service_common::jwt::encode_base64url(
            json!({"sub": "user-1", "exp": seconds}).to_string().as_bytes()
        ),
        service_common::jwt::encode_base64url(b"presented-signature")
    )
}

/// How many issuances this service holds — the check that a refused mint minted nothing.
fn issuance_count(engine: &engine::InMemoryEngine) -> usize {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let store = state.lock();
    store.workload_access_tokens.len()
}

/// What a row expects back from one mint.
#[derive(Clone, Copy)]
enum Expected {
    /// A token is minted and an issuance recorded.
    Minted,
    /// The mint is refused with this status, code and sentence, and nothing is minted.
    Refused(u16, &'static str, &'static str),
}

/// Every mint refuses a service-linked identity with the modelled `ValidationException`, serves
/// the caller's own identity, and tells both apart from a name the account holds none of.
#[tokio::test]
async fn a_mint_for_a_service_linked_identity_is_refused_as_invalid() {
    let (router, engine) = emulator();
    // The two creates of the control plane that mint an identity for the resource they make,
    // named so the caller's own identity below shares the manager's name prefix — the way a
    // grant scoped to that prefix covers the siblings beside the manager's own identity.
    let manager_identity = payment_manager_identity(&router, "payments").await;
    let runtime_identity = agent_runtime_identity(&router, "payments_agent").await;
    let own_identity = create_identity(&router, "payments.sibling").await;
    // A name of the same family that nothing of this account is held under.
    let unheld_identity = "payments.ghost".to_string();
    let presented = presented_token();

    // (case, the identity the request names, what the mint owes it)
    let identities: Vec<(&str, &String, Expected)> = vec![
        (
            "the identity a payment manager's create minted",
            &manager_identity,
            Expected::Refused(400, "ValidationException", LINKED_TO_SERVICE),
        ),
        (
            "the identity an agent runtime's create minted",
            &runtime_identity,
            Expected::Refused(400, "ValidationException", LINKED_TO_SERVICE),
        ),
        (
            "an identity the caller created for itself",
            &own_identity,
            Expected::Minted,
        ),
        (
            "a name the account holds no identity under",
            &unheld_identity,
            Expected::Refused(403, "AccessDeniedException", NOT_THE_CALLERS),
        ),
    ];

    // Each mint route, with what the request carries beside the name.
    let mints: [(&str, &str, Value); 3] = [
        ("the workload's own mint", WORKLOAD_ROUTE, Value::Null),
        (
            "the mint acting for a user id",
            USER_ID_ROUTE,
            json!({"userId": "user-1"}),
        ),
        (
            "the JWT mint",
            JWT_ROUTE,
            json!({"userToken": presented.clone()}),
        ),
    ];

    let mut minted = 0usize;
    for (identity_case, identity, expected) in identities {
        for (mint_case, route, carried) in &mints {
            let case = format!("{identity_case}, {mint_case}");
            let mut body = json!({"workloadName": identity});
            if let Some(members) = carried.as_object() {
                for (name, value) in members {
                    body[name] = value.clone();
                }
            }
            let (status, answered) = send(&router, "POST", route, body).await;
            match expected {
                Expected::Minted => {
                    assert_eq!(
                        status, 200,
                        "case {case:?}: expected HTTP 200, got {status} with {answered:?}"
                    );
                    assert!(
                        !answered
                            .get("workloadAccessToken")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .is_empty(),
                        "case {case:?}: expected a minted token, got {answered:?}"
                    );
                    minted += 1;
                }
                Expected::Refused(expected_status, code, sentence) => {
                    assert_eq!(
                        status, expected_status,
                        "case {case:?}: expected HTTP {expected_status}, got {status} with \
                         {answered:?}"
                    );
                    assert_eq!(
                        error_code(&answered),
                        code,
                        "case {case:?}: expected {code}, got {answered:?}"
                    );
                    assert_eq!(
                        message(&answered),
                        sentence,
                        "case {case:?}: expected {sentence:?}, got {:?}",
                        message(&answered)
                    );
                    assert!(
                        !message(&answered).contains(identity.as_str()),
                        "case {case:?}: the refusal must not echo the name the request \
                         carried, got {:?}",
                        message(&answered)
                    );
                    assert!(
                        answered.get("workloadAccessToken").is_none(),
                        "case {case:?}: a refused mint must hand out no token, got {answered:?}"
                    );
                }
            }
            assert_eq!(
                issuance_count(&engine),
                minted,
                "case {case:?}: only a served mint records an issuance"
            );
        }
    }
}

/// The refusal is about the IDENTITY rather than about the request's form: its body carries
/// the sentence alone — no request member is at fault for it, so there is nothing for `reason`
/// to classify or for `fieldList` to name — and nothing is minted.
#[tokio::test]
async fn the_service_link_refusal_names_no_request_member() {
    let (router, engine) = emulator();
    let manager_identity = payment_manager_identity(&router, "payments").await;

    let (status, refused) = send(
        &router,
        "POST",
        WORKLOAD_ROUTE,
        json!({"workloadName": manager_identity}),
    )
    .await;
    assert_eq!(
        status, 400,
        "expected HTTP 400 for the manager's own identity, got {status} with {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        "ValidationException",
        "expected ValidationException, got {refused:?}"
    );
    assert_eq!(
        message(&refused),
        LINKED_TO_SERVICE,
        "expected {LINKED_TO_SERVICE:?}, got {:?}",
        message(&refused)
    );
    assert!(
        refused.get("reason").is_none() && refused.get("fieldList").is_none(),
        "expected the sentence alone, got {refused:?}"
    );
    assert_eq!(
        issuance_count(&engine),
        0,
        "a refused mint must record no issuance"
    );
}
