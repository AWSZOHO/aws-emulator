// SPDX-License-Identifier: CC0-1.0

//! The SIGNATURE on a bearer token presented to the identity plane.
//!
//! The rule under test, one level above the recorded case (one token whose signature segment
//! had its first byte inverted):
//!
//! > A `userToken` presented to the identity plane is accepted only if the ISSUER it names
//! > produced the signature it carries, wherever that is decidable: when the issuer is one
//! > this emulator serves, the key set it publishes is held in this same process, so the
//! > check is the one RFC 7515 §5.2 defines over the token's own encoded header and claims.
//! > A token presenting any other signature — one byte of it altered, bytes of another
//! > token's signature, a signature of another issuer's key — is refused
//! > `UnauthorizedException` (HTTP 401) with the fixed sentence `Invalid Signature for
//! > bearerToken`, a class of its own, and mints nothing and records nothing. The genuine
//! > token of the same user and the same pool is still accepted and mints a token acting for
//! > its subject.
//!
//! Every token here is minted by the Amazon Cognito user-pool service mounted on the same
//! engine and signed with that pool's own key, so the check is the real one: nothing in this
//! suite hands the plane a token it made up.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as user_pools;

/// `GetWorkloadAccessTokenForJWT`: `POST /identities/GetWorkloadAccessTokenForJWT` (source:
/// smithy_query query="operation" operation="GetWorkloadAccessTokenForJWT": `http`).
const ROUTE: &str = "/identities/GetWorkloadAccessTokenForJWT";

/// The region every call is signed for.
const REGION: &str = "us-east-1";

/// The workload identity every row obtains a token for.
const WORKLOAD: &str = "signature.workload";

/// A password satisfying a default user pool's password policy.
const PASSWORD: &str = "Passw0rd!2024";

/// The emulator: this service beside the user-pool service that MINTS the tokens it is
/// presented, both on one engine, with request authentication off so a test signs nothing.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(user_pools::EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// One `GetWorkloadAccessTokenForJWT` call, with the token `user_token` presented.
async fn get_token(router: &MultiServiceRouter, user_token: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://bedrock-agentcore.{REGION}.amazonaws.com{ROUTE}"
        ))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(
            json!({ "workloadName": WORKLOAD, "userToken": user_token }).to_string(),
        ))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Call one Amazon Cognito user-pool operation, requiring success, and return its body. That
/// service speaks awsJson1_1 under its own target prefix and is reached over the SAME router,
/// so the pool a token comes from is the pool whose key set this plane reads.
async fn cognito(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cognito-idp.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{REGION}/cognito-idp/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(status, 200, "{operation} failed: {parsed}");
    parsed
}

/// The tokens one sign-in answers with, and the pool that minted them.
struct SignedIn {
    pool: String,
    client: String,
    access_token: String,
    id_token: String,
    /// The `sub` the pool generated for the user, which a token minted from either of the
    /// tokens above acts for.
    sub: String,
}

/// Create a user pool with an app client and a confirmed user, sign that user in and return
/// the tokens the pool issued — the recorded sequence: `CreateUserPool`,
/// `CreateUserPoolClient`, `AdminCreateUser`, `AdminSetUserPassword`, `AdminInitiateAuth`.
async fn sign_in(router: &MultiServiceRouter, pool_name: &str, username: &str) -> SignedIn {
    let pool = cognito(router, "CreateUserPool", &json!({ "PoolName": pool_name })).await
        ["UserPool"]["Id"]
        .as_str()
        .expect("a minted user pool id")
        .to_string();
    let client = cognito(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": pool,
            "ClientName": format!("{pool_name}-client"),
            "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH"],
        }),
    )
    .await["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted app client id")
        .to_string();
    sign_in_user(router, &pool, &client, username).await
}

/// Create `username` in an existing pool and sign it in, so a case can hold two tokens the
/// SAME issuer signed.
async fn sign_in_user(
    router: &MultiServiceRouter,
    pool: &str,
    client: &str,
    username: &str,
) -> SignedIn {
    let created = cognito(
        router,
        "AdminCreateUser",
        &json!({ "UserPoolId": pool, "Username": username }),
    )
    .await;
    let sub = created["User"]["Attributes"]
        .as_array()
        .expect("the stored user attributes")
        .iter()
        .find(|attribute| attribute["Name"] == "sub")
        .and_then(|attribute| attribute["Value"].as_str())
        .expect("a generated sub")
        .to_string();
    cognito(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": pool,
            "Username": username,
            "Password": PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let result = cognito(
        router,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": pool,
            "ClientId": client,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": PASSWORD },
        }),
    )
    .await;
    let token = |member: &str| {
        result["AuthenticationResult"][member]
            .as_str()
            .unwrap_or_else(|| panic!("a sign-in returns {member}, got {result}"))
            .to_string()
    };
    SignedIn {
        pool: pool.to_string(),
        client: client.to_string(),
        access_token: token("AccessToken"),
        id_token: token("IdToken"),
        sub,
    }
}

/// The three segments of a compact JWS.
fn segments(token: &str) -> (&str, &str, &str) {
    let parts: Vec<&str> = token.split('.').collect();
    assert_eq!(
        parts.len(),
        3,
        "an issued token is three '.'-separated segments, got {token:?}"
    );
    (parts[0], parts[1], parts[2])
}

/// `token` with the first byte of its SIGNATURE inverted — the tampering the recorded case
/// makes: the header and claims segments stay byte-identical, so the only thing that differs
/// is the signature.
fn with_inverted_signature_byte(token: &str) -> String {
    let (header, payload, signature) = segments(token);
    let mut bytes = service_common::jwt::decode_base64url(signature)
        .expect("an issued token's signature is base64url");
    assert!(
        !bytes.is_empty(),
        "an issued token carries signature bytes, got {token:?}"
    );
    bytes[0] = !bytes[0];
    format!(
        "{header}.{payload}.{}",
        service_common::jwt::encode_base64url(&bytes)
    )
}

/// `token` with its last signature byte dropped: a signature of the wrong length is no
/// signature of this issuer either.
fn with_shortened_signature(token: &str) -> String {
    let (header, payload, signature) = segments(token);
    let mut bytes = service_common::jwt::decode_base64url(signature)
        .expect("an issued token's signature is base64url");
    bytes.pop();
    format!(
        "{header}.{payload}.{}",
        service_common::jwt::encode_base64url(&bytes)
    )
}

/// `token`'s header and claims carrying `other`'s signature: the graft a client makes when it
/// holds one token's signature and wants another token's claims.
fn with_signature_of(token: &str, other: &str) -> String {
    let (header, payload, _own) = segments(token);
    let (_their_header, _their_payload, signature) = segments(other);
    format!("{header}.{payload}.{signature}")
}

fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

fn text<'a>(body: &'a Value, name: &str) -> &'a str {
    body.get(name).and_then(Value::as_str).unwrap_or("")
}

/// How many issuances this plane holds — the check that a refused request recorded nothing.
fn issuance_count(engine: &engine::InMemoryEngine) -> usize {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let store = state.lock();
    store.workload_access_tokens.len()
}

/// The user the issuance recorded for `token` acts for, now. What an OPAQUE credential stands
/// for is this record, never anything written into the value.
fn issuance(engine: &engine::InMemoryEngine, token: &str) -> Option<String> {
    let state = agentcore::state::service_state(engine).expect("the service state");
    let store = state.lock();
    store
        .workload_access_tokens
        .issued(token, std::time::SystemTime::now())
        .and_then(|held| held.user_id.clone())
}

/// A token whose signature is not the one its issuer produced is refused 401
/// `UnauthorizedException` with the fixed sentence of the signature class, and mints and
/// records nothing — while the genuine tokens of the same sign-in are accepted.
///
/// The rows differ along HOW the presented signature is not the issuer's: one byte of it
/// inverted (the recorded case), a byte missing, the signature of another token of the same
/// pool, and the signature of another POOL's token for the same claims. The accepted rows
/// span both tokens one sign-in vends, each signed with its own key of the pool's published
/// set.
#[tokio::test]
async fn a_token_whose_signature_is_not_its_issuers_mints_nothing() {
    let (router, engine) = emulator();
    super::harness::create_workload_identity(&engine, REGION, WORKLOAD);
    let signed_in = sign_in(&router, "signature-pool", "ada").await;
    // A second user of the SAME pool, and a sign-in of another pool, so a row can present a
    // signature that really was produced — just not over these claims or by this issuer.
    let sibling = sign_in_user(&router, &signed_in.pool, &signed_in.client, "grace").await;
    let other_pool = sign_in(&router, "other-signature-pool", "ada").await;

    // (case, the token presented)
    let refused: Vec<(&str, String)> = vec![
        (
            "the first byte of its signature inverted",
            with_inverted_signature_byte(&signed_in.access_token),
        ),
        (
            "a byte missing from its signature",
            with_shortened_signature(&signed_in.access_token),
        ),
        (
            "the signature of the pool's token for another user",
            with_signature_of(&signed_in.access_token, &sibling.access_token),
        ),
        (
            "the signature of this user's identity token, over the access token's claims",
            with_signature_of(&signed_in.access_token, &signed_in.id_token),
        ),
        (
            "the signature of another pool's token",
            with_signature_of(&signed_in.access_token, &other_pool.access_token),
        ),
        (
            "an identity token's claims under another pool's signature",
            with_signature_of(&signed_in.id_token, &other_pool.id_token),
        ),
    ];

    for (case, presented) in refused {
        let (header, payload, _signature) = segments(&presented);
        let (genuine_header, genuine_payload, _genuine) = segments(&signed_in.access_token);
        if case == "the first byte of its signature inverted" {
            // The row really differs in its signature alone, which is what the recorded
            // check asserts of the value it presents before it presents it.
            assert_eq!(
                (header, payload),
                (genuine_header, genuine_payload),
                "case {case:?}: expected the header and claims to be the genuine token's"
            );
            assert_ne!(
                presented, signed_in.access_token,
                "case {case:?}: expected a value differing from the genuine token"
            );
        }
        let (status, body) = get_token(&router, &presented).await;
        assert_eq!(
            status, 401,
            "case {case:?}: expected HTTP 401, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "UnauthorizedException",
            "case {case:?}: expected UnauthorizedException, got {body:?}"
        );
        assert_eq!(
            text(&body, "message"),
            "Invalid Signature for bearerToken",
            "case {case:?}: expected the fixed text of the signature class, got {body:?}"
        );
        assert!(
            body.get("workloadAccessToken").is_none(),
            "case {case:?}: a refused call must mint nothing, got {body:?}"
        );
        assert_eq!(
            issuance_count(&engine),
            0,
            "case {case:?}: a refused call must record no issuance"
        );
    }

    // (case, the genuine token of this sign-in)
    let accepted: Vec<(&str, &str)> = vec![
        ("the access token as issued", &signed_in.access_token),
        ("the identity token as issued", &signed_in.id_token),
    ];
    for (case, presented) in accepted {
        let (status, body) = get_token(&router, presented).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 for the token the pool really minted, got \
             {status} with {body:?}"
        );
        let minted = text(&body, "workloadAccessToken").to_string();
        // The credential handed back is the opaque token the member is documented to carry,
        // whatever the caller presented to get it.
        super::harness::assert_opaque_workload_access_token(case, &minted);
        // The minted token acts for the SUBJECT the presented token claims, which is the
        // user the pool generated — recorded on the issuance, which is where what an opaque
        // credential stands for lives.
        let held = issuance(&engine, &minted);
        assert_eq!(
            held.as_deref(),
            Some(signed_in.sub.as_str()),
            "case {case:?}: expected the presented token's subject as the user, got {held:?}"
        );
    }
    assert_eq!(
        issuance_count(&engine),
        2,
        "expected one issuance for each accepted token and none for the refused ones"
    );
}

/// A token naming an issuer this emulator serves NO key set for is judged by the rules its
/// own value decides, exactly as before: there is no key here to check its signature
/// against, so a signature failure is not reported for it.
///
/// The rows differ along what the token names as its issuer: an issuer outside the emulator,
/// a user pool this engine holds none of, and no issuer at all.
#[tokio::test]
async fn a_token_of_an_issuer_this_emulator_serves_no_key_for_is_judged_by_its_own_value() {
    let (router, engine) = emulator();
    super::harness::create_workload_identity(&engine, REGION, WORKLOAD);
    let expires_at = std::time::SystemTime::now() + std::time::Duration::from_secs(600);
    let seconds = i64::try_from(
        expires_at
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .expect("the clock is past the epoch")
            .as_secs(),
    )
    .expect("the instant fits an i64");

    // (case, the `iss` claim the token names)
    let rows: Vec<(&str, Value)> = vec![
        ("an issuer outside the emulator", json!("https://idp.example.com/")),
        (
            "a user pool this engine holds none of",
            json!(format!(
                "https://cognito-idp.{REGION}.amazonaws.com/{REGION}_notapool"
            )),
        ),
        ("no issuer at all", Value::Null),
    ];

    for (case, issuer) in rows {
        let mut claims = json!({ "sub": "user-1", "exp": seconds });
        if let Some(issuer) = issuer.as_str() {
            claims["iss"] = json!(issuer);
        }
        let presented = format!(
            "{}.{}.{}",
            service_common::jwt::encode_base64url(br#"{"alg":"RS256","typ":"JWT","kid":"k1"}"#),
            service_common::jwt::encode_base64url(claims.to_string().as_bytes()),
            service_common::jwt::encode_base64url(b"presented-signature")
        );
        let (status, body) = get_token(&router, &presented).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with {body:?}"
        );
        assert!(
            !text(&body, "workloadAccessToken").is_empty(),
            "case {case:?}: expected a minted workloadAccessToken, got {body:?}"
        );
    }
}
