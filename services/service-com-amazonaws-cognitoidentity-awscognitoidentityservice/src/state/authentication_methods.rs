// SPDX-License-Identifier: CC0-1.0

//! The AUTHENTICATION METHODS an exchange of this service was made under: the values a minted
//! OpenID Connect token carries in its `amr` claim, and the values the `...:amr` condition key
//! publishes to the trust policy of the role an exchange assumes.
//!
//! One place, because the two are the same list: a trust policy written against the token a
//! caller holds has to decide the same way as the exchange that token is made with. An
//! authenticated identity's methods name, in order, the literal `authenticated`, then — for
//! each login that authenticated it — the provider's own name and that name joined to the
//! USER that provider signed in, which is what lets the documented role-trust pattern
//! (`ForAllValues:StringLike` over `cognito-identity.amazonaws.com:amr`) pin a role to one
//! provider, or to one signed-in user, at all. An exchange that presented no login is
//! unauthenticated and names that alone.
//!
//! The user a method names is the one the PROVIDER authenticated — the identifier that
//! provider's login carries ([`super::login_user_identifier`]), not an identifier of this
//! service's own — so what a trust policy pins a role to is the signed-in user as the
//! provider's own directory names it.

use super::{AUTHENTICATED_ROLE_TYPE, UNAUTHENTICATED_ROLE_TYPE};

/// The infix joining a login provider's name to the user it signed in, inside the
/// authentication method that names that sign-in.
///
/// A provider name alone says only that the directory authenticated somebody; the method
/// built with this infix says WHICH of its users, which is the element a trust policy pins to
/// one signed-in user with.
const SIGN_IN_INFIX: &str = ":CognitoSignIn:";

/// The authentication method naming the user `provider` signed in:
/// `<provider>:CognitoSignIn:<the user identifier that provider's login names>`.
#[must_use]
pub fn sign_in_method(provider: &str, provider_user_identifier: &str) -> String {
    format!("{provider}{SIGN_IN_INFIX}{provider_user_identifier}")
}

/// The authentication methods an exchange made under `methods` was performed under: the
/// literal `authenticated` ahead of them, and the one unauthenticated method for an exchange
/// that presented no login at all.
///
/// `methods` are the methods the LOGINS themselves name — each provider's own name beside the
/// sign-in it proved ([`login_methods`], and the developer provider's registration of one of
/// the back end's users) — which the call that mints a token records for it
/// ([`super::IssuedOpenIdToken::authenticated_by`]), so the token's `amr` claim and the
/// condition values a later exchange of that token publishes are one list.
#[must_use]
pub fn authentication_methods(methods: &[String]) -> Vec<String> {
    if methods.is_empty() {
        return vec![UNAUTHENTICATED_ROLE_TYPE.to_string()];
    }
    let mut named = vec![AUTHENTICATED_ROLE_TYPE.to_string()];
    named.extend(methods.iter().cloned());
    named
}

/// The methods the LOGINS of one exchange name: for each `(provider, login)` presented, that
/// provider's own name followed by the sign-in its login proved
/// ([`sign_in_method`], over the user identifier the login names).
///
/// The entries are named in the order given, so one exchange's methods are stated the same
/// way every time it is made.
#[must_use]
pub fn login_methods(logins: &[(String, String)]) -> Vec<String> {
    let mut methods: Vec<String> = Vec::new();
    for (provider, login) in logins {
        methods.push(provider.clone());
        methods.push(sign_in_method(
            provider,
            &super::login_user_identifier(login),
        ));
    }
    methods
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an authenticated exchange's methods are `authenticated`, then each login
    /// provider's name and that name joined to the user it signed in; an exchange that
    /// presented no login names `unauthenticated` alone.
    ///
    /// The rows differ along what the rule generalises over: how many logins the exchange
    /// presented and what kind of login each is — an identity token, whose subject claim names
    /// the user, and an opaque credential, which names its user by the value presented.
    #[test]
    fn the_methods_name_the_literal_the_providers_and_each_sign_in() {
        /// An identity token whose `sub` claim is `subject`, signed by nothing: the claim set
        /// is all this reading takes.
        fn identity_token(subject: &str) -> String {
            let claims = ::serde_json::json!({
                "iss": "https://accounts.example.com",
                "sub": subject,
            })
            .to_string();
            format!(
                "{}.{}.{}",
                super::super::base64_url(b"{\"alg\":\"RS256\"}"),
                super::super::base64_url(claims.as_bytes()),
                super::super::base64_url(b"a-signature")
            )
        }

        let user_pool = "cognito-idp.us-west-2.amazonaws.com/us-west-2_abc";
        /// One row: the case, the logins the exchange presented and the methods it names.
        type Row = (&'static str, Vec<(String, String)>, Vec<String>);
        let rows: Vec<Row> = vec![
            (
                "no login at all, the unauthenticated exchange",
                Vec::new(),
                vec!["unauthenticated".to_string()],
            ),
            (
                "a user pool id token, whose subject names the user",
                vec![(
                    user_pool.to_string(),
                    identity_token("3a9ee86a-a44c-4a62-8e56-a4748e49c4bb"),
                )],
                vec![
                    "authenticated".to_string(),
                    user_pool.to_string(),
                    format!("{user_pool}:CognitoSignIn:3a9ee86a-a44c-4a62-8e56-a4748e49c4bb"),
                ],
            ),
            (
                "an opaque public-provider credential, which names its user by itself",
                vec![(
                    "graph.facebook.com".to_string(),
                    "the-facebook-user".to_string(),
                )],
                vec![
                    "authenticated".to_string(),
                    "graph.facebook.com".to_string(),
                    "graph.facebook.com:CognitoSignIn:the-facebook-user".to_string(),
                ],
            ),
            (
                "two logins, the implicit linked account",
                vec![
                    (
                        "accounts.google.com".to_string(),
                        identity_token("the-google-user").to_string(),
                    ),
                    (
                        "graph.facebook.com".to_string(),
                        "the-other-facebook-user".to_string(),
                    ),
                ],
                vec![
                    "authenticated".to_string(),
                    "accounts.google.com".to_string(),
                    "accounts.google.com:CognitoSignIn:the-google-user".to_string(),
                    "graph.facebook.com".to_string(),
                    "graph.facebook.com:CognitoSignIn:the-other-facebook-user".to_string(),
                ],
            ),
        ];
        for (case, logins, expected) in rows {
            let actual = authentication_methods(&login_methods(&logins));
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the methods {expected:?}, got {actual:?}"
            );
            assert!(
                !actual
                    .iter()
                    .any(|method| method == "cognito-identity.amazonaws.com"),
                "case {case:?}: the methods name the providers that authenticated the user, \
                 got {actual:?}"
            );
        }
    }
}
