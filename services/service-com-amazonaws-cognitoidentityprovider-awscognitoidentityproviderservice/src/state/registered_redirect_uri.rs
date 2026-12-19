// SPDX-License-Identifier: CC0-1.0

//! WHICH registered address a request's `redirect_uri` (or `logout_uri`) names: the one
//! comparison this service makes between an address a request states and the addresses an app
//! client registered.
//!
//! "`redirect_uri` ... must be one of the callback URLs of your app client" (Amazon Cognito
//! Developer Guide, "Authorize endpoint"), and the sign-out address likewise "must be one of
//! the URLs in your app client's allowed sign-out URLs" ("Logout endpoint"). RECORDED
//! behaviour says how that comparison is made: it is the registered string itself, with a
//! TRAILING SLASH on the address not significant — the listed URL and the listed URL with one
//! `/` appended are both sent on to the sign-in page — and every other difference a mismatch,
//! including a query string appended to the listed URL, a change of case anywhere in it, and
//! the parent of the listed path. So the comparison is exact but for that one character, which
//! is what keeps the open-redirect guard: a near match of a registered callback is NOT a
//! registered callback.
//!
//! The address the request STATED is what the authorization server then uses, so a browser is
//! redirected to the URL the client asked for rather than to the registered spelling of it.
//!
//! A child module of [`super`] rather than more of `state.rs`: which stated address names a
//! registered one is one concern, asked by the authorization endpoint, the sign-out endpoint
//! and the code exchange alike (`crate::service::hosted_ui`, `crate::service::oauth2`), so one
//! reading answers it for all three.

use super::*;

/// Whether `stated` names the registered address `registered`: the same string, or the same
/// string up to ONE trailing `/` (see the module docs).
///
/// Total over any text a request can carry: both values are compared as whole strings and
/// nothing is indexed into.
#[must_use]
pub fn redirect_uri_matches(registered: &str, stated: &str) -> bool {
    registered == stated || without_one_trailing_slash(registered) == without_one_trailing_slash(stated)
}

/// `address` with at most one trailing `/` taken off, which is the one difference the
/// comparison above does not count.
fn without_one_trailing_slash(address: &str) -> &str {
    address.strip_suffix('/').unwrap_or(address)
}

impl UserPoolClient {
    /// The callback this app client registered that `stated` names, AS THE REQUEST STATED IT,
    /// or `None` when the client registered no such callback
    /// (`CreateUserPoolClient.CallbackURLs`, "a list of allowed redirect (callback) URLs for
    /// the IdPs").
    #[must_use]
    pub fn registered_callback_url(&self, stated: &str) -> Option<String> {
        self.callback_urls
            .as_deref()
            .unwrap_or_default()
            .iter()
            .any(|registered| redirect_uri_matches(registered, stated))
            .then(|| stated.to_string())
    }

    /// Whether this app client registered the sign-out address `stated`
    /// (`CreateUserPoolClient.LogoutURLs`, "a list of allowed logout URLs for the IdPs"), by
    /// the same comparison its callbacks are named by.
    #[must_use]
    pub fn registers_logout_uri(&self, stated: &str) -> bool {
        self.logout_urls
            .as_deref()
            .unwrap_or_default()
            .iter()
            .any(|registered| redirect_uri_matches(registered, stated))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The address a row is compared against: one registered callback of an app client.
    const REGISTERED: &str = "https://example.com/app/return";

    /// Which stated addresses name the registered one: the rows differ along what the stated
    /// address changes about it — nothing, a trailing slash at either end of the comparison, a
    /// query string, the case of a path segment, the parent path, a deeper path, the host and
    /// the scheme.
    #[test]
    fn a_stated_address_names_a_registered_one_only_up_to_a_trailing_slash() {
        let rows: [(&str, &str, &str, bool); 11] = [
            ("the registered address itself", REGISTERED, REGISTERED, true),
            (
                "the registered address with a trailing slash",
                REGISTERED,
                "https://example.com/app/return/",
                true,
            ),
            (
                "a registered address that itself ends in a slash, stated without it",
                "https://example.com/app/return/",
                REGISTERED,
                true,
            ),
            (
                "a registered root, stated without its slash",
                "https://example.com/",
                "https://example.com",
                true,
            ),
            (
                "a query string appended to the registered address",
                REGISTERED,
                "https://example.com/app/return?code=1",
                false,
            ),
            (
                "an empty query string appended to the registered address",
                REGISTERED,
                "https://example.com/app/return?",
                false,
            ),
            (
                "a path segment in another case",
                REGISTERED,
                "https://example.com/app/Return",
                false,
            ),
            (
                "the parent of the registered path",
                REGISTERED,
                "https://example.com/app/",
                false,
            ),
            (
                "a path beneath the registered one",
                REGISTERED,
                "https://example.com/app/return/more",
                false,
            ),
            (
                "another host",
                REGISTERED,
                "https://attacker.example.com/app/return",
                false,
            ),
            (
                "the same address over plaintext",
                REGISTERED,
                "http://example.com/app/return",
                false,
            ),
        ];
        for (case, registered, stated, expected) in rows {
            let matched = redirect_uri_matches(registered, stated);
            assert_eq!(
                matched, expected,
                "case {case:?}: expected {registered:?} to be named by {stated:?} = \
                 {expected}, got {matched}"
            );
        }
    }

    /// Text that is no address at all is COMPARED rather than indexed into: a value carrying
    /// no path, none at all, or only slashes is answered by the same rule.
    #[test]
    fn any_text_a_request_can_carry_is_compared_by_the_same_rule() {
        let rows: [(&str, &str, &str, bool); 5] = [
            ("two empty values", "", "", true),
            ("an empty registered address stated as a slash", "", "/", true),
            ("a registered slash stated as nothing", "/", "", true),
            ("two slashes stated for one", "/", "//", false),
            (
                "a value that is no address, with a slash appended",
                "not-an-address",
                "not-an-address/",
                true,
            ),
        ];
        for (case, registered, stated, expected) in rows {
            let matched = redirect_uri_matches(registered, stated);
            assert_eq!(
                matched, expected,
                "case {case:?}: expected the comparison of {registered:?} and {stated:?} to be \
                 {expected}, got {matched}"
            );
        }
    }
}
