// SPDX-License-Identifier: CC0-1.0

//! The ONE rule a portal's `Authorization` carries that the model does not state: the
//! Amazon Cognito user pool domain a portal is authorized against is a DOMAIN NAME, so a
//! value written as a URL is not one.
//!
//! `CognitoConfig$UserPoolDomain` is "the user pool domain" and targets a plain string
//! bounded 20..2048 with no `@pattern`
//! (`smithy_query(query="shape", shape="CognitoConfig")`), so the FORM is a rule of the
//! service rather than of the shape. The characters of a domain name are letters, digits,
//! hyphens and the dots between its labels (RFC 1035 §2.3.1), while `://` is the separator
//! that follows a URI's SCHEME (RFC 3986 §3.1) — so a value carrying one is a URL and
//! names no domain. The portal builds the hosted-UI locators a visitor is sent to out of
//! that value (`crate::service::portal`), and a scheme in the stored value renders those
//! locators as `https://https://…`, so a write naming one is refused where it is made
//! rather than discovered when the site is visited.
//!
//! Read by every writer of a portal's authorization — `CreatePortal` and `UpdatePortal` —
//! so one rule decides what either of them stores, and a refused write stores nothing.

use super::*;

/// The sentence a write naming a user pool domain written as a URL is refused with, in the
/// `BadRequestException` ("the request is not valid, for example, the input is incomplete
/// or incorrect") both writers of a portal declare.
///
/// Entirely FIXED text: it interpolates nothing from the request, so the value that was
/// refused is not echoed back.
pub const COGNITO_USER_POOL_DOMAIN_WITH_A_SCHEME_MESSAGE: &str =
    "Invalid Cognito user pool domain, do not include http(s)://";

/// The separator that follows a URI's scheme (RFC 3986 §3.1) — what makes a value a URL
/// rather than a domain name.
const SCHEME_SEPARATOR: &str = "://";

/// `Ok(())` when `authorization` is one a write may store, or the message for the writer's
/// `BadRequestException`.
///
/// The `None` alternative carries nothing to weigh; a `CognitoConfig` carries the user pool
/// domain, which has to be a domain NAME ([`names_a_url`]).
pub fn validate_portal_authorization(authorization: &wire::Authorization) -> Result<(), String> {
    let Some(cognito) = authorization.cognito_config.as_ref() else {
        return Ok(());
    };
    if names_a_url(&cognito.user_pool_domain) {
        return Err(COGNITO_USER_POOL_DOMAIN_WITH_A_SCHEME_MESSAGE.to_string());
    }
    Ok(())
}

/// Whether `value` is written as a URL rather than as a domain name: it carries the
/// scheme separator of RFC 3986 §3.1, which no domain name holds.
///
/// Compared on the TRIMMED value, since surrounding whitespace is no part of either form.
pub fn names_a_url(value: &str) -> bool {
    value.trim().contains(SCHEME_SEPARATOR)
}

#[cfg(test)]
mod tests {
    //! The rule over the forms a caller can write a user pool domain in, which is cheaper
    //! to vary here than over the wire; the refusal both writers make is driven end to end
    //! in `tests/all/portal_cognito_sign_in.rs`.

    use super::*;

    /// A portal authorization naming a user pool domain, as a writer hands it here.
    fn cognito(user_pool_domain: &str) -> wire::Authorization {
        wire::Authorization {
            cognito_config: Some(wire::CognitoConfig {
                app_client_id: "1h57kf5cpq17m0eml12eqemjq1".to_string(),
                user_pool_arn: "arn:aws:cognito-idp:eu-west-1:000000000000:userpool/\
                                 eu-west-1_pooL1"
                    .to_string(),
                user_pool_domain: user_pool_domain.to_string(),
            }),
            none: None,
        }
    }

    #[test]
    fn a_user_pool_domain_written_as_a_url_is_refused_and_a_domain_name_is_stored() {
        // (case, the authorization a write carries, the message it earns)
        let refusal = Some(COGNITO_USER_POOL_DOMAIN_WITH_A_SCHEME_MESSAGE.to_string());
        let cases: Vec<(&str, wire::Authorization, Option<String>)> = vec![
            (
                "the prefix domain Amazon Cognito generates, as a name",
                cognito("portal-users.auth.eu-west-1.amazoncognito.com"),
                None,
            ),
            (
                "a custom hosted-UI domain, as a name",
                cognito("auth.developer.example.com"),
                None,
            ),
            (
                "that same name written as an https URL",
                cognito("https://portal-users.auth.eu-west-1.amazoncognito.com"),
                refusal.clone(),
            ),
            (
                "written as an http URL",
                cognito("http://auth.developer.example.com"),
                refusal.clone(),
            ),
            (
                "written as an https URL in another case",
                cognito("HTTPS://auth.developer.example.com"),
                refusal.clone(),
            ),
            (
                "written as a URL with a path and a port",
                cognito("https://auth.developer.example.com:443/login"),
                refusal.clone(),
            ),
            (
                "written as a URL of another scheme",
                cognito("wss://auth.developer.example.com"),
                refusal.clone(),
            ),
            (
                "a URL with whitespace around it",
                cognito("  https://auth.developer.example.com  "),
                refusal.clone(),
            ),
            (
                // Neither a name nor a URL, and nothing this rule refuses: the member's
                // own length bound is what weighs it.
                "a name carrying no scheme separator at all",
                cognito("portal-users-hosted-domain"),
                None,
            ),
            (
                "the authorization that carries no user pool at all",
                wire::Authorization {
                    cognito_config: None,
                    none: Some(wire::None {}),
                },
                None,
            ),
        ];
        for (case, authorization, expected) in cases {
            let actual = validate_portal_authorization(&authorization).err();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
