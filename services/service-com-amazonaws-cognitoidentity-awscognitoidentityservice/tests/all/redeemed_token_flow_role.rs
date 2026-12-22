// SPDX-License-Identifier: CC0-1.0

//! WHICH of a pool's two roles an exchange presenting a token the pool ITSELF minted assumes.
//!
//! RULE: whether a credential exchange is an AUTHENTICATED one is decided by what
//! authenticated the identity it is made for, not by the presence of a `Logins` entry. A value
//! presented under this service's own provider name is a token the pool minted, and what
//! authenticated the identity that token names is what its own issuance recorded — nothing at
//! all for a token minted for an unauthenticated (guest) identity, whose `amr` claim names the
//! unauthenticated method alone. So redeeming a guest's own basic-flow token still vends the
//! pool's `unauthenticated` role, and a pool configured with only that role serves such an
//! exchange instead of refusing it; redeeming the token of an identity a provider
//! authenticated vends the `authenticated` role.
//!
//! Why it matters: the boundary an identity pool exists to draw is the one between a guest and
//! a signed-in user. An exchange that promoted a guest's own token would hand an anonymous
//! caller the permissions of the authenticated role, and a guest-only pool — one that
//! configures no authenticated role at all — could vend no credentials to its guests.
//!
//! The rows differ along what the rule generalises over: what authenticated the identity whose
//! token is redeemed (nothing, a public provider's login, the pool's own developer provider)
//! and which of the two roles the pool configures. The harness is `vended_role_session`'s:
//! this service and STS on ONE shared engine behind the same `MultiServiceRouter` the
//! production router builds, with the IAM roles the decision reads seeded into that engine.

use serde_json::{json, Value};

use crate::identity_pool_flow::error_code;
use crate::vended_role_session::{element, expected_session_arn, vended, Emulator};

/// The `Logins` provider name a token this service minted is presented back under.
const COGNITO_PROVIDER: &str = "cognito-identity.amazonaws.com";

/// A public login provider the fixture pool accepts, whose login is an opaque credential.
const PUBLIC_PROVIDER: &str = "graph.facebook.com";

/// The pool's own `DeveloperProviderName`, which a developer-authenticated login is keyed by.
const DEVELOPER_PROVIDER: &str = "login.example.backend";

/// The message a vend the pool has no role for is refused with
/// (`crate::state::INVALID_POOL_CONFIGURATION_MESSAGE`), spelled as a literal so the
/// wire-visible sentence is pinned here. Fixed text: it names neither the role nor the pool.
const REFUSED_VEND_MESSAGE: &str =
    "Invalid identity pool configuration. Check assigned IAM roles for this pool.";

/// A role trust policy that admits THIS pool's users, whatever authenticated them: the
/// `aud` condition that keeps another pool's users out, and no `amr` clause, so which role an
/// exchange assumes is decided by the pool's configuration alone.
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

/// What authenticated the identity whose token one row redeems.
#[derive(Clone, Copy)]
enum Authenticated {
    /// Nothing: the identity is an unauthenticated (guest) one, and its token is the one its
    /// own basic flow handed back.
    Nothing,
    /// A public provider's login.
    PublicProvider,
    /// The pool's own developer provider, through `GetOpenIdTokenForDeveloperIdentity`.
    DeveloperProvider,
}

impl Authenticated {
    /// How the case reads in an assertion message.
    fn case(self) -> &'static str {
        match self {
            Self::Nothing => "a guest identity's own token",
            Self::PublicProvider => "a public-provider login's token",
            Self::DeveloperProvider => "a developer-authenticated login's token",
        }
    }

    /// Whether an exchange redeeming such a token is an AUTHENTICATED one.
    fn authenticates(self) -> bool {
        !matches!(self, Self::Nothing)
    }
}

/// A pool that admits guests, accepts the public provider's logins and names a developer
/// provider — the shape a pool has to be in for all three rows to be minted for it.
async fn vending_pool(emulator: &Emulator, name: &str) -> String {
    let created = emulator
        .ok(
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": name,
                "AllowUnauthenticatedIdentities": true,
                "DeveloperProviderName": DEVELOPER_PROVIDER,
                "SupportedLoginProviders": {PUBLIC_PROVIDER: "0123456789"},
            }),
        )
        .await;
    created["IdentityPoolId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateIdentityPool answers an IdentityPoolId: {created}"))
        .to_string()
}

/// Mint the token of one row and answer the identity it names beside the token itself.
async fn mint(
    emulator: &Emulator,
    pool_id: &str,
    how: Authenticated,
    user: &str,
) -> (String, String) {
    let minted = match how {
        Authenticated::Nothing => {
            let identity_id = emulator.identity(pool_id, None).await;
            emulator
                .ok("GetOpenIdToken", &json!({"IdentityId": identity_id}))
                .await
        }
        Authenticated::PublicProvider => {
            let logins = json!({PUBLIC_PROVIDER: user});
            let identity_id = emulator.identity(pool_id, Some(logins.clone())).await;
            emulator
                .ok(
                    "GetOpenIdToken",
                    &json!({"IdentityId": identity_id, "Logins": logins}),
                )
                .await
        }
        Authenticated::DeveloperProvider => {
            emulator
                .ok(
                    "GetOpenIdTokenForDeveloperIdentity",
                    &json!({
                        "IdentityPoolId": pool_id,
                        "Logins": {DEVELOPER_PROVIDER: user},
                    }),
                )
                .await
        }
    };
    let case = how.case();
    (
        minted["IdentityId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a mint answers an IdentityId: {minted}"))
            .to_string(),
        minted["Token"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a mint answers a Token: {minted}"))
            .to_string(),
    )
}

/// RULE: a pool holding BOTH roles vends the `unauthenticated` one for an exchange redeeming a
/// guest's own token and the `authenticated` one for an exchange redeeming the token of an
/// identity some provider authenticated.
#[tokio::test]
async fn a_redeemed_token_assumes_the_role_of_the_flow_it_was_issued_in() {
    let emulator = Emulator::new();
    let pool_id = vending_pool(&emulator, "redeemed-role").await;
    let authenticated_role = "redeemed-role-auth";
    let unauthenticated_role = "redeemed-role-guest";
    let authenticated = emulator.seed_role(authenticated_role, Some(pool_trust_policy(&pool_id)));
    let unauthenticated =
        emulator.seed_role(unauthenticated_role, Some(pool_trust_policy(&pool_id)));
    emulator
        .ok(
            "SetIdentityPoolRoles",
            &json!({
                "IdentityPoolId": &pool_id,
                "Roles": {
                    "authenticated": &authenticated,
                    "unauthenticated": &unauthenticated,
                },
            }),
        )
        .await;

    for how in [
        Authenticated::Nothing,
        Authenticated::PublicProvider,
        Authenticated::DeveloperProvider,
    ] {
        let case = how.case();
        let (identity_id, token) = mint(&emulator, &pool_id, how, "user-of-the-row").await;
        let body = emulator
            .ok(
                "GetCredentialsForIdentity",
                &json!({
                    "IdentityId": &identity_id,
                    "Logins": {COGNITO_PROVIDER: &token},
                }),
            )
            .await;
        assert_eq!(
            body["IdentityId"].as_str(),
            Some(identity_id.as_str()),
            "case {case:?}: the exchange answers the identity the token names, got {body}"
        );
        let (access_key_id, _) = vended(&body);
        let (status, reported) = emulator.caller_identity(access_key_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCallerIdentity under the vended credential expected 200, got \
             {status} with {reported}"
        );
        let expected = if how.authenticates() {
            authenticated_role
        } else {
            unauthenticated_role
        };
        let arn = element(&reported, "Arn");
        assert_eq!(
            arn,
            expected_session_arn(expected),
            "case {case:?}: expected a session of {expected}, got {arn}"
        );
    }
}

/// RULE, the pool that configures ONE of the two roles: a guest-only pool serves the exchange
/// of a guest's own token and refuses the exchange of an authenticated identity's token, and a
/// pool with only the authenticated role does the opposite — each refusal being the modelled
/// `InvalidIdentityPoolConfigurationException` for the role the pool does not hold.
#[tokio::test]
async fn a_pool_holding_one_role_serves_only_the_flow_that_role_is_for() {
    let emulator = Emulator::new();

    // (the role type the pool configures, the flow it serves)
    for (role_type, serves_authenticated) in [("unauthenticated", false), ("authenticated", true)] {
        let pool_id = vending_pool(&emulator, &format!("only-{role_type}")).await;
        let role_name = format!("only-{role_type}-role");
        let role_arn = emulator.seed_role(&role_name, Some(pool_trust_policy(&pool_id)));
        emulator
            .ok(
                "SetIdentityPoolRoles",
                &json!({
                    "IdentityPoolId": &pool_id,
                    "Roles": {role_type: &role_arn},
                }),
            )
            .await;

        for how in [
            Authenticated::Nothing,
            Authenticated::PublicProvider,
            Authenticated::DeveloperProvider,
        ] {
            let case = format!("{} against a pool holding only {role_type:?}", how.case());
            let (identity_id, token) = mint(&emulator, &pool_id, how, "user-of-the-row").await;
            let (status, body) = emulator
                .call(
                    "GetCredentialsForIdentity",
                    &json!({
                        "IdentityId": &identity_id,
                        "Logins": {COGNITO_PROVIDER: &token},
                    }),
                )
                .await;
            if how.authenticates() == serves_authenticated {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the pool holds the role this flow assumes, so the vend must \
                     be served, got {status} with {body}"
                );
                let (access_key_id, _) = vended(&body);
                let (status, reported) = emulator.caller_identity(access_key_id).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: GetCallerIdentity under the vended credential expected 200, \
                     got {status} with {reported}"
                );
                let arn = element(&reported, "Arn");
                assert_eq!(
                    arn,
                    expected_session_arn(&role_name),
                    "case {case:?}: expected a session of {role_name}, got {arn}"
                );
            } else {
                assert_eq!(
                    status, 400,
                    "case {case:?}: the pool holds no role for this flow, got {status} with \
                     {body}"
                );
                let code = error_code(&body);
                assert!(
                    code.ends_with("InvalidIdentityPoolConfigurationException"),
                    "case {case:?}: expected the pool-configuration refusal, got {code:?} with \
                     {body}"
                );
                assert_eq!(
                    body["message"].as_str(),
                    Some(REFUSED_VEND_MESSAGE),
                    "case {case:?}: expected the refusal to be worded {REFUSED_VEND_MESSAGE:?}, \
                     got {body}"
                );
                assert_eq!(
                    body.get("Credentials"),
                    None,
                    "case {case:?}: a refused vend carries no Credentials, got {body}"
                );
            }
        }
    }
}
