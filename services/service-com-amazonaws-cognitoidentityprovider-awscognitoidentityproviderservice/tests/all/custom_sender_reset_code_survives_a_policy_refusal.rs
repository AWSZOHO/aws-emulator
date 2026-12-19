// SPDX-License-Identifier: CC0-1.0

//! The code a custom email sender delivered, carried through a refusal that is not about the
//! code at all.
//!
//! The rule pinned here: on a pool whose `LambdaConfig` carries a `CustomEmailSender` — "this
//! trigger routes all email notifications from a user pool to a Lambda function"
//! (`LambdaConfigType$CustomEmailSender`, this service's model) — the code the function is
//! handed, "encrypt[ed]" under the key the pool configured (`LambdaConfigType$KMSKeyID`: "the
//! ARN of an KMS key. Amazon Cognito uses the key to encrypt codes and temporary passwords
//! sent to `CustomEmailSender` and `CustomSMSSender`"), is recoverable by a reader of that
//! published message format and is the ONE live credential of its flow: it is spent by the
//! call that COMPLETES the flow and by nothing else. So a `ConfirmForgotPassword` the pool's
//! password policy refuses — `InvalidPasswordException`, "this exception is thrown when the
//! Amazon Cognito service encounters an invalid password" — leaves the delivered code
//! outstanding and the stored password untouched, the SAME delivered code completes the reset
//! afterwards, and completing it changes the password without disturbing the tokens minted
//! before it.
//!
//! Every code below is read out of what the trigger function itself reported: on such a pool
//! the function is the whole delivery path, so a code no reader of the encrypted message can
//! recover is a code the flow never obtains — the refusal, the acceptance and the sessions
//! behind them are then all unreachable.
//!
//! The rows differ along which requirement of the pool's `PasswordPolicy` the submitted
//! password misses — its `MinimumLength` and each of `RequireUppercase`, `RequireLowercase`,
//! `RequireNumbers` and `RequireSymbols`
//! (`smithy_query(query="shape",shape="PasswordPolicyType")`) — because the rule is about any
//! refusal that is not about the code, and each row's password misses exactly that one
//! requirement. They are presented in turn against ONE delivered code, so the code has to
//! survive every one of them.
//!
//! The harness is the one `crate::custom_email_sender_node_handler` builds for this trigger: a
//! key, a queue and a `nodejs22.x` function that opens the encrypted code with the runtime's
//! own SDK and `crypto` and forwards the plaintext.

use serde_json::{json, Value};

use crate::custom_email_sender_node_handler::{
    cognito, create_function, handler_source, kms, next_report, ok, refusal, reported_code,
    router, sqs, GOOD_PASSWORD, NEW_PASSWORD,
};

/// How many decimal digits the verification code of a sign-up and of a password reset carries.
const CODE_DIGITS: usize = 6;

/// The fixed sentence `ConfirmForgotPassword` words a password-policy refusal with, ahead of
/// the clause for the requirement the password missed.
const POLICY_PREFIX: &str = "Password does not conform to policy: ";

/// The one sentence a consumer answers once nothing is outstanding to compare a presented
/// value against, which is the state the COMPLETED reset leaves its code in.
const EXPIRED_CODE_MESSAGE: &str = "Invalid code provided, please request a code again.";

/// The `triggerSource` of the stage that delivers a sign-up's confirmation code.
const SIGN_UP_SOURCE: &str = "CustomEmailSender_SignUp";

/// The `triggerSource` of the stage that delivers a password-reset code.
const RESET_SOURCE: &str = "CustomEmailSender_ForgotPassword";

/// One row: a password that misses exactly one requirement of the pool's policy, and the
/// clause the refusal of it must carry.
struct Row {
    /// The case every assertion of this row names.
    case: &'static str,
    /// The `Password` the reset confirmation submits.
    password: &'static str,
    /// The clause the refusal carries after [`POLICY_PREFIX`].
    requirement: &'static str,
}

/// The policy the pool configures: every requirement a `PasswordPolicyType` can set, so each
/// row below can miss one of them on its own.
fn password_policy() -> Value {
    json!({
        "MinimumLength": 12,
        "RequireUppercase": true,
        "RequireLowercase": true,
        "RequireNumbers": true,
        "RequireSymbols": true,
    })
}

/// The table: one row per requirement of [`password_policy`], each row's password carrying
/// every other requirement so the clause it earns is unambiguous.
fn rows() -> [Row; 5] {
    [
        Row {
            case: "a password shorter than the configured minimum length",
            password: "Ab1!c",
            requirement: "Password not long enough",
        },
        Row {
            case: "a password with no uppercase character",
            password: "res3tpassword!",
            requirement: "Password must have uppercase characters",
        },
        Row {
            case: "a password with no lowercase character",
            password: "RES3TPASSWORD!",
            requirement: "Password must have lowercase characters",
        },
        Row {
            case: "a password with no numeric character",
            password: "ResetPassword!",
            requirement: "Password must have numeric characters",
        },
        Row {
            case: "a password with no symbol character",
            password: "Res3tPassword",
            requirement: "Password must have symbol characters",
        },
    ]
}

/// The access token of a sign-in answer, which is what a self-service read is authorized by.
fn token_member(case: &str, answer: &Value, member: &str) -> String {
    answer["AuthenticationResult"][member]
        .as_str()
        .filter(|token| !token.is_empty())
        .unwrap_or_else(|| panic!("case {case:?}: expected an {member} in {answer}"))
        .to_string()
}

/// RULE: the code the custom sender delivered is spent by the call that completes its flow and
/// by nothing else — a reset confirmation the pool's password policy refuses keeps it
/// outstanding, and the reset that finally completes with it leaves the sessions minted before
/// it in force.
#[tokio::test]
async fn a_policy_refused_reset_keeps_the_delivered_code_and_the_live_sessions() {
    let router = router();
    let queue = sqs(
        &router,
        "CreateQueue",
        &json!({ "QueueName": "policy-refusal-reports" }),
    )
    .await;
    let queue_url = queue["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateQueue must mint a URL, got {queue}"))
        .to_string();
    let created = kms(
        &router,
        "CreateKey",
        &json!({ "Description": "the custom sender's key" }),
    )
    .await;
    let key_arn = created["KeyMetadata"]["Arn"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateKey must mint a key ARN, got {created}"))
        .to_string();
    let function_arn =
        create_function(&router, "policy-refusal-sender", &handler_source(&queue_url)).await;
    let pool = ok(
        &router,
        "CreateUserPool",
        &json!({
            "PoolName": "policy-refusal-pool",
            "AutoVerifiedAttributes": ["email"],
            "Policies": { "PasswordPolicy": password_policy() },
            "LambdaConfig": {
                "CustomEmailSender": { "LambdaVersion": "V1_0", "LambdaArn": function_arn },
                "KMSKeyID": key_arn,
            },
        }),
    )
    .await;
    let user_pool_id = pool["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPool must mint an id, got {pool}"))
        .to_string();
    let client = ok(
        &router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "policy-refusal-app",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = client["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateUserPoolClient must mint a client id, got {client}"))
        .to_string();

    // The registration's own code, recovered from the encrypted message the function was
    // handed: the first code this flow needs, and the one that confirms the account.
    let case = "the sign-up confirmation";
    let username = "policy-refusal-user";
    let address = "policy-refusal-user@example.test";
    ok(
        &router,
        "SignUp",
        &json!({
            "ClientId": client_id,
            "Username": username,
            "Password": GOOD_PASSWORD,
            "UserAttributes": [{ "Name": "email", "Value": address }],
        }),
    )
    .await;
    let sign_up_code = reported_code(
        case,
        &next_report(&router, case, &queue_url).await,
        SIGN_UP_SOURCE,
        CODE_DIGITS,
    );
    ok(
        &router,
        "ConfirmSignUp",
        &json!({
            "ClientId": client_id,
            "Username": username,
            "ConfirmationCode": sign_up_code,
        }),
    )
    .await;

    // The session the user holds BEFORE any reset, which the reset must not disturb.
    let signed_in = ok(
        &router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let access_token = token_member(case, &signed_in, "AccessToken");
    let refresh_token = token_member(case, &signed_in, "RefreshToken");
    let before = ok(&router, "GetUser", &json!({ "AccessToken": access_token })).await;
    assert_eq!(
        before["Username"].as_str(),
        Some(username),
        "case {case:?}: expected the pre-reset token to read its own user, got {before}"
    );

    // The reset's own code, delivered to the same function and recovered the same way.
    let case = "the password reset";
    ok(
        &router,
        "ForgotPassword",
        &json!({ "ClientId": client_id, "Username": username }),
    )
    .await;
    let reset_code = reported_code(
        case,
        &next_report(&router, case, &queue_url).await,
        RESET_SOURCE,
        CODE_DIGITS,
    );
    assert_ne!(
        reset_code, sign_up_code,
        "case {case:?}: expected a code of this flow's own, got the one the sign-up delivered"
    );

    // Every refusal that is not about the code: the clause names the requirement the password
    // missed, and nothing the caller holds moves.
    for row in rows() {
        let case = row.case;
        let (status, body) = cognito(
            &router,
            "ConfirmForgotPassword",
            &json!({
                "ClientId": client_id,
                "Username": username,
                "ConfirmationCode": reset_code,
                "Password": row.password,
            }),
        )
        .await;
        assert_eq!(
            (status, refusal(&body)),
            (
                400,
                (
                    "InvalidPasswordException".to_string(),
                    format!("{POLICY_PREFIX}{}", row.requirement)
                )
            ),
            "case {case:?}: expected the policy refusal of this requirement, got {status} with \
             {body}"
        );
        // The password in force is still the one the sign-up set: a refused reset writes
        // nothing.
        let (still_signs_in, answer) = cognito(
            &router,
            "InitiateAuth",
            &json!({
                "ClientId": client_id,
                "AuthFlow": "USER_PASSWORD_AUTH",
                "AuthParameters": { "USERNAME": username, "PASSWORD": GOOD_PASSWORD },
            }),
        )
        .await;
        assert_eq!(
            still_signs_in, 200,
            "case {case:?}: the password the refused reset did not replace must still sign the \
             user in, got {still_signs_in} with {answer}"
        );
    }

    // The code survived every one of them: the SAME delivered code completes the reset.
    let case = "the completed reset";
    let completed = ok(
        &router,
        "ConfirmForgotPassword",
        &json!({
            "ClientId": client_id,
            "Username": username,
            "ConfirmationCode": reset_code,
            "Password": NEW_PASSWORD,
        }),
    )
    .await;
    assert_eq!(
        completed,
        json!({}),
        "case {case:?}: expected the completed reset to answer an empty body, got {completed}"
    );
    let (signed_in_again, answer) = cognito(
        &router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": NEW_PASSWORD },
        }),
    )
    .await;
    assert_eq!(
        signed_in_again, 200,
        "case {case:?}: the password the reset settled on must sign the user in, got \
         {signed_in_again} with {answer}"
    );
    let (refused, refusal_body) = cognito(
        &router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    assert_eq!(
        (refused, refusal(&refusal_body).0),
        (400, "NotAuthorizedException".to_string()),
        "case {case:?}: the password the reset replaced must no longer sign the user in, got \
         {refused} with {refusal_body}"
    );

    // The reset changed the password, not the sessions: the access token minted before it
    // still reads the user, and the refresh token minted before it still mints a fresh one.
    let after = ok(&router, "GetUser", &json!({ "AccessToken": access_token })).await;
    assert_eq!(
        after["Username"], before["Username"],
        "case {case:?}: expected the pre-reset token to read the same user, got {after}"
    );
    let refreshed = ok(
        &router,
        "InitiateAuth",
        &json!({
            "ClientId": client_id,
            "AuthFlow": "REFRESH_TOKEN_AUTH",
            "AuthParameters": { "REFRESH_TOKEN": refresh_token },
        }),
    )
    .await;
    let renewed = token_member(case, &refreshed, "AccessToken");
    assert_ne!(
        renewed, access_token,
        "case {case:?}: expected the renewal to mint its own access token"
    );

    // And the completed reset is what SPENT the code: nothing is outstanding to present again.
    let (spent, body) = cognito(
        &router,
        "ConfirmForgotPassword",
        &json!({
            "ClientId": client_id,
            "Username": username,
            "ConfirmationCode": reset_code,
            "Password": NEW_PASSWORD,
        }),
    )
    .await;
    assert_eq!(
        (spent, refusal(&body)),
        (
            400,
            (
                "ExpiredCodeException".to_string(),
                EXPIRED_CODE_MESSAGE.to_string()
            )
        ),
        "case {case:?}: expected the code the completed reset spent to be gone, got {spent} \
         with {body}"
    );
}
