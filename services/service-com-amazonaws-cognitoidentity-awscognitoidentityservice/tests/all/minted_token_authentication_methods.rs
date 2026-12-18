// SPDX-License-Identifier: CC0-1.0

//! The AUTHENTICATION METHODS a minted OpenID Connect token names, and what a role trust
//! policy written over them decides.
//!
//! RULE: the `amr` claim of a token this service mints names, in order, the literal
//! `authenticated` and then, for each login the call presented, the PROVIDER's own name
//! followed by that name joined to the USER that provider authenticated — the user identifier
//! a provider's login carries, as `<provider>:CognitoSignIn:<user>`, and for the account's own
//! back end the developer user identifier it registered, as
//! `<developerProviderName>:<identityPoolId>:<developerUserIdentifier>`. A call that presented
//! no login at all is the unauthenticated exchange and names `unauthenticated` alone. Nothing
//! else is among them: this service's own principal is not a method that authenticated
//! anybody, and the same list is what the `cognito-identity.amazonaws.com:amr` condition key
//! publishes to the trust policy of the role an exchange assumes — so a policy written with
//! IAM's set qualifiers over that key, the documented way to pin a role to one provider or to
//! one signed-in user, decides a vend exactly as it reads the token the caller holds.
//!
//! The rows differ along what the rule generalises over: how many logins the exchange
//! presented and what KIND each is — the opaque access token a public provider issues, whose
//! user identifier is the value itself; the `id_token` of an Amazon Cognito user pool, whose
//! user is the subject that token names; and the developer user identifier the account's own
//! back end authenticated — and whether any login was presented at all.
//!
//! The harness is `identity_pool_flow`'s: one shared engine behind the same
//! `MultiServiceRouter` the production router builds.

use serde_json::{json, Map, Value};

use crate::developer_identity_tokens::jws_header_and_claims;
use crate::identity_pool_flow::{cognito_trust_policy, error_code, seeded_role_arn, Emulator};
use crate::mapped_role_resolution::identity_token;

/// The public provider the fixture pool declares, whose login is an opaque access token.
const PUBLIC_PROVIDER: &str = "graph.facebook.com";

/// A second public provider it declares, so a row can present two logins at once.
const SECOND_PUBLIC_PROVIDER: &str = "accounts.google.com";

/// The Amazon Cognito user pool it declares, whose login is that pool's identity token.
const USER_POOL_PROVIDER: &str = "cognito-idp.us-east-1.amazonaws.com/us-east-1_amrpool1";

/// The pool's own developer "domain".
const DEVELOPER_PROVIDER: &str = "login.example.backend";

/// The method an exchange that presented at least one login is performed under.
const AUTHENTICATED: &str = "authenticated";

/// The method an exchange that presented none is performed under.
const UNAUTHENTICATED: &str = "unauthenticated";

/// The Cognito Identity service principal, which is NOT a method that authenticated anybody.
const COGNITO_PRINCIPAL: &str = "cognito-identity.amazonaws.com";

/// The condition key an identity pool's exchange publishes its authentication methods under.
const AMR_CONDITION_KEY: &str = "cognito-identity.amazonaws.com:amr";

/// A pool declaring every provider the rows present a login of, with a developer provider of
/// its own and both roles configured and seeded. Answers its `IdentityPoolId`.
async fn pool(emulator: &Emulator, name: &str) -> String {
    let created = emulator
        .ok(
            "CreateIdentityPool",
            &json!({
                "IdentityPoolName": name,
                "AllowUnauthenticatedIdentities": true,
                "DeveloperProviderName": DEVELOPER_PROVIDER,
                "SupportedLoginProviders": {
                    PUBLIC_PROVIDER: "0123456789",
                    SECOND_PUBLIC_PROVIDER: "0123456789.apps.googleusercontent.com",
                },
                "CognitoIdentityProviders": [
                    { "ProviderName": USER_POOL_PROVIDER, "ClientId": "abcd1234" },
                ],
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

/// The identity token a user pool issues for `subject`: the value a `Logins` entry of that
/// provider carries, naming that pool as its issuer and the user as its subject.
fn user_pool_token(subject: &str) -> String {
    identity_token(&json!({
        "iss": format!("https://{USER_POOL_PROVIDER}"),
        "sub": subject,
        "token_use": "id",
        "exp": 4_102_444_800u64,
    }))
}

/// The `amr` claim of `token`, in the order it states its methods.
fn methods_of(case: &str, token: &str) -> Vec<String> {
    let (_, claims) = jws_header_and_claims(case, token);
    claims["amr"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: the amr claim is a list: {claims}"))
        .iter()
        .map(|method| method.as_str().unwrap_or_default().to_string())
        .collect()
}

/// The `GetOpenIdToken` request for one row: the identity, and the logins it presents.
fn token_request(identity_id: &str, logins: &[(&str, String)]) -> Value {
    let mut request = Map::new();
    request.insert("IdentityId".to_string(), json!(identity_id));
    if !logins.is_empty() {
        let presented: Map<String, Value> = logins
            .iter()
            .map(|(provider, login)| ((*provider).to_string(), json!(login)))
            .collect();
        request.insert("Logins".to_string(), Value::Object(presented));
    }
    Value::Object(request)
}

/// RULE: a minted token's `amr` names `authenticated`, every provider the exchange presented
/// and the user each of them authenticated — and `unauthenticated` alone for an exchange that
/// presented none.
#[tokio::test]
async fn a_minted_tokens_methods_name_each_provider_and_the_user_it_signed_in() {
    let emulator = Emulator::new();
    let pool_id = pool(&emulator, "amr-methods").await;

    let user_pool_login = user_pool_token("the-user-pool-users-subject");
    // (case, the logins presented, the methods the token must name, in order)
    /// One row: the case, the logins the exchange presents, and the methods its token names.
    type Row<'a> = (&'a str, Vec<(&'a str, String)>, Vec<String>);
    let rows: Vec<Row<'_>> = vec![
        (
            "no login at all, the unauthenticated exchange",
            Vec::new(),
            vec![UNAUTHENTICATED.to_string()],
        ),
        (
            "a public provider's opaque access token, which names its user by itself",
            vec![(PUBLIC_PROVIDER, "the-facebook-users-access-token".to_string())],
            vec![
                AUTHENTICATED.to_string(),
                PUBLIC_PROVIDER.to_string(),
                format!("{PUBLIC_PROVIDER}:CognitoSignIn:the-facebook-users-access-token"),
            ],
        ),
        (
            "a user pool's id token, whose subject names its user",
            vec![(USER_POOL_PROVIDER, user_pool_login.clone())],
            vec![
                AUTHENTICATED.to_string(),
                USER_POOL_PROVIDER.to_string(),
                format!("{USER_POOL_PROVIDER}:CognitoSignIn:the-user-pool-users-subject"),
            ],
        ),
        (
            "two public providers at once, the implicit linked account",
            vec![
                (PUBLIC_PROVIDER, "the-linked-facebook-token".to_string()),
                (SECOND_PUBLIC_PROVIDER, "the-linked-google-token".to_string()),
            ],
            vec![
                AUTHENTICATED.to_string(),
                SECOND_PUBLIC_PROVIDER.to_string(),
                format!("{SECOND_PUBLIC_PROVIDER}:CognitoSignIn:the-linked-google-token"),
                PUBLIC_PROVIDER.to_string(),
                format!("{PUBLIC_PROVIDER}:CognitoSignIn:the-linked-facebook-token"),
            ],
        ),
    ];

    for (case, logins, owed) in rows {
        let presented: Option<Value> = (!logins.is_empty()).then(|| {
            Value::Object(
                logins
                    .iter()
                    .map(|(provider, login)| ((*provider).to_string(), json!(login)))
                    .collect(),
            )
        });
        let identity_id = emulator.identity(&pool_id, presented).await;
        let minted = emulator
            .ok("GetOpenIdToken", &token_request(&identity_id, &logins))
            .await;
        let token = minted["Token"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a served mint answers a Token: {minted}"))
            .to_string();
        let methods = methods_of(case, &token);
        assert_eq!(
            methods, owed,
            "case {case:?}: expected the methods {owed:?}, got {methods:?}"
        );
        assert!(
            !methods.iter().any(|method| method == COGNITO_PRINCIPAL),
            "case {case:?}: the methods name what authenticated the user and not this \
             service, got {methods:?}"
        );
    }

    // The account's OWN back end names its user the way the developer surface registered it:
    // the provider, the pool and the developer user identifier.
    let case = "the account's own back end";
    let identifier = "the-backend-users-identifier";
    let minted = emulator
        .ok(
            "GetOpenIdTokenForDeveloperIdentity",
            &json!({
                "IdentityPoolId": &pool_id,
                "Logins": { DEVELOPER_PROVIDER: identifier },
            }),
        )
        .await;
    let token = minted["Token"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a served mint answers a Token: {minted}"))
        .to_string();
    let methods = methods_of(case, &token);
    assert_eq!(
        methods,
        vec![
            AUTHENTICATED.to_string(),
            DEVELOPER_PROVIDER.to_string(),
            format!("{DEVELOPER_PROVIDER}:{pool_id}:{identifier}"),
        ],
        "case {case:?}: expected the developer registration's methods, got {methods:?}"
    );
}

/// RULE, what the methods are FOR: a role whose trust policy admits only an exchange all of
/// whose methods it lists (`ForAllValues:StringLike` over the `amr` condition key, the
/// documented way to pin a role to one provider or one signed-in user) vends for the exchange
/// whose token names exactly those methods, and for no other.
#[tokio::test]
async fn an_all_values_amr_condition_decides_the_vend_on_the_methods_the_token_names() {
    let emulator = Emulator::new();
    let pool_id = pool(&emulator, "amr-conditioned").await;

    let signed_in = "the-conditioned-users-access-token";
    let identity_id = emulator
        .identity(&pool_id, Some(json!({ PUBLIC_PROVIDER: signed_in })))
        .await;
    let signed_in_method = format!("{PUBLIC_PROVIDER}:CognitoSignIn:{signed_in}");

    // (case, the values the condition lists, whether the vend is served)
    let rows: Vec<(&str, Vec<String>, bool)> = vec![
        (
            "every method the exchange is made under, named exactly",
            vec![
                AUTHENTICATED.to_string(),
                PUBLIC_PROVIDER.to_string(),
                signed_in_method.clone(),
            ],
            true,
        ),
        (
            "the provider pinned with a wildcard over its sign-ins",
            vec![
                AUTHENTICATED.to_string(),
                PUBLIC_PROVIDER.to_string(),
                format!("{PUBLIC_PROVIDER}:CognitoSignIn:*"),
            ],
            true,
        ),
        (
            "this service's own principal in place of the provider's methods",
            vec![AUTHENTICATED.to_string(), COGNITO_PRINCIPAL.to_string()],
            false,
        ),
        (
            "another provider's methods",
            vec![
                AUTHENTICATED.to_string(),
                SECOND_PUBLIC_PROVIDER.to_string(),
                format!("{SECOND_PUBLIC_PROVIDER}:CognitoSignIn:*"),
            ],
            false,
        ),
        (
            "the provider's name without the sign-in it proved",
            vec![AUTHENTICATED.to_string(), PUBLIC_PROVIDER.to_string()],
            false,
        ),
    ];

    for (index, (case, listed, served)) in rows.into_iter().enumerate() {
        let mut policy = cognito_trust_policy(&pool_id);
        policy["Statement"][0]["Condition"]["ForAllValues:StringLike"] =
            json!({ AMR_CONDITION_KEY: listed });
        let role_arn = emulator.seed_role(&seeded_role_arn("amr-all", &index.to_string()), policy);
        emulator
            .ok(
                "SetIdentityPoolRoles",
                &json!({
                    "IdentityPoolId": &pool_id,
                    "Roles": { "authenticated": &role_arn },
                }),
            )
            .await;

        let (status, body) = emulator
            .call(
                "GetCredentialsForIdentity",
                &json!({
                    "IdentityId": &identity_id,
                    "Logins": { PUBLIC_PROVIDER: signed_in },
                }),
            )
            .await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: the condition lists every method of this exchange, so the vend \
                 must be served, got {status} with {body}"
            );
            assert!(
                body["Credentials"]["AccessKeyId"].is_string(),
                "case {case:?}: a served vend answers a credential, got {body}"
            );
        } else {
            assert_eq!(
                status, 400,
                "case {case:?}: a method of this exchange is outside the condition, so no \
                 session stands for it, got {status} with {body}"
            );
            assert!(
                error_code(&body).ends_with("InvalidIdentityPoolConfigurationException"),
                "case {case:?}: expected the pool-configuration refusal, got {body}"
            );
        }
    }
}
