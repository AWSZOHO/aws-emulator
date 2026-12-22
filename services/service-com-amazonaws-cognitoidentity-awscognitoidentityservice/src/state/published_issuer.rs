// SPDX-License-Identifier: CC0-1.0

//! The ISSUER this service publishes for the OpenID Connect tokens it mints: the URL a
//! minted token names in its `iss` claim, the two documents published under it, and the
//! readings that recognise a value claiming that issuer and a `Logins` entry keyed by it.
//!
//! A token this service mints is a signed JWS ([`super::token_signing`]), and what makes such
//! a signature worth anything is that the party holding the token can FIND the key that signed
//! it: a verifier reads `iss`, fetches `<iss>/.well-known/openid-configuration`, reads the
//! `jwks_uri` that document announces and checks the signature against the key the token's
//! `kid` names there (OpenID Connect Discovery 1.0 §4, RFC 7515 §5.2). Verifying the token
//! offline is the whole point of the basic flow, so the issuer a token names has to be an
//! address the holder of that token can dial, and it is a BARE issuer URL — an `https` origin
//! with no path of its own, the form this service's documented issuer takes.
//!
//! An address this emulator announces therefore has to lead back to this emulator: the
//! published issuer is `https://` and the endpoint the issuing request reached
//! ([`::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts`]), which
//! serves both documents at the well-known paths under it. A caller that resolves AWS's own
//! hostnames instead, and so reached this emulator at no address of its own, is answered the
//! issuer AWS documents for this service ([`super::OIDC_TOKEN_ISSUER`]) — the only address
//! such a caller resolves. ONE reading decides which addresses those are
//! ([`names_an_emulator_endpoint`], the shared composition the request-side reading is itself
//! made of), and it decides both directions: what an issuer is PUBLISHED at, and what is read
//! back as this service's own.
//!
//! One consequence reaches the `Logins` map: a token this service minted is redeemed under its
//! ISSUER's host ("if the token is for cognito-identity.amazonaws.com, it will be passed
//! through to Security Token Service", `GetCredentialsForIdentityInput$Logins`, which is that
//! documented issuer's host), so a client that takes the host off the token it holds names
//! this service by the endpoint it reached as well. Both spellings name this one issuer and
//! this one provider ([`is_published_token_issuer`],
//! [`names_cognito_identity_provider`]), and the service PRINCIPAL stays what it is: the name
//! a role's trust policy grants the assume to and the condition-key prefix that policy is
//! written against are the service's own name rather than an address of this process, and
//! neither is built from this.
//!
//! An in-process reading over the request and the keys this process holds: it opens no
//! listener, dials nothing and reads nothing off the host.

use super::{COGNITO_IDENTITY_LOGIN_PROVIDER, OIDC_TOKEN_ISSUER};

/// The scheme a published issuer URL carries: "The URL must begin with `https://`"
/// (`iam:CreateOpenIDConnectProvider$Url`, the form every OpenID Connect issuer URL takes).
const ISSUER_URL_SCHEME: &str = "https://";

/// The issuer this service publishes at `authority`: that address as a bare issuer URL.
#[must_use]
pub fn issuer_at(authority: &str) -> String {
    format!("{ISSUER_URL_SCHEME}{authority}")
}

/// The issuer a token minted for the request `parts` names in its `iss` claim: the endpoint of
/// THIS emulator that request reached, and the address this process answers on for a request
/// that reached it in-process.
///
/// `served_base` is this service's own published endpoint
/// ([`::smithy_server_runtime::OperationContext::endpoint`]), the fallback for a request that
/// states no address of this emulator; a caller that resolves AWS's own hostnames reaches this
/// emulator at no address of its own at all and is answered the issuer AWS documents for this
/// service, which is the only address such a caller resolves.
///
/// The address is taken only where it is one this service also RECOGNISES as its own
/// ([`names_an_emulator_endpoint`]), so a token is never minted naming an issuer this service
/// would read back as somebody else's.
#[must_use]
pub fn published_token_issuer(parts: &::http::request::Parts, served_base: &str) -> String {
    let reached =
        ::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts(parts)
            .or_else(|| {
                ::service_common::data_plane_addressing::served_endpoint_authority(served_base)
            })
            .filter(|authority| names_an_emulator_endpoint(authority));
    match reached {
        Some(authority) => issuer_at(&authority),
        None => OIDC_TOKEN_ISSUER.to_string(),
    }
}

/// The issuer a request SENT TO `authority` dereferences this service's documents under: that
/// address as a bare issuer URL, which is the very prefix such a request fetched a document
/// at.
///
/// A provider's discovery document has to STATE the prefix it was retrieved under as its own
/// `issuer` — "the `issuer` value returned MUST be identical to the issuer URL that was used
/// as the prefix to `/.well-known/openid-configuration` to retrieve the configuration
/// information" (RFC 8414 §3.3, OpenID Connect Discovery 1.0 §4.3) — and the key set it
/// announces is rooted at that same prefix, which is how a relying party that bootstraps from
/// the document validates the issuer and then reaches its keys. A request that addressed no
/// host of this emulator's own names no such prefix and is answered under the issuer AWS
/// documents for this service.
#[must_use]
pub fn issuer_addressed_at(authority: Option<&str>) -> String {
    match authority.filter(|authority| names_an_emulator_endpoint(authority)) {
        Some(authority) => issuer_at(authority),
        None => OIDC_TOKEN_ISSUER.to_string(),
    }
}

/// Whether `issuer` is an issuer THIS service publishes: the issuer AWS documents for it, and
/// the address of this emulator a token minted here names ([`published_token_issuer`]) —
/// each a bare issuer URL, whichever endpoint of this emulator the issuing request reached.
///
/// Both spellings name one issuer, so a value claiming either is read as a value of this
/// service's own mint wherever a presented token is judged
/// (`super::minted_token_claims`). The reading is only ever used to REFUSE such a value or to
/// read the window it claims, never to grant anything: what a token this service issued IS is
/// decided by the issuance registry.
///
/// An address of this emulator is the only host form admitted beside the documented one
/// ([`names_an_emulator_endpoint`]), so a token of a real OpenID Connect provider — whose
/// issuer is a name that resolves to that provider — is never read as one of this service's.
#[must_use]
pub fn is_published_token_issuer(issuer: &str) -> bool {
    let issuer = issuer.trim().trim_end_matches('/');
    if issuer == OIDC_TOKEN_ISSUER {
        return true;
    }
    issuer
        .split_once("://")
        .is_some_and(|(_, authority)| names_an_emulator_endpoint(authority))
}

/// Whether `provider_name` is the `Logins` provider name of THIS service: the documented one
/// ([`COGNITO_IDENTITY_LOGIN_PROVIDER`]), and the host of the issuer this emulator publishes
/// a minted token under — the host a client takes off the token it is redeeming (see the
/// module docs).
///
/// An entry keyed by this name carries a token this service minted, which every reading of a
/// presented map tells apart from an identity provider's own credential. The name is the
/// issuer's HOST: the full issuer URL is no provider name, so an entry keyed by it is read as
/// the Cognito token under another provider's name that it is.
#[must_use]
pub fn names_cognito_identity_provider(provider_name: &str) -> bool {
    provider_name == COGNITO_IDENTITY_LOGIN_PROVIDER || names_an_emulator_endpoint(provider_name)
}

/// Whether `authority` is an ADDRESS of this emulator — `host[:port]` and nothing else — as
/// opposed to a name that resolves to a provider somewhere.
///
/// The ONE reading this module publishes and recognises an issuer by, so the issuer a mint
/// announces is always one this service reads back as its own. It is the shared composition the
/// request-side reading of the emulator's own endpoint is made of
/// ([`::service_common::data_plane_addressing::reached_emulator_endpoint`], which filters the
/// address a request states by exactly these two predicates): a value SHAPED like a host that
/// NAMES no service. A name of AWS's own resolves to the service it names, and the issuer of any
/// real OpenID Connect provider is a name of that provider, so neither is read as an address of
/// this emulator; what is left is the loopback and IP-literal addresses a client on this machine
/// dials this process at.
///
/// A locator is no address: the full issuer URL, and anything carrying a path, a query or a
/// fragment, is not a `host[:port]` and names this service's provider in no way.
fn names_an_emulator_endpoint(authority: &str) -> bool {
    use ::service_common::data_plane_addressing::{is_host_shaped, names_a_service};

    !authority.contains(['/', '?', '#'])
        && is_host_shaped(authority)
        && !names_a_service(authority)
}

/// The claims every token this service mints carries, named in the discovery document so a
/// relying party knows what to read out of one: the registered claims
/// (`super::open_id_token` writes exactly these) in the one order the document states them in.
const PUBLISHED_CLAIMS: [&str; 6] = ["amr", "aud", "exp", "iat", "iss", "sub"];

/// The OpenID Connect discovery document `issuer` publishes: who the issuer is, where its key
/// set is, which algorithm its tokens are signed under and which claims they carry.
///
/// Every value is a function of the issuer and of what this service signs with, so the
/// document a relying party reads and the token it then verifies cannot disagree. It names no
/// authorization, token, revocation or userinfo endpoint, because this issuer serves none of
/// them: a token of it is minted by `GetOpenIdToken` and
/// `GetOpenIdTokenForDeveloperIdentity`, and what the document exists for is to let a holder
/// of such a token find the key set.
#[must_use]
pub fn openid_configuration(issuer: &str) -> ::serde_json::Value {
    ::serde_json::json!({
        "issuer": issuer,
        "jwks_uri": ::service_common::openid_discovery::jwks_uri(issuer),
        "id_token_signing_alg_values_supported": [super::token_signing::TOKEN_SIGNING_ALGORITHM],
        "response_types_supported": ["id_token"],
        "subject_types_supported": ["public"],
        "claims_supported": PUBLISHED_CLAIMS,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request's parts addressed to `host`, as a client that dialled that address sends
    /// them.
    fn addressed_to(host: &str) -> ::http::request::Parts {
        ::http::Request::builder()
            .uri("/")
            .header(::http::header::HOST, host)
            .body(())
            .expect("the fixture request builds")
            .into_parts()
            .0
    }

    /// RULE: the issuer a minted token names is the endpoint of this emulator the issuing
    /// request reached, as a bare issuer URL — and it is always one this service reads back as
    /// its own, so a token minted at an endpoint is redeemable at it.
    ///
    /// The rows differ along what the rule generalises over: the address a caller reached this
    /// emulator at — loopback with a port, an IPv6 literal, the loopback name, a name under the
    /// loopback zone, a routable IP literal — and the callers that reached a host naming a
    /// service instead.
    #[test]
    fn the_published_issuer_is_the_endpoint_the_request_reached() {
        for (case, host, expected) in [
            (
                "loopback with a port",
                "127.0.0.1:41701",
                "https://127.0.0.1:41701",
            ),
            ("an IPv6 literal", "[::1]:9297", "https://[::1]:9297"),
            ("the loopback name", "localhost:9297", "https://localhost:9297"),
            (
                // A name of this emulator's own that is no address literal: an endpoint
                // reached under the loopback zone.
                "a name under the loopback zone",
                "localhost.localdomain:9297",
                "https://localhost.localdomain:9297",
            ),
            (
                // An emulator reached at an address of the machine rather than at loopback.
                "a routable address of this machine",
                "192.168.1.4:9297",
                "https://192.168.1.4:9297",
            ),
            (
                // A caller resolving AWS's own hostnames reaches this emulator at no address
                // of its own, so the issuer AWS documents is the one it is answered.
                "AWS's own hostname",
                "cognito-identity.us-east-1.amazonaws.com",
                OIDC_TOKEN_ISSUER,
            ),
            (
                // So is any other NAME: it resolves to whatever it names rather than to this
                // process, and this service would not read it back as its own.
                "a name of some other host",
                "emulator.internal:9297",
                OIDC_TOKEN_ISSUER,
            ),
        ] {
            let actual = published_token_issuer(&addressed_to(host), "");
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
            assert!(
                is_published_token_issuer(&actual),
                "case {case:?}: the issuer published is one this service publishes, got \
                 {actual:?}"
            );
            // The host of that issuer is the `Logins` provider name the token is redeemed
            // under, which is what a client takes off the token it holds.
            let host_of = actual
                .split_once("://")
                .map(|(_, authority)| authority)
                .unwrap_or_default();
            assert!(
                names_cognito_identity_provider(host_of),
                "case {case:?}: the issuer's host names this service, got {host_of:?}"
            );
        }
    }

    /// RULE: a value naming this service's issuer — in either spelling — is read as this
    /// service's own, and a value naming any other issuer is not.
    ///
    /// The rows differ along the forms an `iss` claim can take: both spellings of this issuer,
    /// the issuers of real providers, and values that are no bare issuer URL at all.
    #[test]
    fn only_this_services_own_issuer_is_recognised() {
        for (case, issuer, expected) in [
            ("the documented issuer", OIDC_TOKEN_ISSUER, true),
            (
                "the documented issuer with a trailing slash",
                "https://cognito-identity.amazonaws.com/",
                true,
            ),
            (
                "the issuer served on this emulator",
                "https://127.0.0.1:41701",
                true,
            ),
            ("the same, over plain http", "http://localhost:9297", true),
            (
                "a name under the loopback zone",
                "https://localhost.localdomain:9297",
                true,
            ),
            (
                "a user pool's issuer",
                "https://cognito-idp.us-west-2.amazonaws.com/us-west-2_abc",
                false,
            ),
            ("a public provider's issuer", "https://accounts.google.com", false),
            (
                "a path under this emulator's endpoint",
                "https://127.0.0.1:41701/some-issuer",
                false,
            ),
            ("the host on its own", "127.0.0.1:41701", false),
            ("no issuer at all", "", false),
        ] {
            let actual = is_published_token_issuer(issuer);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual} for {issuer:?}"
            );
        }
    }

    /// RULE: the `Logins` provider name of this service is the documented one and the host of
    /// the issuer a token was minted under, and nothing else — a provider's own name, and the
    /// full issuer URL, are no name of this service's.
    #[test]
    fn only_this_services_own_provider_name_is_recognised() {
        for (case, provider_name, expected) in [
            ("the documented provider name", COGNITO_IDENTITY_LOGIN_PROVIDER, true),
            ("this emulator's endpoint", "127.0.0.1:41701", true),
            ("an IPv6 endpoint", "[::1]:9297", true),
            ("a name under the loopback zone", "localhost.localdomain:9297", true),
            ("the full issuer URL", "https://127.0.0.1:41701", false),
            ("a public provider", "graph.facebook.com", false),
            (
                "a user pool",
                "cognito-idp.us-west-2.amazonaws.com/us-west-2_abc",
                false,
            ),
            ("a developer provider", "login.example.backend", false),
            ("no provider at all", "", false),
        ] {
            let actual = names_cognito_identity_provider(provider_name);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected}, got {actual} for {provider_name:?}"
            );
        }
    }

    /// RULE: the discovery document names the issuer it was published for, locates that
    /// issuer's key set under it, and names the algorithm this service signs with.
    #[test]
    fn the_discovery_document_names_the_issuer_and_its_key_set() {
        for (case, issuer) in [
            ("the served issuer", "https://127.0.0.1:41701"),
            ("the documented issuer", OIDC_TOKEN_ISSUER),
        ] {
            let document = openid_configuration(issuer);
            assert_eq!(
                document["issuer"].as_str(),
                Some(issuer),
                "case {case:?}: the document states the issuer it was fetched under, got \
                 {document}"
            );
            assert_eq!(
                document["jwks_uri"].as_str(),
                Some(format!("{issuer}/.well-known/jwks.json").as_str()),
                "case {case:?}: the key set sits under the issuer, got {document}"
            );
            assert_eq!(
                document["id_token_signing_alg_values_supported"][0].as_str(),
                Some(super::super::token_signing::TOKEN_SIGNING_ALGORITHM),
                "case {case:?}: the document names the algorithm this issuer signs with, got \
                 {document}"
            );
        }
    }

    /// RULE: the issuer a document request is answered under is the address THAT request
    /// addressed, and the documented issuer for a request that addressed no address of this
    /// emulator's own.
    #[test]
    fn a_document_states_the_prefix_it_was_fetched_under() {
        for (case, addressed, expected) in [
            ("loopback", Some("127.0.0.1:9297"), "https://127.0.0.1:9297"),
            ("an IPv6 literal", Some("[::1]:9297"), "https://[::1]:9297"),
            (
                "a name under the loopback zone",
                Some("localhost.localdomain:9297"),
                "https://localhost.localdomain:9297",
            ),
            (
                "a host naming a service",
                Some("cognito-identity.us-east-1.amazonaws.com"),
                OIDC_TOKEN_ISSUER,
            ),
            ("no authority at all", None, OIDC_TOKEN_ISSUER),
        ] {
            let actual = issuer_addressed_at(addressed);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
