// SPDX-License-Identifier: CC0-1.0

//! The credential a choice-based sign-in's FIRST FACTOR travels with, and what one
//! challenge session is good for, driven over the wire through the router exactly as
//! an SDK drives it (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rules under test:
//!
//! * the call that NAMES a first-factor challenge carries that challenge's own
//!   credential in the same request — "complete authentication in the
//!   `SELECT_CHALLENGE` response for `PASSWORD`, `PASSWORD_SRP`, and `WEB_AUTHN`"
//!   (`smithy_query(query="doc",shape="RespondToAuthChallengeRequest",member="ChallengeResponses")`),
//!   and `InitiateAuth`'s `PREFERRED_CHALLENGE` names one the same way — so a request
//!   that leaves that entry out is refused "Missing required parameter <ENTRY>" and one
//!   that carries it has the credential JUDGED in that call: the tokens where nothing
//!   else stands between the sign-in and them, and otherwise whatever the proved
//!   credential leaves outstanding;
//! * a response that leaves a CHALLENGE outstanding carries the `Session` the next
//!   response presents: "if an `InitiateAuth` or `RespondToAuthChallenge` API request
//!   results in a determination that your application must pass another challenge,
//!   Amazon Cognito returns a session with other challenge parameters"
//!   (`smithy_query(query="doc",shape="RespondToAuthChallengeResponse",member="Session")`),
//!   of at least the modelled `SessionType` minimum length of 20;
//! * a `Session` a sign-in has COMPLETED on carries no second sign-in, whichever
//!   challenge completed it, and neither does one a response that NAMED its factor and
//!   failed to satisfy it arrived on — the attempt is over, while a response that named
//!   no factor at all presented nothing and leaves the choice outstanding;
//! * a session whose user the pool NO LONGER HOLDS leaves the authentication state the
//!   answer would be checked against resolving to nobody, so a response presenting a
//!   credential against it is refused as the code/auth-state mismatch it is, while the
//!   response that WRITES the user's own state (the password change) and a session whose
//!   user the pool still holds and has DEACTIVATED stay sessions the request may not
//!   answer with.
//!
//! Each table row names the case it asserts and every assertion reports the value the
//! call actually answered. The rows differ along what the rules generalise over: the
//! factor named, the entry its credential travels in, the state of the stored user, and
//! the challenge the completed sign-in was answered on.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state;

/// The Region every fixture creates its pool in.
const PRIMARY_REGION: &str = "us-east-1";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// A second password satisfying it, used where a row changes the stored one.
const NEXT_PASSWORD: &str = "Passw0rd!2025";

/// The status every refusal below carries.
const REFUSED: u16 = 400;

/// The sentence a `Session` a sign-in already completed on earns.
const SESSION_ALREADY_USED: &str = "Invalid session for the user, session can only be used once.";

/// The sentence a session that is not this request's earns.
const SESSION_NOT_FOR_THIS_REQUEST: &str = "Invalid session for the user.";

/// The sentence a response whose authentication state resolves to nobody earns.
const INVALID_AUTH_STATE: &str = "Invalid code or auth state for the user.";

/// The modelled minimum length of `SessionType` (`@length min 20`, this service's
/// model), which every session a challenge hands out satisfies.
const SESSION_MIN_LENGTH: usize = 20;

/// A request's SigV4 credential scope is what routes it to this service and what names
/// the Region it was addressed to; the signature itself is never checked here.
fn authorization(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/cognito-idp/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One emulator with just this service mounted, beside the engine holding its state.
fn router_and_engine() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.set_request_authentication(false);
    (router, engine)
}

/// Call `operation` with `body`, and return its status and JSON body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cognito-idp.{PRIMARY_REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", authorization(PRIMARY_REGION))
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The `__type` of an error body, which is the wire error code.
fn error_code(payload: &Value) -> &str {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
}

/// The `message` member of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The app client a sign-in runs through, and the pool it belongs to.
struct Fixture {
    user_pool_id: String,
    client_id: String,
}

/// A pool admitting `first_factors` as first authentication factors, with one app
/// client that enables the choice-based and client-side password flows.
async fn fixture(
    router: &MultiServiceRouter,
    pool_name: &str,
    first_factors: &[&str],
) -> Fixture {
    let created = ok(
        router,
        "CreateUserPool",
        &json!({
            "PoolName": pool_name,
            "Policies": {
                "SignInPolicy": { "AllowedFirstAuthFactors": first_factors },
            },
        }),
    )
    .await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id, got {created}"))
        .to_string();
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": format!("{pool_name}-client"),
            "ExplicitAuthFlows": ["ALLOW_USER_AUTH", "ALLOW_USER_PASSWORD_AUTH"],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();
    Fixture {
        user_pool_id,
        client_id,
    }
}

/// Create `username` with `attributes`; a permanent password leaves it `CONFIRMED`,
/// and a temporary one leaves it owing the password change.
async fn user(
    router: &MultiServiceRouter,
    user_pool_id: &str,
    username: &str,
    attributes: &[(&str, &str)],
    permanent: bool,
) {
    let mut body = Map::new();
    body.insert("UserPoolId".to_string(), json!(user_pool_id));
    body.insert("Username".to_string(), json!(username));
    body.insert("MessageAction".to_string(), json!("SUPPRESS"));
    if !attributes.is_empty() {
        body.insert(
            "UserAttributes".to_string(),
            Value::Array(
                attributes
                    .iter()
                    .map(|(name, value)| json!({ "Name": name, "Value": value }))
                    .collect(),
            ),
        );
    }
    if !permanent {
        body.insert("TemporaryPassword".to_string(), json!(GOOD_PASSWORD));
    }
    ok(router, "AdminCreateUser", &Value::Object(body)).await;
    if permanent {
        ok(
            router,
            "AdminSetUserPassword",
            &json!({
                "UserPoolId": user_pool_id,
                "Username": username,
                "Password": GOOD_PASSWORD,
                "Permanent": true,
            }),
        )
        .await;
    }
}

/// The one-time password a challenge session delivered, read out of the emulator's own
/// state because nothing in the response carries it.
fn session_code(engine: &Arc<engine::InMemoryEngine>, session: &str) -> String {
    let service_state = state::service_state(&**engine).expect("this service's state");
    let guard = service_state.lock();
    guard
        .auth_sessions
        .get(session)
        .and_then(|stored| stored.code.as_ref())
        .map(|code| code.code.clone())
        .expect("the challenge delivered a code")
}

/// The `Session` a successful answer carries, required to satisfy the modelled length.
fn carried_session(case: &str, payload: &Value) -> String {
    let session = payload["Session"].as_str().unwrap_or_default();
    assert!(
        session.len() >= SESSION_MIN_LENGTH,
        "case {case:?}: the answer carries a Session of at least {SESSION_MIN_LENGTH} \
         characters, got {payload}"
    );
    session.to_string()
}

/// One row of the required-entry table: the factor a `USER_AUTH` request names, the
/// `AuthParameters` it carries beside the username, and the answer it earns.
struct FactorRow {
    case: &'static str,
    preferred: &'static str,
    parameters: fn() -> Value,
    status: u16,
    code: &'static str,
    message: &'static str,
}

/// The rows span what the rule generalises over: WHICH factor the request names, and
/// which of the entries that factor's credential travels in the request left out — the
/// entry absent, the entry present and empty (an entry carrying no text carries no
/// credential), and the entry carried with a value that is not the stored one.
const FACTOR_ROWS: &[FactorRow] = &[
    FactorRow {
        case: "the password factor named with no PASSWORD at all",
        preferred: "PASSWORD",
        parameters: || json!({}),
        status: REFUSED,
        code: "InvalidParameterException",
        message: "Missing required parameter PASSWORD",
    },
    FactorRow {
        case: "the password factor named with an empty PASSWORD",
        preferred: "PASSWORD",
        parameters: || json!({ "PASSWORD": "" }),
        status: REFUSED,
        code: "InvalidParameterException",
        message: "Missing required parameter PASSWORD",
    },
    FactorRow {
        case: "the secure-remote-password factor named with no SRP_A at all",
        preferred: "PASSWORD_SRP",
        parameters: || json!({}),
        status: REFUSED,
        code: "InvalidParameterException",
        message: "Missing required parameter SRP_A",
    },
    FactorRow {
        case: "the password factor named with a password that is not the stored one",
        preferred: "PASSWORD",
        parameters: || json!({ "PASSWORD": "Wrong-Passw0rd!" }),
        status: REFUSED,
        code: "NotAuthorizedException",
        message: "Incorrect username or password.",
    },
];

/// RULE: a `USER_AUTH` request that NAMES a first-factor challenge carries that
/// challenge's own credential in the same `AuthParameters`, so a request that leaves
/// the entry out is refused as a missing parameter naming that entry — before any
/// session is minted — and a credential that is not the stored one is refused as a
/// wrong credential.
#[tokio::test]
async fn a_named_first_factor_carries_its_credential_in_the_same_request() {
    let (router, _engine) = router_and_engine();
    let fixture = fixture(&router, "named-factor-pool", &["PASSWORD"]).await;
    user(&router, &fixture.user_pool_id, "ada", &[], true).await;

    for row in FACTOR_ROWS {
        let case = row.case;
        let mut parameters: Map<String, Value> = (row.parameters)()
            .as_object()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the row's parameters are an object"));
        parameters.insert("USERNAME".to_string(), json!("ada"));
        parameters.insert("PREFERRED_CHALLENGE".to_string(), json!(row.preferred));
        let (status, payload) = call(
            &router,
            "InitiateAuth",
            &json!({
                "ClientId": fixture.client_id,
                "AuthFlow": "USER_AUTH",
                "AuthParameters": Value::Object(parameters),
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (row.status, row.code, row.message),
            "case {case:?}: expected {} {} carrying {:?}, got {status} with {payload}",
            row.status,
            row.code,
            row.message
        );
        assert!(
            payload["Session"].as_str().is_none()
                && payload["AuthenticationResult"].is_null(),
            "case {case:?}: a refused sign-in mints neither a session nor a token, got {payload}"
        );
    }
}

/// RULE: when the named first factor's credential IS carried, it is judged in the call
/// that named it: the sign-in completes there when nothing else stands between it and
/// its tokens, and otherwise answers with what the proved credential leaves outstanding.
#[tokio::test]
async fn the_named_factor_s_credential_is_judged_in_the_call_that_names_it() {
    let (router, _engine) = router_and_engine();
    let fixture = fixture(&router, "one-round-pool", &["PASSWORD"]).await;
    user(&router, &fixture.user_pool_id, "ada", &[], true).await;
    // A user the pool is waiting on a new password from: its password is the stored
    // one all the same, so the factor is proved and what is OUTSTANDING is the change.
    user(&router, &fixture.user_pool_id, "newbie", &[], false).await;

    let signed_in = ok(
        &router,
        "InitiateAuth",
        &json!({
            "ClientId": fixture.client_id,
            "AuthFlow": "USER_AUTH",
            "AuthParameters": {
                "USERNAME": "ada",
                "PREFERRED_CHALLENGE": "PASSWORD",
                "PASSWORD": GOOD_PASSWORD,
            },
        }),
    )
    .await;
    for member in ["AccessToken", "IdToken", "RefreshToken"] {
        assert!(
            signed_in["AuthenticationResult"][member]
                .as_str()
                .is_some_and(|token| !token.is_empty()),
            "case \"PASSWORD with the stored password\": the sign-in completes with \
             {member}, got {signed_in}"
        );
    }
    assert_eq!(
        (
            signed_in["AuthenticationResult"]["TokenType"].as_str(),
            signed_in["ChallengeName"].as_str(),
            signed_in["Session"].as_str(),
        ),
        (Some("Bearer"), None, None),
        "case \"PASSWORD with the stored password\": the completed sign-in raises no \
         challenge, got {signed_in}"
    );
    assert!(
        signed_in["AuthenticationResult"]["ExpiresIn"]
            .as_u64()
            .is_some_and(|seconds| seconds > 0),
        "case \"PASSWORD with the stored password\": the tokens carry their lifetime, \
         got {signed_in}"
    );

    // The tokens are this user's: the access token reads the signed-in profile back.
    let access_token = signed_in["AuthenticationResult"]["AccessToken"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let read = ok(&router, "GetUser", &json!({ "AccessToken": access_token })).await;
    assert_eq!(
        read["Username"].as_str(),
        Some("ada"),
        "the tokens the one-round sign-in minted name the user that signed in, got {read}"
    );

    // The same request for the user that owes a password change proves the password
    // and is answered with the challenge that change is made through.
    let challenged = ok(
        &router,
        "InitiateAuth",
        &json!({
            "ClientId": fixture.client_id,
            "AuthFlow": "USER_AUTH",
            "AuthParameters": {
                "USERNAME": "newbie",
                "PREFERRED_CHALLENGE": "PASSWORD",
                "PASSWORD": GOOD_PASSWORD,
            },
        }),
    )
    .await;
    assert_eq!(
        (
            challenged["ChallengeName"].as_str(),
            challenged["AuthenticationResult"].as_object(),
        ),
        (Some("NEW_PASSWORD_REQUIRED"), None),
        "case \"PASSWORD for a user that owes a password change\": the proved password \
         leaves the change outstanding, got {challenged}"
    );
    let session = carried_session(
        "PASSWORD for a user that owes a password change",
        &challenged,
    );
    let completed = ok(
        &router,
        "RespondToAuthChallenge",
        &json!({
            "ClientId": fixture.client_id,
            "ChallengeName": "NEW_PASSWORD_REQUIRED",
            "Session": session,
            "ChallengeResponses": { "USERNAME": "newbie", "NEW_PASSWORD": NEXT_PASSWORD },
        }),
    )
    .await;
    assert!(
        completed["AuthenticationResult"]["IdToken"]
            .as_str()
            .is_some_and(|token| !token.is_empty()),
        "case \"PASSWORD for a user that owes a password change\": answering the change \
         completes the sign-in, got {completed}"
    );
}

/// RULE: a response that leaves a CHALLENGE outstanding carries the session that
/// challenge is answered on, whichever challenge it is.
#[tokio::test]
async fn an_answer_that_leaves_a_challenge_outstanding_carries_its_session() {
    let (router, _engine) = router_and_engine();
    let fixture = fixture(
        &router,
        "handoff-pool",
        &["PASSWORD", "EMAIL_OTP"],
    )
    .await;

    // The rows differ along the factor the SELECT_CHALLENGE answer names and so along
    // the challenge it is served: the secure-remote-password leg, whose claim the next
    // response carries, and the email one-time password, which the next response reads
    // back off the message.
    for (case, username, answer, expected_challenge) in [
        (
            "the secure-remote-password factor selected out of the choice",
            "srp-user",
            json!({ "ANSWER": "PASSWORD_SRP", "SRP_A": "2b" }),
            "PASSWORD_VERIFIER",
        ),
        (
            "the email one-time password selected out of the choice",
            "otp-user",
            json!({ "ANSWER": "EMAIL_OTP" }),
            "EMAIL_OTP",
        ),
    ] {
        user(
            &router,
            &fixture.user_pool_id,
            username,
            &[
                ("email", &format!("{username}@example.com")),
                ("email_verified", "true"),
            ],
            true,
        )
        .await;
        let offered = ok(
            &router,
            "InitiateAuth",
            &json!({
                "ClientId": fixture.client_id,
                "AuthFlow": "USER_AUTH",
                "AuthParameters": { "USERNAME": username },
            }),
        )
        .await;
        assert_eq!(
            offered["ChallengeName"].as_str(),
            Some("SELECT_CHALLENGE"),
            "case {case:?}: a request naming no factor is answered with the choice, got \
             {offered}"
        );
        let choice_session = carried_session(case, &offered);

        let mut responses: Map<String, Value> = answer
            .as_object()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the row's answer is an object"));
        responses.insert("USERNAME".to_string(), json!(username));
        let served = ok(
            &router,
            "RespondToAuthChallenge",
            &json!({
                "ClientId": fixture.client_id,
                "ChallengeName": "SELECT_CHALLENGE",
                "Session": choice_session,
                "ChallengeResponses": Value::Object(responses),
            }),
        )
        .await;
        assert_eq!(
            (
                served["ChallengeName"].as_str(),
                served["AuthenticationResult"].as_object(),
            ),
            (Some(expected_challenge), None),
            "case {case:?}: the selected factor's own challenge is what the answer is \
             served, got {served}"
        );
        let next_session = carried_session(case, &served);
        assert_ne!(
            next_session, choice_session,
            "case {case:?}: the continuing challenge is answered on its own session, got \
             {served}"
        );
    }
}

/// How a row of the single-use table drives a sign-in to a session and completes it.
#[derive(Clone, Copy, Debug)]
enum Completion {
    /// The client-side password flow of a user that owes a password change, answered
    /// with the new password.
    NewPasswordRequired,
    /// The choice-based flow with no preference, answered by naming the password factor
    /// and presenting the password with it.
    ChosenPassword,
    /// The choice-based flow asking for the email one-time password, answered with the
    /// code the challenge delivered.
    DeliveredCode,
}

/// RULE: a `Session` a sign-in has COMPLETED on carries no second sign-in: the state it
/// maintained is gone, so presenting it again is refused as the replay it is, whichever
/// challenge the sign-in completed on.
#[tokio::test]
async fn a_session_a_sign_in_completed_on_carries_no_second_sign_in() {
    let (router, engine) = router_and_engine();
    let fixture = fixture(
        &router,
        "single-use-pool",
        &["PASSWORD", "EMAIL_OTP"],
    )
    .await;

    // The rows differ along the challenge the sign-in completed on, which is what the
    // rule generalises over: a password the pool asked the user to change, the password
    // factor chosen out of the choice, and a one-time password the pool delivered.
    for completion in [
        Completion::NewPasswordRequired,
        Completion::ChosenPassword,
        Completion::DeliveredCode,
    ] {
        let case = format!("{completion:?}");
        let username = format!("single-use-{completion:?}").to_lowercase();
        user(
            &router,
            &fixture.user_pool_id,
            &username,
            &[
                ("email", &format!("{username}@example.com")),
                ("email_verified", "true"),
            ],
            !matches!(completion, Completion::NewPasswordRequired),
        )
        .await;

        // Drive the sign-in to the challenge this row completes on, and build the
        // response that completes it.
        let (challenge_name, session, responses) = match completion {
            Completion::NewPasswordRequired => {
                let challenged = ok(
                    &router,
                    "InitiateAuth",
                    &json!({
                        "ClientId": fixture.client_id,
                        "AuthFlow": "USER_PASSWORD_AUTH",
                        "AuthParameters": { "USERNAME": &username, "PASSWORD": GOOD_PASSWORD },
                    }),
                )
                .await;
                let session = carried_session(&case, &challenged);
                (
                    "NEW_PASSWORD_REQUIRED",
                    session,
                    json!({ "USERNAME": &username, "NEW_PASSWORD": NEXT_PASSWORD }),
                )
            }
            Completion::ChosenPassword => {
                let offered = ok(
                    &router,
                    "InitiateAuth",
                    &json!({
                        "ClientId": fixture.client_id,
                        "AuthFlow": "USER_AUTH",
                        "AuthParameters": { "USERNAME": &username },
                    }),
                )
                .await;
                let session = carried_session(&case, &offered);
                (
                    "SELECT_CHALLENGE",
                    session,
                    json!({
                        "USERNAME": &username,
                        "ANSWER": "PASSWORD",
                        "PASSWORD": GOOD_PASSWORD,
                    }),
                )
            }
            Completion::DeliveredCode => {
                let challenged = ok(
                    &router,
                    "InitiateAuth",
                    &json!({
                        "ClientId": fixture.client_id,
                        "AuthFlow": "USER_AUTH",
                        "AuthParameters": {
                            "USERNAME": &username,
                            "PREFERRED_CHALLENGE": "EMAIL_OTP",
                        },
                    }),
                )
                .await;
                let session = carried_session(&case, &challenged);
                let code = session_code(&engine, &session);
                (
                    "EMAIL_OTP",
                    session,
                    json!({ "USERNAME": &username, "EMAIL_OTP_CODE": code }),
                )
            }
        };

        let body = json!({
            "ClientId": fixture.client_id,
            "ChallengeName": challenge_name,
            "Session": session,
            "ChallengeResponses": responses,
        });
        // The control: a freshly minted session is answerable exactly once.
        let completed = ok(&router, "RespondToAuthChallenge", &body).await;
        assert!(
            completed["AuthenticationResult"]["AccessToken"]
                .as_str()
                .is_some_and(|token| !token.is_empty()),
            "case {case:?}: the first response completes the sign-in, got {completed}"
        );

        // The identical response a second time answers nothing: the sign-in it
        // maintained the state of is over.
        let (status, payload) = call(&router, "RespondToAuthChallenge", &body).await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (REFUSED, "NotAuthorizedException", SESSION_ALREADY_USED),
            "case {case:?}: expected the replayed session to be refused as used up, got \
             {status} with {payload}"
        );
        assert!(
            payload["AuthenticationResult"].is_null(),
            "case {case:?}: the refused replay mints no token, got {payload}"
        );
    }
}

/// How a row of the gone-user table drives its challenge, which is what decides WHAT the
/// response can no longer use.
#[derive(Clone, Copy, Debug)]
enum GoneUserChallenge {
    /// The choice-based sign-in's own challenge, answered by naming the password factor
    /// and presenting the password with it: a credential this service checks for the user
    /// behind the session.
    ChosenPassword,
    /// The password change the pool asked the user for, answered by WRITING the password
    /// it chose onto that user.
    NewPasswordRequired,
}

/// RULE: a challenge session whose user the pool NO LONGER HOLDS leaves the
/// authentication state the answer would be checked against resolving to nobody, so a
/// response that presents a credential against it is refused as the code/auth-state
/// mismatch it is; the response that WRITES the user's own state instead — the password
/// change — has nothing to write and is refused as a session this request cannot use,
/// which is also what a user the pool still holds and has DEACTIVATED earns. No refusal
/// discloses which of them it was.
#[tokio::test]
async fn a_challenge_answered_for_a_user_the_pool_no_longer_holds_is_an_invalid_auth_state() {
    let (router, _engine) = router_and_engine();
    let fixture = fixture(&router, "gone-user-pool", &["PASSWORD"]).await;

    // The rows differ along what became of the user while its challenge stood and along
    // what the response presents against it: a credential the service checks, and the new
    // password the answer would write onto the user.
    for (case, username, operation, challenge, code, message) in [
        (
            "a credential presented for a user deleted while its challenge stood",
            "deleted-user",
            "AdminDeleteUser",
            GoneUserChallenge::ChosenPassword,
            "CodeMismatchException",
            INVALID_AUTH_STATE,
        ),
        (
            "a password change answered for a user deleted while its challenge stood",
            "deleted-changer",
            "AdminDeleteUser",
            GoneUserChallenge::NewPasswordRequired,
            "NotAuthorizedException",
            SESSION_NOT_FOR_THIS_REQUEST,
        ),
        (
            "a credential presented for a user deactivated while its challenge stood",
            "disabled-user",
            "AdminDisableUser",
            GoneUserChallenge::ChosenPassword,
            "NotAuthorizedException",
            SESSION_NOT_FOR_THIS_REQUEST,
        ),
        (
            "a password change answered for a user deactivated while its challenge stood",
            "disabled-changer",
            "AdminDisableUser",
            GoneUserChallenge::NewPasswordRequired,
            "NotAuthorizedException",
            SESSION_NOT_FOR_THIS_REQUEST,
        ),
    ] {
        let permanent = matches!(challenge, GoneUserChallenge::ChosenPassword);
        user(&router, &fixture.user_pool_id, username, &[], permanent).await;
        let (auth_flow, parameters) = match challenge {
            GoneUserChallenge::ChosenPassword => {
                ("USER_AUTH", json!({ "USERNAME": username }))
            }
            GoneUserChallenge::NewPasswordRequired => (
                "USER_PASSWORD_AUTH",
                json!({ "USERNAME": username, "PASSWORD": GOOD_PASSWORD }),
            ),
        };
        let challenged = ok(
            &router,
            "InitiateAuth",
            &json!({
                "ClientId": fixture.client_id,
                "AuthFlow": auth_flow,
                "AuthParameters": parameters,
            }),
        )
        .await;
        let session = carried_session(case, &challenged);
        let (challenge_name, responses) = match challenge {
            GoneUserChallenge::ChosenPassword => (
                "SELECT_CHALLENGE",
                json!({
                    "USERNAME": username,
                    "ANSWER": "PASSWORD",
                    "PASSWORD": GOOD_PASSWORD,
                }),
            ),
            GoneUserChallenge::NewPasswordRequired => (
                "NEW_PASSWORD_REQUIRED",
                json!({ "USERNAME": username, "NEW_PASSWORD": NEXT_PASSWORD }),
            ),
        };
        ok(
            &router,
            operation,
            &json!({ "UserPoolId": &fixture.user_pool_id, "Username": username }),
        )
        .await;

        let (status, payload) = call(
            &router,
            "RespondToAuthChallenge",
            &json!({
                "ClientId": fixture.client_id,
                "ChallengeName": challenge_name,
                "Session": session,
                "ChallengeResponses": responses,
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (REFUSED, code, message),
            "case {case:?}: expected {REFUSED} {code} carrying {message:?}, got {status} \
             with {payload}"
        );
        assert!(
            !error_message(&payload).contains(username),
            "case {case:?}: the refusal names the user to nobody, got {payload}"
        );
    }
}

/// RULE: a response that NAMED the factor it answers for and did not satisfy it ends the
/// attempt the session carried, so a further response on that session is refused as the
/// replay of a spent one — while a response that named no factor at all presented
/// nothing, which leaves the choice outstanding for a response that does name one.
#[tokio::test]
async fn a_factor_named_and_not_satisfied_ends_the_attempt_the_session_carried() {
    let (router, _engine) = router_and_engine();
    let fixture = fixture(&router, "spent-on-refusal-pool", &["PASSWORD"]).await;

    // The rows differ along how the first response fails: the chosen factor's credential
    // left out, a credential that is not the stored one, a factor this pool does not
    // offer as a first one — each of which NAMED a factor — and, last, a response naming
    // no factor at all, which the choice survives.
    for (case, first_answer, first_code, ends_the_attempt) in [
        (
            "the chosen factor's credential left out",
            json!({ "ANSWER": "PASSWORD" }),
            "InvalidParameterException",
            true,
        ),
        (
            "a credential that is not the stored one",
            json!({ "ANSWER": "PASSWORD", "PASSWORD": "Wrong-Passw0rd!" }),
            "NotAuthorizedException",
            true,
        ),
        (
            "a factor this pool does not offer as a first one",
            json!({ "ANSWER": "SMS_OTP" }),
            "InvalidParameterException",
            true,
        ),
        (
            "no factor named at all",
            json!({}),
            "InvalidParameterException",
            false,
        ),
    ] {
        let username = format!(
            "spent-{}",
            case.chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect::<String>()
        );
        user(&router, &fixture.user_pool_id, &username, &[], true).await;
        let offered = ok(
            &router,
            "InitiateAuth",
            &json!({
                "ClientId": fixture.client_id,
                "AuthFlow": "USER_AUTH",
                "AuthParameters": { "USERNAME": &username },
            }),
        )
        .await;
        let session = carried_session(case, &offered);

        let mut responses: Map<String, Value> = first_answer
            .as_object()
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the row's answer is an object"));
        responses.insert("USERNAME".to_string(), json!(&username));
        let (status, payload) = call(
            &router,
            "RespondToAuthChallenge",
            &json!({
                "ClientId": fixture.client_id,
                "ChallengeName": "SELECT_CHALLENGE",
                "Session": &session,
                "ChallengeResponses": Value::Object(responses),
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload)),
            (REFUSED, first_code),
            "case {case:?}: the first response must be refused as {first_code}, got {status} \
             with {payload}"
        );

        // The same session, now answered properly: whether it still carries the choice is
        // what the row asserts.
        let (status, payload) = call(
            &router,
            "RespondToAuthChallenge",
            &json!({
                "ClientId": fixture.client_id,
                "ChallengeName": "SELECT_CHALLENGE",
                "Session": &session,
                "ChallengeResponses": {
                    "USERNAME": &username,
                    "ANSWER": "PASSWORD",
                    "PASSWORD": GOOD_PASSWORD,
                },
            }),
        )
        .await;
        if ends_the_attempt {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (REFUSED, "NotAuthorizedException", SESSION_ALREADY_USED),
                "case {case:?}: the attempt is over, so the session carries no further \
                 response, got {status} with {payload}"
            );
        } else {
            assert!(
                status == 200
                    && payload["AuthenticationResult"]["AccessToken"]
                        .as_str()
                        .is_some_and(|token| !token.is_empty()),
                "case {case:?}: the choice is still outstanding, so naming the factor \
                 completes the sign-in, got {status} with {payload}"
            );
        }
    }
}
