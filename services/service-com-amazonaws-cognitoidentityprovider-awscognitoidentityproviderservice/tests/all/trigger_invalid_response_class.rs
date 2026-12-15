// SPDX-License-Identifier: CC0-1.0

//! Which modelled Lambda error a user-pool trigger that WAS INVOKED and ANSWERED leaves the
//! operation that fired it to report.
//!
//! RULE: a pool's configured trigger function that this service invoked successfully but that
//! answered output the trigger's verdict cannot be read out of fails the operation that fired
//! it with `InvalidLambdaResponseException` ("This exception is thrown when Amazon Cognito
//! encounters an invalid Lambda response", this service's model, HTTP 400), carrying the fixed
//! sentence that answer earns; `UnexpectedLambdaException` ("an unexpected exception with
//! Lambda") is reserved for an invocation that produced NO answer from the function at all.
//! The two are separately modelled, separately bound error classes and are not
//! interchangeable: the first reports a deterministic defect in the pool's own trigger code,
//! the second a failure to invoke or complete the invocation.
//!
//! The rows span what the rule generalises over — WHICH `LambdaConfig` member answered
//! unusably and WHAT is unreadable about the answer: a gating registration trigger stating a
//! response member in a type the event did not deliver it in, a following trigger whose answer
//! rewrites the envelope's own account, a gating sign-in trigger that answered no document at
//! all, and a token generation whose override details are not a document. Each row is the
//! member of `crate::trigger_invocation_failure_class`'s own table, driven to the opposite
//! outcome, so the two suites together pin that the classification follows the OUTCOME of the
//! invocation and not the member that was invoked. The custom MESSAGE trigger's own unusable
//! answers are owned by `crate::custom_message_trigger`.
//!
//! Each row also states what the refused operation LEFT BEHIND, which differs with the stage
//! the trigger sits at: a trigger that gates a registration leaves no account, one that
//! follows a confirmation leaves the user confirmed, and a refused sign-in mints no token.
//!
//! Every row runs against a REAL `python3.12` deployment package, with Cognito and Lambda
//! mounted on one engine as the assembled emulator mounts them, so each answer judged here is
//! an answer this emulator's own Lambda produced. Nothing is asserted against a value baked
//! into the service: the pool id, the client id and the function ARN all come back from the
//! state the setup calls created.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::pre_token_generation_overrides::{
    cognito, grouped_user, ok, pool_with_client, router, running_function, GOOD_PASSWORD,
};
use crate::trigger_invocation_failure_class::Member;

/// The modelled error an operation reports for a trigger that answered output its verdict
/// cannot be read out of.
const INVALID_LAMBDA_RESPONSE: &str = "InvalidLambdaResponseException";

/// The modelled error reserved for an invocation that produced no answer from the function.
const UNEXPECTED_LAMBDA: &str = "UnexpectedLambdaException";

/// How Amazon Cognito states that a function returned something it cannot read as the
/// trigger's answer. Fixed text, quoting none of the output back.
const UNRECOGNIZABLE: &str = "Unrecognizable lambda output";

/// How Amazon Cognito states that a function answered an event naming another account than the
/// one it was handed. Fixed text, quoting neither name.
const USERNAME_MISMATCH: &str =
    "Invalid user name. User name in Lambda mismatches the actual username.";

/// The sentence a pool whose trigger names a function that cannot be invoked at all earns:
/// the trigger and the class the invocation failed with, which for a function Lambda holds no
/// record of is the authorization failure.
const INVOCATION_FAILED: &str = "PreSignUp invocation failed due to error AccessDeniedException.";

/// The sentence a read of an account no pool holds is refused with. Fixed text.
const USER_NOT_FOUND: &str = "User does not exist.";

/// The status an account whose sign-up has been confirmed is held in
/// (`smithy_query(query="shape",shape="UserStatusType")`).
const CONFIRMED: &str = "CONFIRMED";

/// A handler that corrupts its answer in the way the stage that invoked it makes unreadable,
/// and answers everything else with the event exactly as delivered.
///
/// One function serves every row: the corruption is chosen from the event's own
/// `triggerSource`, so each row's answer is produced by code that really ran rather than by
/// the test.
const CORRUPTING_HANDLER: &str = r#"
def lambda_handler(event, context):
    source = event.get("triggerSource") or ""
    response = event.setdefault("response", {})
    if source.startswith("PreSignUp"):
        # A response member answered in a type the event did not deliver it in.
        response["autoConfirmUser"] = "not-a-boolean"
        return event
    if source.startswith("PostConfirmation"):
        # The envelope's own account rewritten by the function.
        event["userName"] = 1234
        return event
    if source.startswith("PreAuthentication"):
        # Output that is no document at all.
        return "not-a-document"
    if source.startswith("TokenGeneration"):
        # Override details that are not a document.
        response["claimsOverrideDetails"] = "not-a-document"
        return event
    return event
"#;

/// A handler that answers the event it was handed, which is what lets a stage through.
const PASSING_HANDLER: &str = r#"
def lambda_handler(event, context):
    return event
"#;

/// The error code of a Cognito error body (`__type`), without its namespace, and its message.
fn refusal(body: &Value) -> (String, String) {
    (
        body.get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .rsplit('#')
            .next()
            .unwrap_or_default()
            .to_string(),
        body.get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    )
}

/// Create `username` as an UNCONFIRMED self-service registrant of the pool `client_id`
/// belongs to, which is the account a confirmation is then about.
async fn registrant(router: &MultiServiceRouter, client_id: &str, username: &str) {
    ok(
        router,
        "SignUp",
        &json!({
            "ClientId": client_id,
            "Username": username,
            "Password": GOOD_PASSWORD,
            "UserAttributes": [{ "Name": "email", "Value": format!("{username}@example.test") }],
        }),
    )
    .await;
}

/// Drive the operation that fires `member`'s trigger for the account `username`, and answer
/// what that operation responded with.
async fn fire(
    router: &MultiServiceRouter,
    member: Member,
    user_pool_id: &str,
    client_id: &str,
    username: &str,
) -> (u16, Value) {
    match member {
        Member::PreSignUp => {
            cognito(
                router,
                "AdminCreateUser",
                &json!({
                    "UserPoolId": user_pool_id,
                    "Username": username,
                    "MessageAction": "SUPPRESS",
                    "UserAttributes": [
                        { "Name": "email", "Value": format!("{username}@example.test") },
                    ],
                }),
            )
            .await
        }
        Member::PostConfirmation => {
            // This pool configures no registration trigger, so the sign-up itself fires
            // nothing and the account it leaves behind is what the confirmation is about.
            registrant(router, client_id, username).await;
            cognito(
                router,
                "AdminConfirmSignUp",
                &json!({ "UserPoolId": user_pool_id, "Username": username }),
            )
            .await
        }
        Member::PreAuthentication | Member::PreTokenGeneration => {
            grouped_user(router, user_pool_id, username).await;
            cognito(
                router,
                "AdminInitiateAuth",
                &json!({
                    "UserPoolId": user_pool_id,
                    "ClientId": client_id,
                    "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
                    "AuthParameters": { "USERNAME": username, "PASSWORD": GOOD_PASSWORD },
                }),
            )
            .await
        }
    }
}

/// What the refused operation must have left behind, which is decided by the stage the
/// trigger sits at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LeftBehind {
    /// A trigger that GATES a registration: the account was never stored.
    NoAccount,
    /// A trigger that FOLLOWS a confirmation: the confirmation was already settled when the
    /// function ran, so the user is confirmed whatever it answered.
    ConfirmedUser,
    /// A trigger that GATES a sign-in: no token was minted.
    NoTokens,
}

/// Assert what the operation refused for `username` left behind.
async fn assert_left_behind(
    router: &MultiServiceRouter,
    case: &str,
    left_behind: LeftBehind,
    user_pool_id: &str,
    username: &str,
    answered: &Value,
) {
    match left_behind {
        LeftBehind::NoTokens => assert!(
            answered.get("AuthenticationResult").is_none(),
            "case {case:?}: expected a refused sign-in to mint no token, got {answered}"
        ),
        LeftBehind::NoAccount | LeftBehind::ConfirmedUser => {
            let (status, read) = cognito(
                router,
                "AdminGetUser",
                &json!({ "UserPoolId": user_pool_id, "Username": username }),
            )
            .await;
            if left_behind == LeftBehind::NoAccount {
                let (code, message) = refusal(&read);
                assert_eq!(
                    (code.as_str(), message.as_str()),
                    ("UserNotFoundException", USER_NOT_FOUND),
                    "case {case:?}: expected the refused registration to store no account, got \
                     {status} ({read})"
                );
            } else {
                assert_eq!(
                    (status, read["UserStatus"].as_str()),
                    (200, Some(CONFIRMED)),
                    "case {case:?}: expected the confirmation to stand, got {status} ({read})"
                );
            }
        }
    }
}

/// RULE: whichever `LambdaConfig` member answered, an answer no verdict can be read out of is
/// the invalid-response class and carries that answer's own fixed sentence.
#[tokio::test]
async fn an_unusable_trigger_answer_is_the_invalid_response_class() {
    let router = router();
    let function_arn = running_function(&router, "corrupting-trigger", CORRUPTING_HANDLER).await;

    // (member, the sentence the answer earns, what the refused operation left behind)
    let rows: [(Member, &str, LeftBehind); 4] = [
        (Member::PreSignUp, UNRECOGNIZABLE, LeftBehind::NoAccount),
        (
            Member::PostConfirmation,
            USERNAME_MISMATCH,
            LeftBehind::ConfirmedUser,
        ),
        (
            Member::PreAuthentication,
            UNRECOGNIZABLE,
            LeftBehind::NoTokens,
        ),
        (
            Member::PreTokenGeneration,
            UNRECOGNIZABLE,
            LeftBehind::NoTokens,
        ),
    ];

    for (index, (member, sentence, left_behind)) in rows.into_iter().enumerate() {
        let case = member.trigger();
        let (user_pool_id, client_id) = pool_with_client(
            &router,
            &format!("unusable-answer-{index}"),
            member.lambda_config(&function_arn),
        )
        .await;
        let username = format!("subject{index}");
        let (status, answered) = fire(&router, member, &user_pool_id, &client_id, &username).await;
        let (code, message) = refusal(&answered);
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, INVALID_LAMBDA_RESPONSE, sentence),
            "case {case:?}: expected HTTP 400 {INVALID_LAMBDA_RESPONSE} {sentence:?}, got \
             {status} ({answered})"
        );
        assert_left_behind(
            &router,
            case,
            left_behind,
            &user_pool_id,
            &username,
            &answered,
        )
        .await;
    }
}

/// RULE: the two Lambda error classes are not interchangeable — the SAME operation on the
/// SAME trigger member answers the invalid-response class for a function that answered
/// unusably and the unexpected-failure class for an invocation that reached no function,
/// while a function that answered the event it was handed is served.
#[tokio::test]
async fn the_answer_and_the_invocation_are_different_classes() {
    let router = router();
    let corrupting = running_function(&router, "answers-unusably", CORRUPTING_HANDLER).await;
    let passing = running_function(&router, "answers-the-event", PASSING_HANDLER).await;
    // A function Lambda holds no record of: no invocation of it can reach a function, so the
    // operation reports the invocation and not an answer.
    let absent = passing.replace("answers-the-event", "never-created");

    // One row below: the case, the pre-sign-up function the pool configures, and the error
    // class and sentence the create earns — `None` for the row that is served.
    type ClassRow<'row> = (&'static str, &'row str, Option<(&'static str, &'static str)>);
    let rows: [ClassRow<'_>; 3] = [
        (
            "a function that answered output no verdict can be read out of",
            &corrupting,
            Some((INVALID_LAMBDA_RESPONSE, UNRECOGNIZABLE)),
        ),
        (
            "a trigger naming a function that cannot be invoked at all",
            &absent,
            Some((UNEXPECTED_LAMBDA, INVOCATION_FAILED)),
        ),
        (
            "a function that answered the event it was handed",
            &passing,
            None,
        ),
    ];

    for (index, (case, function_arn, refused_with)) in rows.into_iter().enumerate() {
        let (user_pool_id, _) = pool_with_client(
            &router,
            &format!("classified-{index}"),
            json!({ "PreSignUp": function_arn }),
        )
        .await;
        let username = format!("invited{index}");
        let (status, answered) = fire(
            &router,
            Member::PreSignUp,
            &user_pool_id,
            "unused-client",
            &username,
        )
        .await;

        let Some((expected_code, expected_message)) = refused_with else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the create to be served, got {status} ({answered})"
            );
            let (read_status, read) = cognito(
                &router,
                "AdminGetUser",
                &json!({ "UserPoolId": user_pool_id, "Username": username }),
            )
            .await;
            assert_eq!(
                (read_status, read["Username"].as_str()),
                (200, Some(username.as_str())),
                "case {case:?}: expected the created account to read back, got {read_status} \
                 ({read})"
            );
            continue;
        };

        let (code, message) = refusal(&answered);
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, expected_code, expected_message),
            "case {case:?}: expected HTTP 400 {expected_code} {expected_message:?}, got {status} \
             ({answered})"
        );
    }
}
