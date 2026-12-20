// SPDX-License-Identifier: CC0-1.0

//! The IAM bearer-token grant of AWS Sign-In: WHO may ask for a token, and WHO the token
//! that comes back speaks for.
//!
//! Two rules, both about the same thing — the principal the request's SigV4 credential
//! names:
//!
//! * **the grant is authorized per AUDIENCE.** `CreateBearerTokenRequest$resource` names the
//!   AWS service the token is for, and that audience is the IAM resource the action is taken
//!   on: the service principal's own ARN,
//!   `arn:aws:signin:{region}:{account}:service-principal/{service principal}`. So the call is
//!   served only where the identity-based policies in force on the signing principal allow
//!   `signin:CreateBearerToken` on THAT ARN; every other caller is refused the modelled
//!   `AccessDeniedException` and nothing is minted — no token, no sign-in session.
//! * **the minted token names that principal.** `IntrospectOAuth2TokenWithIAMResponse$sub` is
//!   the subject claim and `$userId` the subject's AWS unique id, so both are the identity
//!   whose key signed the mint — exactly what `sts:GetCallerIdentity` answers for that same
//!   credential — and not an identity the service chooses.
//!
//! Three crates have to agree for either to hold — IAM holds the user, its access key and the
//! documents in force on it, STS resolves which principal a key speaks for, and Sign-In takes
//! the decision and writes the claim — so the suite lives here rather than in one of them.
//! Every principal below is made with IAM's OWN operations over the same engine (`CreateUser`,
//! `PutUserPolicy`, `CreateAccessKey`), and its ARN and unique id are read back off
//! `sts:GetCallerIdentity`, so nothing here states a value the emulator did not mint.
//!
//! What the rows span: the AUDIENCE a request names (three AWS service principals), and what
//! the signing principal's document says about it (nothing of this service, the action on the
//! requested audience, the action on another audience only, the action on both, the action on
//! every resource, the whole namespace on one audience, an explicit deny beneath a wildcard
//! allow) — plus the account's own published credential, which holds no IAM policy at all.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, form_encode};

/// The Region every call below is signed for, so the service-principal ARNs the decisions are
/// made about are this Region's.
const REGION: &str = "us-east-1";

/// Sign-In's SigV4 signing name, which routes a request to it, and its IAM action namespace.
const SIGNIN: &str = "signin";

/// `CreateBearerToken`'s route and `IntrospectOAuth2TokenWithIAM`'s, as the model binds them.
const BEARER_TOKEN_ROUTE: &str = "/v1/token?x-amz-token-request-type=bearer";
const INTROSPECT_ROUTE: &str = "/v1/introspect?x-amz-client-auth-method=iam";

/// The grant type both the bearer grant and the IAM client-credentials grant name:
/// `ClientCredentialsGrantType` is modelled `^client_credentials$`.
const CLIENT_CREDENTIALS: &str = "client_credentials";

/// `BearerTokenType`, modelled `^Bearer$`.
const BEARER: &str = "Bearer";

/// The wire code and HTTP status the model gives `AccessDeniedException` on this service
/// (`smithy_query(query="operation", operation="CreateBearerToken")`: errorKind client,
/// httpError 400).
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 400;

/// The sentence AWS refuses a call the signing principal holds no grant for, whose one
/// variable part is the IAM action being evaluated.
fn unauthorized_message(action: &str) -> String {
    format!("Unauthorized, principal does not have permission for action: {action}")
}

/// An access-key id neither IAM nor STS holds a record for: it resolves to the account's own
/// ambient identity, which holds no IAM policies — the position AWS account root credentials
/// are in.
const ACCOUNT_KEY: &str = "EMULATORTESTKEY12345";

/// The audiences the rows ask for: AWS service principals of the form
/// `CreateBearerTokenRequest$resource` documents ("The AWS service the bearer token is for.
/// Example: "ecr.amazonaws.com"").
const AUDIENCES: [&str; 3] = [
    "ecr.amazonaws.com",
    "bedrock.amazonaws.com",
    "codecatalyst.amazonaws.com",
];

/// The emulator these rows drive: Sign-In beside the IAM and STS services the principals are
/// made and resolved with, on ONE engine, as `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature itself is not what this suite is about: the credential scope routes the
    // request and the access key id names the caller.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_signin_signin::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header presenting `access_key_id`, scoped to `service`.
fn authorization(access_key_id: &str, service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0"
    )
}

/// What one Sign-In call answered: the status, the wire error code and the JSON body.
#[derive(Debug)]
struct Reply {
    status: u16,
    code: String,
    body: Value,
}

impl Reply {
    /// The `message` an error payload carries, or the empty string.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    /// The string member `name`, or the empty string.
    fn string(&self, name: &str) -> &str {
        self.body[name].as_str().unwrap_or_default()
    }
}

/// One Sign-In call over its restJson1 wire, signed with `access_key_id`.
async fn signin(
    router: &MultiServiceRouter,
    access_key_id: &str,
    route: &str,
    body: &Value,
) -> Reply {
    let request = http::Request::builder()
        .method("POST")
        .uri(route)
        .header("host", format!("{SIGNIN}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(access_key_id, SIGNIN))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let payload = response.into_body();
    let body: Value = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    let code = header_code
        .or_else(|| {
            body.get("__type")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    let code = code.rsplit('#').next().unwrap_or_default().to_string();
    Reply { status, code, body }
}

/// One awsQuery call to IAM or STS, signed with `access_key_id`, which must succeed: these are
/// the suite's setup and read-back legs.
async fn query(
    router: &MultiServiceRouter,
    access_key_id: &str,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(access_key_id, signing_name))
        .body(Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "setup {action:?}: the call must succeed, got {status} with {text}"
    );
    text
}

/// A principal a call is signed as: the key it presents, and the identity STS reports for that
/// key — the ARN and the unique id a token minted by it must carry.
#[derive(Debug, Clone)]
struct Principal {
    access_key_id: String,
    arn: String,
    user_id: String,
}

/// Create an IAM user carrying `policy` as its inline policy, mint a long-term access key for
/// it, and read the identity that key speaks for back off `sts:GetCallerIdentity` — so the
/// values asserted below are the ones the emulator minted, never ones spelled here.
async fn user(router: &MultiServiceRouter, user_name: &str, policy: &str) -> Principal {
    let created = query(
        router,
        ACCOUNT_KEY,
        "iam",
        "2010-05-08",
        "CreateUser",
        &[("UserName", user_name.to_string())],
    )
    .await;
    let created_arn = element(&created, "Arn");
    query(
        router,
        ACCOUNT_KEY,
        "iam",
        "2010-05-08",
        "PutUserPolicy",
        &[
            ("UserName", user_name.to_string()),
            ("PolicyName", "inline".to_string()),
            ("PolicyDocument", policy.to_string()),
        ],
    )
    .await;
    let minted = query(
        router,
        ACCOUNT_KEY,
        "iam",
        "2010-05-08",
        "CreateAccessKey",
        &[("UserName", user_name.to_string())],
    )
    .await;
    let access_key_id = element(&minted, "AccessKeyId");
    let identity = caller_identity(router, &access_key_id).await;
    assert_eq!(
        identity.arn, created_arn,
        "setup {user_name:?}: the key must sign as the user CreateUser answered, got {:?} for \
         {created_arn:?}",
        identity.arn
    );
    Principal {
        access_key_id,
        ..identity
    }
}

/// The identity `sts:GetCallerIdentity` reports for `access_key_id`.
async fn caller_identity(router: &MultiServiceRouter, access_key_id: &str) -> Principal {
    let answered = query(
        router,
        access_key_id,
        "sts",
        "2011-06-15",
        "GetCallerIdentity",
        &[],
    )
    .await;
    Principal {
        access_key_id: access_key_id.to_string(),
        arn: element(&answered, "Arn"),
        user_id: element(&answered, "UserId"),
    }
}

/// The ARN of the AWS service principal `audience` in [`REGION`] — the IAM resource a request
/// naming that audience is decided against. Spelled out here rather than imported from the
/// service crate, so a wrong form in `src` fails this suite.
fn service_principal_arn(audience: &str) -> String {
    format!(
        "arn:aws:{SIGNIN}:{REGION}:{}:service-principal/{audience}",
        engine::emulator_account_id()
    )
}

/// A policy document allowing `actions` on `resources`.
fn allow(actions: &[&str], resources: &[String]) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": resources }],
    })
    .to_string()
}

/// How many sign-in sessions the caller `access_key_id` presents has — its OWN sessions, which
/// is what a listing naming no identity reports, since a `principalArn` narrows what the
/// caller may see and never widens it. What tells "the refused call minted nothing" from "it
/// minted something no reader serves".
async fn own_sessions(router: &MultiServiceRouter, case: &str, access_key_id: &str) -> usize {
    let listed = signin(router, access_key_id, "/list-sessions", &json!({})).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: ListSessions must be served, got {listed:?}"
    );
    listed.body["items"].as_array().map_or(0, Vec::len)
}

/// RULE: `CreateBearerToken` is served only where the signing principal's identity-based
/// policies allow `signin:CreateBearerToken` on the service-principal ARN of the audience the
/// request names; every other caller is refused `AccessDeniedException` and nothing is minted.
#[tokio::test]
async fn the_bearer_grant_is_authorized_against_the_audience_the_request_names() {
    let router = build_router();
    let requested = AUDIENCES[0];
    let other = AUDIENCES[1];
    let action = format!("{SIGNIN}:CreateBearerToken");
    let namespace = format!("{SIGNIN}:*");

    // (case, principal, the audiences the grant admits)
    let rows: Vec<(&str, Principal, Vec<&str>)> = vec![
        (
            "the account's own published credential, which holds no IAM policy",
            caller_identity(&router, ACCOUNT_KEY).await,
            AUDIENCES.to_vec(),
        ),
        (
            "a document that says nothing of this service",
            user(
                &router,
                "u-nothing",
                &allow(&["sqs:*"], &["*".to_string()]),
            )
            .await,
            vec![],
        ),
        (
            "the action on the requested audience only",
            user(
                &router,
                "u-requested",
                &allow(&[action.as_str()], &[service_principal_arn(requested)]),
            )
            .await,
            vec![requested],
        ),
        (
            "the action on ANOTHER audience only",
            user(
                &router,
                "u-other",
                &allow(&[action.as_str()], &[service_principal_arn(other)]),
            )
            .await,
            vec![other],
        ),
        (
            "the action on both audiences, the policy widened",
            user(
                &router,
                "u-widened",
                &allow(
                    &[action.as_str()],
                    &[service_principal_arn(other), service_principal_arn(requested)],
                ),
            )
            .await,
            vec![requested, other],
        ),
        (
            "the action on every resource",
            user(
                &router,
                "u-every-resource",
                &allow(&[action.as_str()], &["*".to_string()]),
            )
            .await,
            AUDIENCES.to_vec(),
        ),
        (
            "the whole namespace on one audience",
            user(
                &router,
                "u-namespace",
                &allow(
                    &[namespace.as_str()],
                    &[service_principal_arn(AUDIENCES[2])],
                ),
            )
            .await,
            vec![AUDIENCES[2]],
        ),
        (
            "an explicit deny of the action beneath a wildcard allow",
            user(
                &router,
                "u-denied",
                &json!({
                    "Version": "2012-10-17",
                    "Statement": [
                        {"Effect": "Allow", "Action": namespace.as_str(), "Resource": "*"},
                        {"Effect": "Deny", "Action": action.as_str(), "Resource": "*"},
                    ],
                })
                .to_string(),
            )
            .await,
            vec![],
        ),
    ];

    for (grant, principal, admitted) in &rows {
        for audience in AUDIENCES {
            let case = format!("{grant} asking for {audience}");
            let before = own_sessions(&router, &case, &principal.access_key_id).await;
            let reply = signin(
                &router,
                &principal.access_key_id,
                BEARER_TOKEN_ROUTE,
                &json!({
                    "grant_type": CLIENT_CREDENTIALS,
                    "resource": audience,
                    "duration": 300,
                }),
            )
            .await;

            if admitted.contains(&audience) {
                assert_eq!(
                    reply.status, 200,
                    "case {case:?}: expected a token, got {reply:?}"
                );
                assert_eq!(
                    reply.string("token_type"),
                    BEARER,
                    "case {case:?}: expected tokenType {BEARER}, got {reply:?}"
                );
                continue;
            }

            assert_eq!(
                reply.status, ACCESS_DENIED_STATUS,
                "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS}, got {reply:?}"
            );
            assert_eq!(
                reply.code, ACCESS_DENIED,
                "case {case:?}: expected the {ACCESS_DENIED} code, got {reply:?}"
            );
            assert_eq!(
                reply.message(),
                unauthorized_message(&action),
                "case {case:?}: expected the refusal to name the action it evaluated, got {:?}",
                reply.message()
            );
            assert!(
                reply.body.get("access_token").is_none(),
                "case {case:?}: a refused grant hands back no token, got {reply:?}"
            );
            // And it minted nothing: a refused grant opens no sign-in session either.
            assert_eq!(
                own_sessions(&router, &case, &principal.access_key_id).await,
                before,
                "case {case:?}: a refused grant opens no sign-in session"
            );
        }
    }
}

/// RULE: a token the bearer grant mints speaks for the principal whose key signed the mint —
/// its `sub` is that principal's ARN and its `user_id` that principal's AWS unique id, both as
/// `sts:GetCallerIdentity` reports them — so two principals' tokens are distinguishable and
/// each is tied back to the key that obtained it.
#[tokio::test]
async fn a_minted_token_introspects_as_the_principal_that_minted_it() {
    let router = build_router();
    let namespace = format!("{SIGNIN}:*");
    let everything = allow(&[namespace.as_str()], &["*".to_string()]);
    let account = caller_identity(&router, ACCOUNT_KEY).await;
    let first = user(&router, "u-first", &everything).await;
    let second = user(&router, "u-second", &everything).await;

    // (case, principal, the audience asked for, the lifetime asked for)
    let rows: Vec<(&str, &Principal, &str, Option<i64>)> = vec![
        ("the first IAM user", &first, AUDIENCES[0], Some(900)),
        (
            "the first IAM user, with no duration at all",
            &first,
            AUDIENCES[1],
            None,
        ),
        ("another IAM user of the same account", &second, AUDIENCES[0], Some(300)),
        (
            "the account's own published credential",
            &account,
            AUDIENCES[2],
            Some(300),
        ),
    ];

    for (case, principal, audience, duration) in rows {
        let mut request = json!({
            "grant_type": CLIENT_CREDENTIALS,
            "resource": audience,
        });
        if let Some(duration) = duration {
            request["duration"] = json!(duration);
        }
        let minted = signin(
            &router,
            &principal.access_key_id,
            BEARER_TOKEN_ROUTE,
            &request,
        )
        .await;
        assert_eq!(
            minted.status, 200,
            "case {case:?}: the grant must be served, got {minted:?}"
        );
        let token = minted.string("access_token").to_string();
        assert!(
            !token.is_empty(),
            "case {case:?}: the grant must answer a token, got {minted:?}"
        );

        let claims = signin(
            &router,
            &principal.access_key_id,
            INTROSPECT_ROUTE,
            &json!({"token": &token, "token_type_hint": "access_token"}),
        )
        .await;
        assert_eq!(
            claims.status, 200,
            "case {case:?}: introspection must be served, got {claims:?}"
        );
        assert_eq!(
            claims.body["active"].as_bool(),
            Some(true),
            "case {case:?}: a freshly minted token is active, got {claims:?}"
        );
        assert_eq!(
            claims.string("sub"),
            principal.arn,
            "case {case:?}: expected sub to name the principal that minted it ({:?}), got {:?}",
            principal.arn,
            claims.string("sub")
        );
        assert_eq!(
            claims.string("user_id"),
            principal.user_id,
            "case {case:?}: expected user_id {:?}, got {:?}",
            principal.user_id,
            claims.string("user_id")
        );
        assert_eq!(
            claims.string("aud"),
            audience,
            "case {case:?}: expected aud {audience:?}, got {:?}",
            claims.string("aud")
        );
        assert_eq!(
            claims.string("account_id"),
            engine::emulator_account_id(),
            "case {case:?}: expected the subject's account, got {:?}",
            claims.string("account_id")
        );

        // The sign-in session the grant opened is OWNED by that same principal: a listing
        // that names no identity at all lists the caller's own sessions, so the token's
        // subject and the session's owner are one identity.
        let own = signin(
            &router,
            &principal.access_key_id,
            "/list-sessions",
            &json!({}),
        )
        .await;
        assert_eq!(
            own.status, 200,
            "case {case:?}: ListSessions must be served, got {own:?}"
        );
        let owned = own.body["items"].as_array().cloned().unwrap_or_default();
        assert!(
            owned.iter().any(|session| {
                session["sessionArn"].as_str() == Some(claims.string("signin_session"))
                    && session["principalArn"].as_str() == Some(principal.arn.as_str())
            }),
            "case {case:?}: expected the caller's own listing to hold the session \
             {:?} of {:?}, got {owned:?}",
            claims.string("signin_session"),
            principal.arn
        );
    }

    // Two different principals' tokens are not interchangeable: their subjects differ.
    assert_ne!(
        first.arn, second.arn,
        "the two users must be two identities, got {:?} twice",
        first.arn
    );
}
