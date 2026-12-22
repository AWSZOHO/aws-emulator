// SPDX-License-Identifier: CC0-1.0

//! WHICH identity a call presenting a login that ANOTHER identity already holds is answered
//! for.
//!
//! RULE: a login the pool has indexed names the identity it was indexed against, so an
//! identity named beside it that holds no login of its own — a guest, the identity a client is
//! given before its user signs in — is a second record of that one account: the call joins the
//! guest into the identity that holds the login and is answered for THAT identity. "Note that
//! the IdentityId returned may not match the one passed on input"
//! (`GetOpenIdTokenResponse$IdentityId`, this service's model). A guest named with a login the
//! pool has indexed against NOBODY is answered for itself, that login becoming one of its own.
//!
//! Why it matters: a client that signs a user in on a device that already had a guest identity
//! would otherwise end up with two identities for one user — the guest never gaining the
//! user's authenticated role, and everything stored under the user's own identity unreachable
//! from it.
//!
//! The rows differ along what the rule generalises over: which operation is handed the login
//! (`GetOpenIdToken`, `GetCredentialsForIdentity`), which provider the held login is of, and
//! whether the login presented with the guest is one the pool has already indexed. The
//! harness is `vended_role_session`'s: this service and STS on ONE shared engine behind the
//! same `MultiServiceRouter` the production router builds.

use serde_json::{json, Value};

use crate::vended_role_session::{element, expected_session_arn, vended, Emulator};

/// The Cognito Identity principal a role's trust policy names to admit an identity pool's
/// users.
const COGNITO_PROVIDER: &str = "cognito-identity.amazonaws.com";

/// The public login providers the fixture pool accepts, each of whose logins is an opaque
/// credential of that provider's own ("when using `graph.facebook.com` and `www.amazon.com`,
/// supply the `access_token` returned from the provider's authflow",
/// `GetOpenIdTokenInput$Logins`).
const PUBLIC_PROVIDERS: [&str; 2] = ["graph.facebook.com", "www.amazon.com"];

/// A role trust policy that admits this pool's users whatever authenticated them.
fn pool_trust_policy(audience: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Federated": COGNITO_PROVIDER},
            "Action": "sts:AssumeRoleWithWebIdentity",
            "Condition": {
                "StringEquals": {format!("{COGNITO_PROVIDER}:aud"): audience},
            },
        }],
    })
}

/// A pool that admits guests and accepts both public providers' logins, with one role for
/// every flow seeded into the IAM store of the same engine and configured on it. Answers its
/// `IdentityPoolId` beside the name of that role.
async fn vending_pool(emulator: &Emulator, name: &str) -> (String, String) {
    let created = emulator
        .ok(
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": name,
                "AllowUnauthenticatedIdentities": true,
                "SupportedLoginProviders": {
                    PUBLIC_PROVIDERS[0]: "0123456789",
                    PUBLIC_PROVIDERS[1]: "amzn1.application.0123456789",
                },
            }),
        )
        .await;
    let pool_id = created["IdentityPoolId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateIdentityPool answers an IdentityPoolId: {created}"))
        .to_string();
    let role_name = format!("{name}-role");
    let role_arn = emulator.seed_role(&role_name, Some(pool_trust_policy(&pool_id)));
    emulator
        .ok(
            "SetIdentityPoolRoles",
            &json!({
                "IdentityPoolId": &pool_id,
                "Roles": {"authenticated": &role_arn, "unauthenticated": &role_arn},
            }),
        )
        .await;
    (pool_id, role_name)
}

/// Which operation a row hands the login to.
#[derive(Clone, Copy)]
enum Presented {
    /// The basic flow's mint, which answers the identity beside a token for it.
    OpenIdToken,
    /// The enhanced flow's exchange, which answers the identity beside a session of it.
    Credentials,
}

impl Presented {
    /// The operation's own name on the wire.
    fn operation(self) -> &'static str {
        match self {
            Self::OpenIdToken => "GetOpenIdToken",
            Self::Credentials => "GetCredentialsForIdentity",
        }
    }
}

/// RULE: the guest named beside a login another identity already holds is joined into that
/// identity, and the call answers the identity holding the login.
#[tokio::test]
async fn a_login_its_owner_holds_answers_for_that_owner() {
    let emulator = Emulator::new();
    let (pool_id, role_name) = vending_pool(&emulator, "absorbed-guest").await;

    for provider in PUBLIC_PROVIDERS {
        for presented in [Presented::OpenIdToken, Presented::Credentials] {
            let operation = presented.operation();
            let case = format!("{provider} presented to {operation} with a guest identity");
            // The identity that HOLDS the login: the one a `GetId` presenting it minted.
            let login = format!("{provider}-user-for-{operation}");
            let logins = json!({provider: &login});
            let owner = emulator.identity(&pool_id, Some(logins.clone())).await;
            // The guest the client had before its user signed in: an identity of the same pool
            // that no login has ever reached.
            let guest = emulator.identity(&pool_id, None).await;
            assert_ne!(
                guest, owner,
                "case {case:?}: the fixture's guest is an identity of its own"
            );

            let answered = emulator
                .ok(
                    operation,
                    &json!({"IdentityId": &guest, "Logins": logins.clone()}),
                )
                .await;
            assert_eq!(
                answered["IdentityId"].as_str(),
                Some(owner.as_str()),
                "case {case:?}: expected the identity holding the login, {owner}, got {answered}"
            );

            // What the call left behind: the login still resolves the owner, and the token or
            // the session it answered stands for the owner too.
            let resolved = emulator.identity(&pool_id, Some(logins.clone())).await;
            assert_eq!(
                resolved, owner,
                "case {case:?}: expected the login to keep resolving {owner}, got {resolved}"
            );
            match presented {
                Presented::OpenIdToken => {
                    let token = answered["Token"].as_str().unwrap_or_else(|| {
                        panic!("case {case:?}: the mint answers a Token: {answered}")
                    });
                    let (_, claims) =
                        crate::developer_identity_tokens::jws_header_and_claims(&case, token);
                    assert_eq!(
                        claims["sub"],
                        json!(&owner),
                        "case {case:?}: expected the token to name {owner} as its subject, got \
                         {claims}"
                    );
                }
                Presented::Credentials => {
                    let (access_key_id, _) = vended(&answered);
                    let (status, reported) = emulator.caller_identity(access_key_id).await;
                    assert_eq!(
                        status, 200,
                        "case {case:?}: GetCallerIdentity under the vended credential expected \
                         200, got {status} with {reported}"
                    );
                    let arn = element(&reported, "Arn");
                    assert_eq!(
                        arn,
                        expected_session_arn(&role_name),
                        "case {case:?}: expected a session of {role_name}, got {arn}"
                    );
                }
            }
        }
    }
}

/// RULE, the other side of it: a guest named beside a login the pool has indexed against
/// NOBODY is answered for itself — nothing is joined, and that login becomes one of the
/// guest's own.
#[tokio::test]
async fn a_login_no_identity_holds_answers_for_the_identity_named() {
    let emulator = Emulator::new();
    let (pool_id, _) = vending_pool(&emulator, "newcomer-login").await;

    for provider in PUBLIC_PROVIDERS {
        for presented in [Presented::OpenIdToken, Presented::Credentials] {
            let operation = presented.operation();
            let case = format!("{provider} presented to {operation} as a newcomer");
            let guest = emulator.identity(&pool_id, None).await;
            let logins = json!({provider: format!("{provider}-newcomer-for-{operation}")});
            let answered = emulator
                .ok(
                    operation,
                    &json!({"IdentityId": &guest, "Logins": logins.clone()}),
                )
                .await;
            assert_eq!(
                answered["IdentityId"].as_str(),
                Some(guest.as_str()),
                "case {case:?}: expected the identity named, {guest}, got {answered}"
            );
            // The implicit link the call made: the newcomer login resolves that identity from
            // here on.
            let resolved = emulator.identity(&pool_id, Some(logins)).await;
            assert_eq!(
                resolved, guest,
                "case {case:?}: expected the linked login to resolve {guest}, got {resolved}"
            );
        }
    }
}
