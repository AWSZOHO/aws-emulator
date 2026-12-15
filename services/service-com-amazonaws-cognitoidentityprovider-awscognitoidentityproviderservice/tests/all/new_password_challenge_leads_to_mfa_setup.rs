// SPDX-License-Identifier: CC0-1.0

//! What a `NEW_PASSWORD_REQUIRED` response leaves a sign-in at, over the wire
//! (`POST /` with `X-Amz-Target:
//! AWSCognitoIdentityProviderService.InitiateAuth` / `.RespondToAuthChallenge`
//! and the administrative pair).
//!
//! The rule under test: **the password a `NEW_PASSWORD_REQUIRED` response
//! chooses is the sign-in's FIRST factor, so answering that challenge leaves the
//! sign-in owing exactly what every other settled password leaves it owing — the
//! second factor the pool's MFA mode and the user's own activated factors
//! decide.** A pool that requires a factor from every sign-in
//! (`MfaConfiguration` of `ON`, where "MFA tokens are required for all user
//! sign-ins" — `smithy_query(query="operation",operation="SetUserPoolMfaConfig")`)
//! from a user that has activated none therefore answers the response with
//! `ChallengeName = MFA_SETUP`, a `Session` and NO `AuthenticationResult`
//! (`smithy_query(query="operation",operation="RespondToAuthChallenge")` lists
//! all three output members, and `MFA_SETUP` is a `ChallengeNameType`), and the
//! tokens are minted only by the response that answers the setup once a factor
//! has been registered on that session. A pool that requires no factor completes
//! the same sign-in, because there is nothing left for it to owe.
//!
//! The rows span what the rule generalises over: the pool's `MfaConfiguration`
//! (`ON`, `OPTIONAL`, `OFF`), whether the user has activated a factor already,
//! and which pair of operations drives the sign-in (the client-side pair and the
//! administrative pair). The recorded case is the first row.
//!
//! The one-time password the enrolment presents is computed from the key the
//! association answered with — the arithmetic an authenticator app does — exactly
//! as the sibling software-token suites compute it; everything else (the pool,
//! the app client, the admin-created user, the challenge sessions and the
//! enrolment) comes from this service's own operations.

use std::time::SystemTime;

use serde_json::{json, Value};

use super::software_token_setup::{
    app_client, current_step, dispatch, emulator, ok, ok_self_service, one_time_password, pool,
    Emulator,
};

/// The user every row signs in, created by an administrator with a temporary
/// password so its first sign-in owes the new-password challenge.
const USERNAME: &str = "ada";

/// The temporary password `AdminCreateUser` sets, and the password the
/// new-password response chooses. Both satisfy a default pool's policy.
const TEMPORARY_PASSWORD: &str = "Temp0rary!2024";
const CHOSEN_PASSWORD: &str = "Passw0rd!2024";

/// The challenge a sign-in that owes a password change answers, and the one a
/// pool that requires a factor the user has not registered owes next
/// (`smithy_query(query="shape",shape="ChallengeNameType")`).
const NEW_PASSWORD_REQUIRED: &str = "NEW_PASSWORD_REQUIRED";
const MFA_SETUP: &str = "MFA_SETUP";

/// Which pair of operations drives a sign-in: the client-side pair a signed-in
/// user's own client calls, and the administrative pair an administrator calls.
#[derive(Clone, Copy, Debug)]
enum Driver {
    SelfService,
    Administrative,
}

impl Driver {
    /// The operation that STARTS a sign-in through this pair.
    fn initiate(self) -> &'static str {
        match self {
            Self::SelfService => "InitiateAuth",
            Self::Administrative => "AdminInitiateAuth",
        }
    }

    /// The operation that ANSWERS a challenge through this pair.
    fn respond(self) -> &'static str {
        match self {
            Self::SelfService => "RespondToAuthChallenge",
            Self::Administrative => "AdminRespondToAuthChallenge",
        }
    }

    /// Whether a client signs this pair: the administrative operations carry a
    /// SigV4 credential scope, the self-service ones carry none at all.
    fn signed(self) -> bool {
        matches!(self, Self::Administrative)
    }

    /// The flow this pair signs a user in with.
    fn auth_flow(self) -> &'static str {
        match self {
            Self::SelfService => "USER_PASSWORD_AUTH",
            Self::Administrative => "ADMIN_USER_PASSWORD_AUTH",
        }
    }

    /// This pair's sign-in request for `fixture`.
    fn sign_in_body(self, fixture: &Fixture) -> Value {
        let mut body = json!({
            "ClientId": fixture.client_id,
            "AuthFlow": self.auth_flow(),
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": TEMPORARY_PASSWORD },
        });
        if self.signed() {
            body["UserPoolId"] = json!(fixture.user_pool_id);
        }
        body
    }

    /// This pair's response to `challenge` on `session`, carrying `responses`.
    fn respond_body(
        self,
        fixture: &Fixture,
        challenge: &str,
        session: &str,
        responses: Value,
    ) -> Value {
        let mut body = json!({
            "ClientId": fixture.client_id,
            "ChallengeName": challenge,
            "Session": session,
            "ChallengeResponses": responses,
        });
        if self.signed() {
            body["UserPoolId"] = json!(fixture.user_pool_id);
        }
        body
    }
}

/// A created pool and the app client every row signs in through.
struct Fixture {
    user_pool_id: String,
    client_id: String,
}

/// Create a pool whose MFA mode is `mfa_configuration`, an app client of it, and
/// an administrator-created user holding a temporary password.
async fn fixture(emulator: &Emulator, name: &str, mfa_configuration: &str) -> Fixture {
    let user_pool_id = pool(emulator, name, json!({})).await;
    let mut mfa_config = json!({
        "UserPoolId": user_pool_id,
        "MfaConfiguration": mfa_configuration,
    });
    if mfa_configuration != "OFF" {
        // "SoftwareTokenMfaConfiguration: Configures a user pool for time-based
        // one-time password (TOTP) MFA"
        // (`smithy_query(query="operation",operation="SetUserPoolMfaConfig")`),
        // which is the factor such a pool offers its users to set up.
        mfa_config["SoftwareTokenMfaConfiguration"] = json!({ "Enabled": true });
    }
    ok(emulator, "SetUserPoolMfaConfig", &mfa_config).await;
    let client_id = app_client(emulator, &user_pool_id, "new-password-mfa", json!({})).await;
    ok(
        emulator,
        "AdminCreateUser",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "TemporaryPassword": TEMPORARY_PASSWORD,
            "MessageAction": "SUPPRESS",
        }),
    )
    .await;
    Fixture {
        user_pool_id,
        client_id,
    }
}

/// Start the sign-in of the admin-created user through `driver` and answer the
/// session its `NEW_PASSWORD_REQUIRED` challenge is outstanding on.
async fn new_password_challenge(emulator: &Emulator, case: &str, driver: Driver, fixture: &Fixture) -> String {
    let (status, started) = dispatch(
        emulator,
        driver.initiate(),
        &driver.sign_in_body(fixture),
        driver.signed(),
    )
    .await;
    assert_eq!(
        (status, started["ChallengeName"].as_str()),
        (200, Some(NEW_PASSWORD_REQUIRED)),
        "case {case:?}: an admin-created user's first sign-in owes {NEW_PASSWORD_REQUIRED}, \
         got {status} with {started}"
    );
    session_of(case, &started)
}

/// The `Session` a response carries, which is what the next call presents.
fn session_of(case: &str, payload: &Value) -> String {
    payload["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a session, got {payload}"))
        .to_string()
}

/// Answer the new-password challenge on `session` through `driver`.
async fn answer_new_password(
    emulator: &Emulator,
    case: &str,
    driver: Driver,
    fixture: &Fixture,
    session: &str,
) -> Value {
    let (status, answered) = dispatch(
        emulator,
        driver.respond(),
        &driver.respond_body(
            fixture,
            NEW_PASSWORD_REQUIRED,
            session,
            json!({ "USERNAME": USERNAME, "NEW_PASSWORD": CHOSEN_PASSWORD }),
        ),
        driver.signed(),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the new-password response must be served, got {status} with {answered}"
    );
    answered
}

/// RULE (the MFA-required half): answering `NEW_PASSWORD_REQUIRED` on a pool that
/// requires a second factor from a user that has activated none does not complete
/// the sign-in — it answers the `MFA_SETUP` challenge with a session and no
/// tokens, and the tokens are issued by the response that answers that setup once
/// a factor has been registered on it.
#[tokio::test]
async fn answering_the_new_password_on_an_mfa_required_pool_owes_the_setup_challenge() {
    for (case, driver) in [
        (
            "the recorded case: the client-side pair on an MfaConfiguration=ON pool",
            Driver::SelfService,
        ),
        (
            "the administrative pair on the same pool",
            Driver::Administrative,
        ),
    ] {
        let emulator = emulator();
        let fixture = fixture(&emulator, "new-password-mfa-required", "ON").await;
        let session = new_password_challenge(&emulator, case, driver, &fixture).await;
        let answered = answer_new_password(&emulator, case, driver, &fixture, &session).await;
        assert_eq!(
            answered["ChallengeName"].as_str(),
            Some(MFA_SETUP),
            "case {case:?}: a pool that requires a factor the user has not registered owes \
             {MFA_SETUP}, got {answered}"
        );
        assert!(
            answered.get("AuthenticationResult").is_none(),
            "case {case:?}: a sign-in that still owes a challenge mints no token, got {answered}"
        );
        let setup_challenge = session_of(case, &answered);

        // The chosen password IS stored by the same response: a further sign-in
        // with it reaches the same setup challenge rather than the password
        // change again.
        let (status, again) = dispatch(
            &emulator,
            driver.initiate(),
            &json!({
                "ClientId": fixture.client_id,
                "UserPoolId": fixture.user_pool_id,
                "AuthFlow": driver.auth_flow(),
                "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": CHOSEN_PASSWORD },
            }),
            driver.signed(),
        )
        .await;
        assert_eq!(
            (status, again["ChallengeName"].as_str()),
            (200, Some(MFA_SETUP)),
            "case {case:?}: the chosen password signs in and owes the same setup, \
             got {status} with {again}"
        );

        // The enrolment the setup challenge exists for, run on the session the
        // new-password response handed out, issues the tokens.
        let associated = ok_self_service(
            &emulator,
            "AssociateSoftwareToken",
            &json!({ "Session": setup_challenge }),
        )
        .await;
        let secret_code = associated["SecretCode"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the association reports a key, got {associated}"))
            .to_string();
        let association_session = session_of(case, &associated);
        let verified = ok_self_service(
            &emulator,
            "VerifySoftwareToken",
            &json!({
                "Session": association_session,
                "UserCode": one_time_password(&secret_code, current_step(SystemTime::now())),
            }),
        )
        .await;
        assert_eq!(
            verified["Status"].as_str(),
            Some("SUCCESS"),
            "case {case:?}: the presented password registers the authenticator, got {verified}"
        );
        let setup_session = session_of(case, &verified);
        let (status, completed) = dispatch(
            &emulator,
            driver.respond(),
            // "All challenges require USERNAME"
            // (`smithy_query(query="operation",operation="RespondToAuthChallenge")`).
            &driver.respond_body(
                &fixture,
                MFA_SETUP,
                &setup_session,
                json!({ "USERNAME": USERNAME }),
            ),
            driver.signed(),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the setup response must complete the sign-in, \
             got {status} with {completed}"
        );
        assert!(
            completed["AuthenticationResult"]["AccessToken"]
                .as_str()
                .is_some_and(|token| !token.is_empty()),
            "case {case:?}: the completed setup issues the tokens, got {completed}"
        );
    }
}

/// RULE (the rest of it): a pool that requires no factor from every sign-in owes
/// nothing once the new password is chosen, so the same response completes the
/// sign-in and issues the tokens.
#[tokio::test]
async fn answering_the_new_password_completes_a_sign_in_the_pool_owes_no_factor() {
    for (case, mfa_configuration, driver) in [
        (
            "a pool that offers MFA without requiring it",
            "OPTIONAL",
            Driver::SelfService,
        ),
        (
            "a pool with MFA switched off",
            "OFF",
            Driver::SelfService,
        ),
        (
            "a pool with MFA switched off, driven administratively",
            "OFF",
            Driver::Administrative,
        ),
    ] {
        let emulator = emulator();
        let fixture = fixture(&emulator, "new-password-no-factor", mfa_configuration).await;
        let session = new_password_challenge(&emulator, case, driver, &fixture).await;
        let answered = answer_new_password(&emulator, case, driver, &fixture, &session).await;
        assert_eq!(
            answered["ChallengeName"].as_str(),
            None,
            "case {case:?}: a sign-in that owes no further factor carries no challenge, \
             got {answered}"
        );
        assert!(
            answered["AuthenticationResult"]["AccessToken"]
                .as_str()
                .is_some_and(|token| !token.is_empty()),
            "case {case:?}: the answered challenge issues the tokens, got {answered}"
        );
    }
}
