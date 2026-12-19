// SPDX-License-Identifier: CC0-1.0

//! A token this service already MINTED, redeemed after the resources its claims name are
//! gone.
//!
//! RULE: an OpenID Connect token is a bearer of the claims it carries, and the exchange that
//! redeems it (`sts:AssumeRoleWithWebIdentity`) validates it on its own evidence and its own
//! expiry — not by looking the resources its claims name up at that instant. So deleting the
//! identity pool the token was issued for, or the identity it names, stops this service
//! minting anything NEW for them and revokes nothing already in a client's hands: the token
//! keeps being exchanged for credentials of the role whose trust policy admits it, until the
//! instant the issuance itself states.
//!
//! What the exchange still refuses is a value no live issuance of this issuer vended: the
//! acceptance is the issuance, not a blanket one, so a copy of a minted token altered after
//! the vend is refused `InvalidIdentityToken` as before — `vended_token_tamper_refusal` is
//! the table for that class, and the row below is one case of it taken after the delete.
//!
//! The rows differ along what the rule generalises over: WHICH lifecycle call follows the
//! mint (the pool deleted, the identity the token names deleted, both, and a control where
//! nothing happens) and HOW the identity was authenticated (a guest identity's token, a
//! developer-authenticated identity's). The harness is `vended_role_session`'s — this service
//! and the token service on ONE shared engine behind the same `MultiServiceRouter` the
//! production router builds — and the exchange is `redeemed_token_methods`', each reused
//! rather than written again.

use serde_json::json;

use crate::redeemed_token_methods::assume_role_with_web_identity;
use crate::vended_role_session::{element, trust_policy, Emulator};

/// The Cognito Identity principal: the provider identifier an exchange of a token this
/// service minted reports.
const COGNITO_PROVIDER: &str = "cognito-identity.amazonaws.com";

/// The `RoleSessionName` the client asks for, which in the classic flow it chooses itself.
const SESSION_NAME: &str = "outlives";

/// The pool's `DeveloperProviderName`, which the developer-authenticated rows mint under.
const DEVELOPER_PROVIDER: &str = "my.dev_provider-1";

/// How many times a row redeems its token after the lifecycle call. More than one: redeeming
/// an issuance is not consuming it, so every exchange must answer the same.
const REDEMPTIONS_AFTER: usize = 3;

/// The error a token no live issuance vended is refused with
/// (`InvalidIdentityTokenException`'s `awsQueryError`).
const INVALID_IDENTITY_TOKEN: &str = "InvalidIdentityToken";
const REFUSED_STATUS: u16 = 400;

/// Which call of the pool's or the identity's own lifecycle follows the mint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lifecycle {
    /// `DeleteIdentityPool` on the pool the token was issued for.
    PoolDeleted,
    /// `DeleteIdentities` naming the identity the token speaks for.
    IdentityDeleted,
    /// Both, the identity first.
    IdentityThenPoolDeleted,
    /// Nothing at all: the control row.
    Nothing,
}

/// How the identity of a row was authenticated, and so which operation minted its token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Login {
    /// A guest identity: `GetId` then `GetOpenIdToken`, no login presented.
    Guest,
    /// A developer-authenticated identity: `GetOpenIdTokenForDeveloperIdentity`.
    Developer,
}

/// Create the row's pool, carrying a developer provider for the rows that mint under one.
async fn pool_for(emulator: &Emulator, name: &str, login: Login) -> String {
    let mut request = json!({
        "IdentityPoolName": name,
        "AllowUnauthenticatedIdentities": true,
    });
    if login == Login::Developer {
        request["DeveloperProviderName"] = json!(DEVELOPER_PROVIDER);
    }
    let created = emulator.ok("CreateIdentityPool", &request).await;
    created["IdentityPoolId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateIdentityPool answers an IdentityPoolId: {created}"))
        .to_string()
}

/// Mint the row's token and answer the identity it names beside the token itself.
async fn mint(emulator: &Emulator, case: &str, pool_id: &str, login: Login) -> (String, String) {
    let answered = match login {
        Login::Guest => {
            let identity_id = emulator.identity(pool_id, None).await;
            emulator
                .ok("GetOpenIdToken", &json!({"IdentityId": identity_id}))
                .await
        }
        Login::Developer => {
            emulator
                .ok(
                    "GetOpenIdTokenForDeveloperIdentity",
                    &json!({
                        "IdentityPoolId": pool_id,
                        "Logins": {DEVELOPER_PROVIDER: "the-developer-user"},
                    }),
                )
                .await
        }
    };
    let identity_id = answered["IdentityId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a mint answers an IdentityId: {answered}"))
        .to_string();
    let token = answered["Token"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a mint answers a Token: {answered}"))
        .to_string();
    (identity_id, token)
}

/// Make the row's lifecycle call(s), each as a client makes it.
async fn make_lifecycle_call(
    emulator: &Emulator,
    lifecycle: Lifecycle,
    pool_id: &str,
    identity_id: &str,
) {
    if matches!(
        lifecycle,
        Lifecycle::IdentityDeleted | Lifecycle::IdentityThenPoolDeleted
    ) {
        emulator
            .ok(
                "DeleteIdentities",
                &json!({"IdentityIdsToDelete": [identity_id]}),
            )
            .await;
    }
    if matches!(
        lifecycle,
        Lifecycle::PoolDeleted | Lifecycle::IdentityThenPoolDeleted
    ) {
        emulator
            .ok("DeleteIdentityPool", &json!({"IdentityPoolId": pool_id}))
            .await;
    }
}

/// Exchange `token` and assert it is federated as a session of `role_name`, reporting the
/// three facts the token itself carries.
async fn assert_federated(
    emulator: &Emulator,
    case: &str,
    role_arn: &str,
    role_name: &str,
    token: &str,
    pool_id: &str,
    identity_id: &str,
) {
    let (status, body) = assume_role_with_web_identity(emulator, role_arn, SESSION_NAME, token).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the exchange served, got {status} with {body}"
    );
    for (name, expected) in [
        ("Provider", COGNITO_PROVIDER.to_string()),
        ("Audience", pool_id.to_string()),
        ("SubjectFromWebIdentityToken", identity_id.to_string()),
        (
            "Arn",
            format!(
                "arn:aws:sts::{}:assumed-role/{role_name}/{SESSION_NAME}",
                engine::emulator_account_id()
            ),
        ),
    ] {
        let reported = element(&body, name);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {name} {expected:?}, got {reported:?}"
        );
    }
    assert!(
        !element(&body, "AccessKeyId").is_empty(),
        "case {case:?}: a served exchange vends a credential, got {body}"
    );
}

/// RULE: a token minted before the pool or the identity it names was deleted is still
/// exchanged for credentials of the role that admits it, and answers the same facts every
/// time it is presented.
#[tokio::test]
async fn a_minted_token_outlives_the_pool_and_the_identity_it_names() {
    let emulator = Emulator::new();

    // (case, the lifecycle call that follows the mint, how the identity was authenticated)
    let rows: Vec<(&str, Lifecycle, Login)> = vec![
        (
            "a guest identity's token, the pool deleted",
            Lifecycle::PoolDeleted,
            Login::Guest,
        ),
        (
            "a developer identity's token, the pool deleted",
            Lifecycle::PoolDeleted,
            Login::Developer,
        ),
        (
            "a guest identity's token, that identity deleted",
            Lifecycle::IdentityDeleted,
            Login::Guest,
        ),
        (
            "a guest identity's token, the identity and then the pool deleted",
            Lifecycle::IdentityThenPoolDeleted,
            Login::Guest,
        ),
        (
            "a developer identity's token, nothing deleted",
            Lifecycle::Nothing,
            Login::Developer,
        ),
    ];

    for (index, (case, lifecycle, login)) in rows.into_iter().enumerate() {
        let pool_id = pool_for(&emulator, &format!("outlives-{index}"), login).await;
        let role_name = format!("outlives-role-{index}");
        let role_arn = emulator.seed_role(&role_name, Some(trust_policy(&pool_id)));
        let (identity_id, token) = mint(&emulator, case, &pool_id, login).await;

        // The control, before the lifecycle call: the token is exchanged for a session of
        // the role. Everything the row asserts afterwards is about THAT token.
        assert_federated(
            &emulator,
            &format!("{case}, before the lifecycle call"),
            &role_arn,
            &role_name,
            &token,
            &pool_id,
            &identity_id,
        )
        .await;

        make_lifecycle_call(&emulator, lifecycle, &pool_id, &identity_id).await;

        for redemption in 1..=REDEMPTIONS_AFTER {
            assert_federated(
                &emulator,
                &format!("{case}, redemption {redemption} of {REDEMPTIONS_AFTER}"),
                &role_arn,
                &role_name,
                &token,
                &pool_id,
                &identity_id,
            )
            .await;
        }

        // The contrast: what is accepted is the ISSUANCE, so a value no issuance of this
        // issuer vended is refused exactly as it was before the delete.
        let forged = format!("{token}x");
        let (status, body) =
            assume_role_with_web_identity(&emulator, &role_arn, SESSION_NAME, &forged).await;
        assert_eq!(
            status, REFUSED_STATUS,
            "case {case:?}: a token no issuance vended must still be refused, got {status} \
             with {body}"
        );
        assert_eq!(
            element(&body, "Code"),
            INVALID_IDENTITY_TOKEN,
            "case {case:?}: expected the code {INVALID_IDENTITY_TOKEN}, got {body}"
        );
    }
}

/// RULE, the other half: what the pool's delete stops is a further MINT. A pool this service
/// no longer holds issues nothing new for its identities, while the token issued before it
/// went keeps being exchanged.
#[tokio::test]
async fn a_deleted_pool_mints_nothing_new_while_its_last_token_still_assumes() {
    let emulator = Emulator::new();
    let pool_id = pool_for(&emulator, "outlives-mints-nothing", Login::Guest).await;
    let role_name = "outlives-mints-nothing-role";
    let role_arn = emulator.seed_role(role_name, Some(trust_policy(&pool_id)));
    let (identity_id, token) = mint(&emulator, "the last token", &pool_id, Login::Guest).await;

    emulator
        .ok("DeleteIdentityPool", &json!({"IdentityPoolId": &pool_id}))
        .await;

    // A further mint for one of the pool's identities has no pool to issue against.
    let absent = format!("IdentityPool '{pool_id}' not found.");
    for (operation, request) in [
        ("GetOpenIdToken", json!({"IdentityId": &identity_id})),
        (
            "GetId",
            json!({"IdentityPoolId": &pool_id}),
        ),
    ] {
        let (status, refused) = emulator.call(operation, &request).await;
        assert!(
            status >= 400,
            "case {operation:?} on the deleted pool: expected a refusal, got {status} with \
             {refused}"
        );
        let code = refused["__type"].as_str().unwrap_or_default();
        assert!(
            code.ends_with("ResourceNotFoundException"),
            "case {operation:?} on the deleted pool: expected the missing-pool refusal, got \
             {code:?} with {refused}"
        );
        assert_eq!(
            refused["message"].as_str(),
            Some(absent.as_str()),
            "case {operation:?} on the deleted pool: expected the message {absent:?}, got \
             {refused}"
        );
    }

    // And the token minted before the delete is exchanged as it was.
    assert_federated(
        &emulator,
        "the last token, after the pool went",
        &role_arn,
        role_name,
        &token,
        &pool_id,
        &identity_id,
    )
    .await;
}
