// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the FORM of every workload access token the AgentCore identity plane
//! mints.
//!
//! The rule under test, one level above the recorded case:
//!
//! > A credential whose API documents it as an OPAQUE token is vended as one value with no
//! > readable structure: the holder presents it back and nothing else, so nothing about it is
//! > there to be parsed, decoded or verified. `workloadAccessToken` targets
//! > `WorkloadIdentityTokenType` — "An opaque token representing the identity of both the
//! > workload and the user", `@length` 1..131072 and NO `@pattern` — while the `userToken` the
//! > same API is HANDED is pinned to three `.`-separated base64url segments, so the model
//! > constrains the form of the token a caller PRESENTS and deliberately not the form of the
//! > one it is GIVEN. What a minted token stands for is therefore not in the token: it is the
//! > issuance this plane recorded beside it, which is the one thing a presented token is
//! > resolved through.
//!
//! The rows span every operation that mints such a token (`GetWorkloadAccessToken`,
//! `GetWorkloadAccessTokenForUserId`, `GetWorkloadAccessTokenForJWT`), the Region the call is
//! signed for, and the workload names the mints are driven with at both published bounds of
//! `WorkloadIdentityNameType`'s 3..255 length — the last being what shows the value's size does
//! not vary with what it stands for.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! so the wire shape (route, status code, `restJson1` body) is exercised, not just the handler
//! function.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::collections::BTreeSet;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// The route of each mint (source: smithy_query query="operation"
/// operation="GetWorkloadAccessToken,GetWorkloadAccessTokenForUserId,\
/// GetWorkloadAccessTokenForJWT": `http`).
const WORKLOAD_ROUTE: &str = "/identities/GetWorkloadAccessToken";
const USER_ID_ROUTE: &str = "/identities/GetWorkloadAccessTokenForUserId";
const JWT_ROUTE: &str = "/identities/GetWorkloadAccessTokenForJWT";

/// The emulator, with request authentication off so a test signs nothing, plus the shared engine
/// so a case can create the workload identity the control plane owns.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// Send one request and return its status and parsed JSON body. The SigV4 credential scope is
/// what routes the request to this service, and its region is the region it is signed for.
async fn post(
    router: &MultiServiceRouter,
    region: &str,
    route: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://bedrock-agentcore.{region}.amazonaws.com{route}"
        ))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/bedrock-agentcore/\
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

/// A compact JWS a caller presents as its identity provider's token for `user`, inside its own
/// window: what `GetWorkloadAccessTokenForJWT` acts on behalf of. Its three `.`-separated
/// base64url segments are the form `UserTokenType`'s `@pattern` pins for a PRESENTED token.
fn presented_user_token(user: &str) -> String {
    let expires = std::time::SystemTime::now() + std::time::Duration::from_secs(600);
    let claims = json!({
        "sub": user,
        "exp": expires
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .expect("the clock is past the epoch")
            .as_secs(),
    });
    format!(
        "{}.{}.{}",
        service_common::jwt::encode_base64url(br#"{"alg":"RS256","typ":"JWT","kid":"k1"}"#),
        service_common::jwt::encode_base64url(claims.to_string().as_bytes()),
        service_common::jwt::encode_base64url(b"presented-signature")
    )
}

/// Which mint one row drives, and the request body it sends for `workload`.
#[derive(Debug, Clone, Copy)]
enum Mint {
    /// The mint for the workload itself, acting for no user.
    TheWorkloadItself,
    /// The mint acting for the user the request names.
    NamedUser,
    /// The mint acting for the user a presented bearer token speaks for.
    PresentedToken,
}

impl Mint {
    fn route(self) -> &'static str {
        match self {
            Self::TheWorkloadItself => WORKLOAD_ROUTE,
            Self::NamedUser => USER_ID_ROUTE,
            Self::PresentedToken => JWT_ROUTE,
        }
    }

    fn body(self, workload: &str) -> Value {
        match self {
            Self::TheWorkloadItself => json!({"workloadName": workload}),
            Self::NamedUser => json!({"workloadName": workload, "userId": "user-1"}),
            Self::PresentedToken => json!({
                "workloadName": workload,
                "userToken": presented_user_token("user-1"),
            }),
        }
    }
}

/// RULE: every mint of this plane answers an OPAQUE credential — one run of characters with no
/// `.`-separated segments, which no JWT reader accepts and which decodes to no document — and
/// what that value stands for is the issuance the plane recorded beside it, which is what
/// resolves it back to its workload.
#[tokio::test]
async fn every_mint_answers_an_opaque_credential_resolved_only_through_its_issuance() {
    let (router, engine) = emulator();

    let cases: Vec<(&str, Mint, &str, String)> = vec![
        (
            "the mint for the workload itself",
            Mint::TheWorkloadItself,
            "us-east-1",
            "signing.agent".to_string(),
        ),
        (
            "the mint for a user the request names",
            Mint::NamedUser,
            "us-east-1",
            "signing.agent".to_string(),
        ),
        (
            "the mint for the user a presented token speaks for",
            Mint::PresentedToken,
            "us-east-1",
            "signing.agent".to_string(),
        ),
        (
            "another Region mints for its own identity",
            Mint::TheWorkloadItself,
            "eu-west-2",
            "other-agent".to_string(),
        ),
        (
            "another Region, acting for a user",
            Mint::NamedUser,
            "ap-southeast-2",
            "payments.agent".to_string(),
        ),
        (
            "the shortest workload name the model admits",
            Mint::TheWorkloadItself,
            "us-east-1",
            "abc".to_string(),
        ),
        (
            "the longest workload name the model admits",
            Mint::NamedUser,
            "us-east-1",
            "w".repeat(255),
        ),
    ];

    let mut minted: BTreeSet<String> = BTreeSet::new();
    let mut lengths: BTreeSet<usize> = BTreeSet::new();
    for (case, mint, region, workload) in cases {
        // The identity a token is obtained for is created through the CONTROL plane, which owns
        // workload identities.
        super::harness::create_workload_identity(&engine, region, &workload);
        let (status, body) = post(&router, region, mint.route(), mint.body(&workload)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the mint, got {status} with {body:?}"
        );
        let token = body
            .get("workloadAccessToken")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            minted.insert(token.clone()),
            "case {case:?}: expected a token no earlier call minted, got one that repeats"
        );

        // The form the model documents for this member: an opaque token.
        super::harness::assert_opaque_workload_access_token(case, &token);
        lengths.insert(token.len());

        // A token this plane minted is the credential its own first-party calls resolve, and
        // the ISSUANCE is where that resolution happens: the registry is keyed by the token
        // exactly as it was handed out.
        let state = agentcore::state::service_state(&*engine).expect("the service state");
        let resolved = state
            .lock()
            .workload_access_tokens
            .issued(&token, std::time::SystemTime::now())
            .map(|held| held.workload_name.clone());
        assert_eq!(
            resolved.as_deref(),
            Some(workload.as_str()),
            "case {case:?}: expected the minted token to resolve to its own issuance, got \
             {resolved:?}"
        );
    }

    // Nothing of what a token stands for is IN it: the shortest and the longest workload name
    // the model admits, the mints acting for a user and the mints acting for none, and three
    // Regions all answer a value of one size. A value that carried the workload, the user or a
    // claim set would grow with them.
    assert_eq!(
        lengths.len(),
        1,
        "case \"every mint\": expected one token size whatever the token stands for, got \
         {lengths:?}"
    );
}
