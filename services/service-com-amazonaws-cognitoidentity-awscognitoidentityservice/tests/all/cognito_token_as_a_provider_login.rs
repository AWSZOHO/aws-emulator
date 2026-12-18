// SPDX-License-Identifier: CC0-1.0

//! What a `Logins` entry carrying a token AMAZON COGNITO ITSELF issued buys at the calls that
//! read `Logins` as the logins of a PROVIDER's user.
//!
//! RULE: a token this service mints names an IDENTITY of the pool that minted it — it is the
//! credential the basic (classic) flow hands back, and the one surface that reads it is the
//! credential exchange: "if the token is for cognito-identity.amazonaws.com, it will be passed
//! through to Security Token Service with the appropriate role for the token"
//! (`smithy_query(query="doc",shape="GetCredentialsForIdentityInput",member="Logins")`), the
//! only `Logins` documentation of this service that names it at all. It is therefore no login
//! of a user some identity provider authenticated, which is the only thing a call that
//! RESOLVES OR MINTS an identity's own OpenID token from the map could read: `GetId`
//! "generates (or retrieves)" an identity from the logins presented, over "the available
//! provider names for `Logins` […] Facebook […] Amazon Cognito user pool […] Google […] Amazon
//! […] Twitter […] Digits" (`smithy_query(query="doc",shape="GetIdInput",member="Logins")`),
//! and `GetOpenIdToken` mints the token of an identity over the access token or `id_token` a
//! provider's authflow returned
//! (`smithy_query(query="doc",shape="GetOpenIdTokenInput",member="Logins")`). Both refuse such
//! an entry for what it is — HTTP 400 `NotAuthorizedException` with the fixed sentence `Invalid
//! login token. Can't pass in a Cognito token.`, the one sentence this service states for a
//! Cognito token presented where a provider's credential belongs — and nothing is minted,
//! linked or vended.
//!
//! The rows differ along what the rule generalises over: WHICH operation reads the map, which
//! identity the token was minted for (the caller's own, another identity of the same pool, a
//! developer-authenticated one, a guest), whether the map carries a provider's login beside
//! it, and whether the request names an identity at all. The contrast that makes each refusal
//! about the VALUE rather than about the call is the same token redeemed by
//! `GetCredentialsForIdentity`, which vends for it.
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same
//! `MultiServiceRouter` the production router builds.

use serde_json::{json, Map, Value};

use crate::identity_pool_flow::{cognito_trust_policy, error_code, seeded_role_arn, Emulator};

/// The status every refusal of this service travels with.
const REFUSED_STATUS: u16 = 400;

/// The wire code every refusal below carries.
const NOT_AUTHORIZED: &str = "NotAuthorizedException";

/// AWS's fixed sentence for a value Amazon Cognito itself issued, presented where a provider's
/// login belongs, spelled as a literal so the wire-visible text is pinned by the test rather
/// than read back out of the crate. It has no variable part.
const COGNITO_TOKEN_MESSAGE: &str = "Invalid login token. Can't pass in a Cognito token.";

/// This service's own `Logins` provider name.
const COGNITO_IDENTITY_PROVIDER: &str = "cognito-identity.amazonaws.com";

/// The public provider the fixture pool declares, whose login is an opaque access token.
const PUBLIC_PROVIDER: &str = "graph.facebook.com";

/// The pool's own developer "domain".
const DEVELOPER_PROVIDER: &str = "login.example.backend";

/// A pool that declares one public provider and a developer provider of its own, admits
/// unauthenticated identities, and has both roles configured and seeded — so a refused row is
/// known to have been refused for the login it presented rather than for a pool that could
/// serve nothing anyway.
async fn vending_pool(emulator: &Emulator, name: &str) -> String {
    let created = emulator
        .ok(
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": name,
                "AllowUnauthenticatedIdentities": true,
                "DeveloperProviderName": DEVELOPER_PROVIDER,
                "SupportedLoginProviders": { PUBLIC_PROVIDER: "0123456789" },
            }),
        )
        .await;
    let pool_id = created["IdentityPoolId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateIdentityPool answers an IdentityPoolId: {created}"))
        .to_string();
    let authenticated =
        emulator.seed_role(&seeded_role_arn(name, "auth"), cognito_trust_policy(&pool_id));
    let unauthenticated = emulator.seed_role(
        &seeded_role_arn(name, "unauth"),
        cognito_trust_policy(&pool_id),
    );
    emulator
        .ok(
            "SetIdentityPoolRoles",
            &json!({
                "IdentityPoolId": &pool_id,
                "Roles": {
                    "authenticated": authenticated,
                    "unauthenticated": unauthenticated,
                },
            }),
        )
        .await;
    pool_id
}

/// Register `identifier` as a developer user of `pool_id`: the identity it names and the
/// OpenID token the mint handed back.
async fn developer_identity(
    emulator: &Emulator,
    pool_id: &str,
    identifier: &str,
) -> (String, String) {
    let minted = emulator
        .ok(
            "GetOpenIdTokenForDeveloperIdentity",
            &json!({
                "IdentityPoolId": pool_id,
                "Logins": { DEVELOPER_PROVIDER: identifier },
            }),
        )
        .await;
    answered_identity_and_token(&minted)
}

/// A guest identity of `pool_id` and the token the basic flow's own mint hands back for it.
async fn guest_identity(emulator: &Emulator, pool_id: &str) -> (String, String) {
    let identity_id = emulator.identity(pool_id, None).await;
    let minted = emulator
        .ok("GetOpenIdToken", &json!({ "IdentityId": &identity_id }))
        .await;
    answered_identity_and_token(&minted)
}

/// The `IdentityId` and `Token` a served mint answers.
fn answered_identity_and_token(answered: &Value) -> (String, String) {
    let identity_id = answered["IdentityId"]
        .as_str()
        .unwrap_or_else(|| panic!("a served mint answers an IdentityId: {answered}"))
        .to_string();
    let token = answered["Token"]
        .as_str()
        .unwrap_or_else(|| panic!("a served mint answers a Token: {answered}"))
        .to_string();
    (identity_id, token)
}

/// The `message` a refusal carries.
fn error_message(case: &str, body: &Value) -> String {
    body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a refusal carries a message: {body}"))
        .to_string()
}

/// Assert that the call was refused for carrying a Cognito token, and handed back nothing.
fn assert_refused_as_a_cognito_token(case: &str, status: u16, body: &Value) {
    assert_eq!(
        (status, error_code(body).as_str()),
        (REFUSED_STATUS, NOT_AUTHORIZED),
        "case {case:?}: expected ({REFUSED_STATUS}, {NOT_AUTHORIZED}), got ({status}, {body})"
    );
    assert_eq!(
        error_message(case, body),
        COGNITO_TOKEN_MESSAGE,
        "case {case:?}: expected the Cognito-token sentence, got {body}"
    );
    assert!(
        body.get("Token").is_none() && body.get("IdentityId").is_none(),
        "case {case:?}: a refused call hands back no identity and no token, got {body}"
    );
}

/// RULE: `GetId` and `GetOpenIdToken` refuse a `Logins` entry carrying a token this service
/// issued, whichever identity that token was minted for and whatever else the map carries.
#[tokio::test]
async fn a_cognito_token_is_no_provider_login_at_the_calls_that_read_one() {
    let emulator = Emulator::new();
    let pool_id = vending_pool(&emulator, "cognito-token-as-a-login").await;

    // The tokens the rows present: one minted for a developer-authenticated identity, one for
    // a guest identity of the same pool, and one for an identity a public provider's login
    // reaches.
    let (developer_id, developer_token) =
        developer_identity(&emulator, &pool_id, "the-backend-user").await;
    let (guest_id, guest_token) = guest_identity(&emulator, &pool_id).await;
    let public_login = "the-public-providers-access-token";
    let public_id = emulator
        .identity(&pool_id, Some(json!({ PUBLIC_PROVIDER: public_login })))
        .await;
    let (_, public_token) = answered_identity_and_token(
        &emulator
            .ok(
                "GetOpenIdToken",
                &json!({
                    "IdentityId": &public_id,
                    "Logins": { PUBLIC_PROVIDER: public_login },
                }),
            )
            .await,
    );

    // (case, the operation, the identity the request names (none for `GetId`), the `Logins`
    // the row presents)
    type Row<'a> = (String, &'a str, Option<&'a str>, Vec<(&'a str, &'a str)>);
    let rows: Vec<Row<'_>> = vec![
        (
            "GetId, a developer identity's own token".to_string(),
            "GetId",
            None,
            vec![(COGNITO_IDENTITY_PROVIDER, developer_token.as_str())],
        ),
        (
            "GetId, a guest identity's token".to_string(),
            "GetId",
            None,
            vec![(COGNITO_IDENTITY_PROVIDER, guest_token.as_str())],
        ),
        (
            "GetId, a token beside a declared provider's own login".to_string(),
            "GetId",
            None,
            vec![
                (COGNITO_IDENTITY_PROVIDER, public_token.as_str()),
                (PUBLIC_PROVIDER, public_login),
            ],
        ),
        (
            "GetOpenIdToken, the developer identity's own token".to_string(),
            "GetOpenIdToken",
            Some(developer_id.as_str()),
            vec![(COGNITO_IDENTITY_PROVIDER, developer_token.as_str())],
        ),
        (
            "GetOpenIdToken, the guest identity's own token".to_string(),
            "GetOpenIdToken",
            Some(guest_id.as_str()),
            vec![(COGNITO_IDENTITY_PROVIDER, guest_token.as_str())],
        ),
        (
            "GetOpenIdToken, a token minted for another identity".to_string(),
            "GetOpenIdToken",
            Some(public_id.as_str()),
            vec![(COGNITO_IDENTITY_PROVIDER, guest_token.as_str())],
        ),
        (
            "GetOpenIdToken, a token beside the identity's own provider login".to_string(),
            "GetOpenIdToken",
            Some(public_id.as_str()),
            vec![
                (COGNITO_IDENTITY_PROVIDER, public_token.as_str()),
                (PUBLIC_PROVIDER, public_login),
            ],
        ),
    ];

    for (case, operation, identity_id, logins) in rows {
        let mut request = Map::new();
        match identity_id {
            Some(identity_id) => {
                request.insert("IdentityId".to_string(), json!(identity_id));
            }
            None => {
                request.insert("IdentityPoolId".to_string(), json!(&pool_id));
            }
        }
        let presented: Map<String, Value> = logins
            .iter()
            .map(|(provider, login)| ((*provider).to_string(), json!(login)))
            .collect();
        request.insert("Logins".to_string(), Value::Object(presented));
        let (status, body) = emulator.call(operation, &Value::Object(request)).await;
        assert_refused_as_a_cognito_token(&case, status, &body);
    }

    // The identities the refusals named are left exactly as they were: the refused calls
    // linked this service's own provider name to none of them.
    for (case, identity_id, owed) in [
        ("the developer identity", &developer_id, vec![DEVELOPER_PROVIDER.to_string()]),
        ("the guest identity", &guest_id, Vec::new()),
        ("the public provider's identity", &public_id, vec![PUBLIC_PROVIDER.to_string()]),
    ] {
        let described = emulator
            .ok("DescribeIdentity", &json!({ "IdentityId": identity_id }))
            .await;
        let linked: Vec<String> = described["Logins"]
            .as_array()
            .map(|logins| {
                logins
                    .iter()
                    .map(|login| login.as_str().unwrap_or_default().to_string())
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            linked, owed,
            "case {case:?}: a refused call links nothing, got {described}"
        );
    }
}

/// RULE, the other side: the SAME token at the call that DOES read it — the credential
/// exchange, "passed through to Security Token Service with the appropriate role for the
/// token" — is served, which is what makes every row above a refusal of the CALL that cannot
/// read such a token rather than of the token, the identity or the pool.
#[tokio::test]
async fn the_same_token_is_redeemed_by_the_credential_exchange() {
    let emulator = Emulator::new();
    let pool_id = vending_pool(&emulator, "cognito-token-redeemed").await;

    // One row per identity a token below was minted for: a developer-authenticated user's and
    // a guest's.
    let (developer_id, developer_token) =
        developer_identity(&emulator, &pool_id, "the-backend-user").await;
    let (guest_id, guest_token) = guest_identity(&emulator, &pool_id).await;

    for (case, identity_id, token) in [
        ("a developer identity's own token", &developer_id, &developer_token),
        ("a guest identity's own token", &guest_id, &guest_token),
    ] {
        let vended = emulator
            .ok(
                "GetCredentialsForIdentity",
                &json!({
                    "IdentityId": identity_id,
                    "Logins": { COGNITO_IDENTITY_PROVIDER: token },
                }),
            )
            .await;
        assert_eq!(
            vended["IdentityId"],
            json!(identity_id),
            "case {case:?}: the exchange vends for the identity the token names, got {vended}"
        );
        assert!(
            vended["Credentials"]["AccessKeyId"].is_string(),
            "case {case:?}: the exchange vends a credential, got {vended}"
        );
    }
}
