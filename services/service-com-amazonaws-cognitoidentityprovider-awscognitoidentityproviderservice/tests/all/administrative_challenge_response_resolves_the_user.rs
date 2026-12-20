// SPDX-License-Identifier: CC0-1.0

//! Which user an ADMINISTRATIVE challenge response that presents NO `Session` acts for, over
//! the wire (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.AdminRespondToAuthChallenge`).
//!
//! RULE under test: a response presenting no `Session` carries no stored session to resolve
//! the user it acts for from — the two legs that ask for a password claim are served with
//! their challenge parameters alone and answer with the `SECRET_BLOCK` they echo, and a
//! response to any other challenge that leaves the session out answers nothing — so the only
//! name such a response carries is the `USERNAME` entry every challenge requires
//! (`smithy_query(query="doc",shape="AdminRespondToAuthChallengeRequest",member="ChallengeResponses")`).
//! This ADMINISTRATIVE surface resolves that name in the pool the request names before the
//! claim it carries is scored and before the absent session is reported: a name the pool holds
//! nobody under is refused as the user that does not exist — HTTP 400, `__type`
//! `UserNotFoundException`, `x-amzn-errortype` `UserNotFoundException:` and the fixed sentence
//! `User does not exist.`, the error this operation models for an absent user
//! (`smithy_query(query="operation",operation="AdminRespondToAuthChallenge")`) and the one the
//! administrative sign-in gives such a name — because the pool holds no user for a claim or a
//! session to be about.
//!
//! The rows span what the rule generalises over: WHICH challenge the response names (the two
//! claim legs and the challenges a session is handed out with), the FORM of the name the pool
//! holds nobody under (plain, email-shaped, carrying a plus sign, carrying non-ASCII letters),
//! and whether the response also names a device. Four controls close it: the same claim for a
//! user the pool DOES hold is refused as the claim it is, a session-carried challenge answered
//! with no session for a user the pool holds reports the absent session, an app client whose
//! `PreventUserExistenceErrors` is `ENABLED` reports nothing about the name, and a response
//! that PRESENTS a session is resolved by that session rather than by the name it carries.
//!
//! The harness is the one `error_wire.rs` builds for this service, reached through the test
//! crate root rather than copied.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::error_wire::{call, error_code, ok, router, ERRORTYPE, REFUSED};

/// The class a call naming a user the pool does not hold is refused with, and the whole
/// sentence it carries: fixed text that names no value from the request.
const USER_NOT_FOUND: &str = "UserNotFoundException";
const USER_NOT_FOUND_MESSAGE: &str = "User does not exist.";

/// The class a credential that does not check out earns anywhere in this API, the class a
/// request missing a member it has to carry is refused with, and the class a session value
/// this service never handed out earns.
const NOT_AUTHORIZED: &str = "NotAuthorizedException";
const INVALID_PARAMETER: &str = "InvalidParameterException";
const CODE_MISMATCH: &str = "CodeMismatchException";

/// A `Session` value nothing handed out, inside `SessionType`'s modelled length (20..4096).
const UNISSUED_SESSION: &str = "an-unissued-session-value-0123456789";

/// The user the controls name, which the pool holds.
const HELD: &str = "ada";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The two challenges whose response carries its own continuation and no session.
const PASSWORD_VERIFIER: &str = "PASSWORD_VERIFIER";
const DEVICE_PASSWORD_VERIFIER: &str = "DEVICE_PASSWORD_VERIFIER";

/// A challenge the sign-in is handed a session with, which a response therefore answers ON
/// that session.
const NEW_PASSWORD_REQUIRED: &str = "NEW_PASSWORD_REQUIRED";

/// A `DeviceKey` of the modelled form (`DeviceKeyType`, `^[\w-]+_[0-9a-f-]+$`), for the rows
/// whose response also names a device.
const DEVICE_KEY: &str = "us-east-1_00000000-0000-4000-8000-000000000000";

/// The `message` of an error body.
fn message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// One row: the challenge the response names, the name it answers for, and whether it also
/// names a device. No row presents a `Session`.
struct Row {
    case: &'static str,
    challenge_name: &'static str,
    username: &'static str,
    names_a_device: bool,
}

/// The rows differ along the challenge named, the form of the absent name, and whether a
/// device is named beside it.
const ROWS: &[Row] = &[
    Row {
        case: "a user's own password claim for a plain name",
        challenge_name: PASSWORD_VERIFIER,
        username: "nobody-here",
        names_a_device: false,
    },
    Row {
        case: "a user's own password claim for an email-shaped name",
        challenge_name: PASSWORD_VERIFIER,
        username: "someone@example.test",
        names_a_device: false,
    },
    Row {
        case: "a user's own password claim for a name carrying a plus sign",
        challenge_name: PASSWORD_VERIFIER,
        username: "someone+totp",
        names_a_device: false,
    },
    Row {
        case: "a user's own password claim for a name carrying non-ASCII letters",
        challenge_name: PASSWORD_VERIFIER,
        username: "zoë.müller",
        names_a_device: false,
    },
    Row {
        case: "a user's own password claim that also names a device",
        challenge_name: PASSWORD_VERIFIER,
        username: "nobody-with-a-device",
        names_a_device: true,
    },
    Row {
        case: "a remembered device's password claim",
        challenge_name: DEVICE_PASSWORD_VERIFIER,
        username: "nobody-on-a-device",
        names_a_device: false,
    },
    Row {
        case: "a remembered device's password claim that names the device",
        challenge_name: DEVICE_PASSWORD_VERIFIER,
        username: "nobody-on-that-device",
        names_a_device: true,
    },
    Row {
        case: "a new password, a challenge a session is handed out with, with no session",
        challenge_name: NEW_PASSWORD_REQUIRED,
        username: "nobody-choosing-a-password",
        names_a_device: false,
    },
    Row {
        case: "a software token's code, a challenge a session is handed out with, with no \
               session",
        challenge_name: "SOFTWARE_TOKEN_MFA",
        username: "nobody-with-a-token",
        names_a_device: false,
    },
    Row {
        case: "a custom challenge's answer with no session",
        challenge_name: "CUSTOM_CHALLENGE",
        username: "nobody-answering",
        names_a_device: false,
    },
];

/// The `ChallengeResponses` a response to `challenge_name` carries for `username`: the claim
/// entries the two claim legs ask for ("respond with `PASSWORD_CLAIM_SIGNATURE`,
/// `PASSWORD_CLAIM_SECRET_BLOCK`, and `TIMESTAMP`", `ChallengeResponses` in this service's
/// model), and the answer each other challenge asks for.
fn responses(challenge_name: &str, username: &str, names_a_device: bool) -> Value {
    let mut responses = Map::new();
    responses.insert("USERNAME".to_string(), json!(username));
    match challenge_name {
        PASSWORD_VERIFIER | DEVICE_PASSWORD_VERIFIER => {
            responses.insert(
                "PASSWORD_CLAIM_SIGNATURE".to_string(),
                json!("c2lnbmF0dXJl"),
            );
            responses.insert(
                "PASSWORD_CLAIM_SECRET_BLOCK".to_string(),
                json!("c2VjcmV0LWJsb2Nr"),
            );
            responses.insert(
                "TIMESTAMP".to_string(),
                json!("Mon Jan 1 00:00:00 UTC 2026"),
            );
        }
        NEW_PASSWORD_REQUIRED => {
            responses.insert("NEW_PASSWORD".to_string(), json!(GOOD_PASSWORD));
        }
        "SOFTWARE_TOKEN_MFA" => {
            responses.insert("SOFTWARE_TOKEN_MFA_CODE".to_string(), json!("123456"));
        }
        _ => {
            responses.insert("ANSWER".to_string(), json!("the-answer"));
        }
    }
    if names_a_device {
        responses.insert("DEVICE_KEY".to_string(), json!(DEVICE_KEY));
    }
    Value::Object(responses)
}

/// The request body of an administrative challenge response.
fn response_body(
    user_pool_id: &str,
    client_id: &str,
    challenge_name: &str,
    session: Option<&str>,
    responses: Value,
) -> Value {
    let mut body = Map::new();
    body.insert("UserPoolId".to_string(), json!(user_pool_id));
    body.insert("ClientId".to_string(), json!(client_id));
    body.insert("ChallengeName".to_string(), json!(challenge_name));
    if let Some(session) = session {
        body.insert("Session".to_string(), json!(session));
    }
    body.insert("ChallengeResponses".to_string(), responses);
    Value::Object(body)
}

/// A pool holding [`HELD`], with an app client carrying `extra`'s members.
async fn fixture(router: &MultiServiceRouter, name: &str, extra: Value) -> (String, String) {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id, got {created}"))
        .to_string();
    let mut client = Map::new();
    client.insert("UserPoolId".to_string(), json!(&user_pool_id));
    client.insert("ClientName".to_string(), json!(format!("{name}-client")));
    client.insert(
        "ExplicitAuthFlows".to_string(),
        json!([
            "ALLOW_USER_PASSWORD_AUTH",
            "ALLOW_ADMIN_USER_PASSWORD_AUTH",
            "ALLOW_USER_SRP_AUTH"
        ]),
    );
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            client.insert(member.clone(), value.clone());
        }
    }
    let created = ok(router, "CreateUserPoolClient", &Value::Object(client)).await;
    let client_id = created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id, got {created}"))
        .to_string();
    ok(
        router,
        "AdminCreateUser",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": HELD,
            "TemporaryPassword": GOOD_PASSWORD,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    (user_pool_id, client_id)
}

/// RULE: a response presenting no session and naming a user the pool holds nobody under is
/// refused as the user that does not exist, before the claim it carries is scored and before
/// the session it left out is reported.
#[tokio::test]
async fn a_response_with_no_session_for_an_absent_name_reports_the_user() {
    let router = router();
    let (user_pool_id, client_id) = fixture(&router, "admin-claim-user", json!({})).await;

    for row in ROWS {
        let case = row.case;
        let answered = call(
            &router,
            "AdminRespondToAuthChallenge",
            &response_body(
                &user_pool_id,
                &client_id,
                row.challenge_name,
                None,
                responses(row.challenge_name, row.username, row.names_a_device),
            ),
        )
        .await;
        assert_eq!(
            (
                answered.status,
                error_code(&answered.payload),
                message(&answered.payload)
            ),
            (REFUSED, USER_NOT_FOUND, USER_NOT_FOUND_MESSAGE),
            "case {case:?}: expected HTTP {REFUSED} {USER_NOT_FOUND} \
             {USER_NOT_FOUND_MESSAGE:?}, got {} with {}",
            answered.status,
            answered.payload
        );
        assert_eq!(
            answered.errortype.as_deref(),
            Some("UserNotFoundException:"),
            "case {case:?}: expected {ERRORTYPE} \"UserNotFoundException:\", got {:?}",
            answered.errortype
        );
        // The sentence is fixed text: it quotes neither the name the response carried nor
        // the claim it presented.
        assert!(
            !message(&answered.payload).contains(row.username),
            "case {case:?}: the refusal must quote no value from the request, got {}",
            answered.payload
        );
        // Nothing was written for a user that is not there: the pool still holds only the
        // user its fixture created.
        let listed = ok(&router, "ListUsers", &json!({ "UserPoolId": &user_pool_id })).await;
        let held: Vec<&str> = listed["Users"]
            .as_array()
            .map(|users| {
                users
                    .iter()
                    .filter_map(|user| user["Username"].as_str())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            held,
            vec![HELD],
            "case {case:?}: a refused response must create nobody, got {listed}"
        );
    }
}

/// One boundary row: the case, the pool and app client it runs against, the challenge it
/// names, the user it answers for, whether it presents a session, and the class and sentence
/// the refusal owes.
struct Boundary<'a> {
    case: &'a str,
    user_pool_id: &'a str,
    client_id: &'a str,
    challenge_name: &'a str,
    username: &'a str,
    presents_a_session: bool,
    code: &'a str,
    sentence: &'a str,
}

/// The rule's boundary: the ABSENT NAME is what this refusal reports, and only on a response
/// that presents no session to resolve its user from. For a user the pool holds, a claim is
/// refused as the claim it is and a session-carried challenge reports the session it was not
/// answered on; an app client that prevents user-existence errors reports nothing about the
/// name; and a response presenting a session is resolved by that session.
#[tokio::test]
async fn the_claim_and_the_session_keep_their_own_refusals() {
    let router = router();
    let (user_pool_id, client_id) = fixture(&router, "admin-claim-control", json!({})).await;
    let (hiding_pool, hiding_client) = fixture(
        &router,
        "admin-claim-hidden",
        json!({ "PreventUserExistenceErrors": "ENABLED" }),
    )
    .await;

    // The rows differ along what keeps its own refusal: the claim, the absent session, the
    // app client's own configuration, and a session the response did present.
    let rows = [
        Boundary {
            case: "a claim for the user the pool holds, which proves no password",
            user_pool_id: user_pool_id.as_str(),
            client_id: client_id.as_str(),
            challenge_name: PASSWORD_VERIFIER,
            username: HELD,
            presents_a_session: false,
            code: NOT_AUTHORIZED,
            sentence: "Incorrect username or password.",
        },
        Boundary {
            case: "a session-carried challenge answered with no session, for the user the pool \
                   holds",
            user_pool_id: user_pool_id.as_str(),
            client_id: client_id.as_str(),
            challenge_name: NEW_PASSWORD_REQUIRED,
            username: HELD,
            presents_a_session: false,
            code: INVALID_PARAMETER,
            sentence: "Missing required parameter Session",
        },
        Boundary {
            case: "a claim for an absent name on an app client that prevents user-existence \
                   errors",
            user_pool_id: hiding_pool.as_str(),
            client_id: hiding_client.as_str(),
            challenge_name: PASSWORD_VERIFIER,
            username: "nobody-here",
            presents_a_session: false,
            code: NOT_AUTHORIZED,
            sentence: "Incorrect username or password.",
        },
        Boundary {
            case: "a response for an absent name that presents a session of its own",
            user_pool_id: user_pool_id.as_str(),
            client_id: client_id.as_str(),
            challenge_name: NEW_PASSWORD_REQUIRED,
            username: "nobody-here",
            presents_a_session: true,
            code: CODE_MISMATCH,
            sentence: "Invalid code/session provided",
        },
    ];

    for row in rows {
        let case = row.case;
        let answered = call(
            &router,
            "AdminRespondToAuthChallenge",
            &response_body(
                row.user_pool_id,
                row.client_id,
                row.challenge_name,
                row.presents_a_session.then_some(UNISSUED_SESSION),
                responses(row.challenge_name, row.username, false),
            ),
        )
        .await;
        assert_eq!(
            (
                answered.status,
                error_code(&answered.payload),
                message(&answered.payload)
            ),
            (REFUSED, row.code, row.sentence),
            "case {case:?}: expected HTTP {REFUSED} {} {:?}, got {} with {}",
            row.code,
            row.sentence,
            answered.status,
            answered.payload
        );
    }
}
