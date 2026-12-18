// SPDX-License-Identifier: CC0-1.0

//! WHICH VIEWERS this data plane is served to at the address a distribution PUBLISHES — the
//! reading that address takes, stated once here.
//!
//! CloudFront reads a viewer request's `Origin` for NOTHING. A response headers policy's
//! `CorsConfig` "is used for cross-origin resource sharing (CORS). CloudFront adds these
//! headers to HTTP responses that it sends", and `AccessControlAllowOrigins` is "a list of
//! origins (domain names) that CloudFront can use as the value for the
//! `Access-Control-Allow-Origin` HTTP response header" — so the configuration decides which
//! `Access-Control-*` headers an answer CARRIES and never whether the request is served. Which
//! page may then read that answer is the browser's own decision, taken on the response. What
//! the edge itself refuses is the behaviour's own business — a method its `AllowedMethods`
//! does not list, a viewer protocol its `ViewerProtocolPolicy` redirects, a signature a trusted
//! key group does not verify — and never an `Origin`.
//!
//! What this module decides is therefore not CloudFront's rule but THIS EMULATOR's: the plane
//! is served on loopback addresses of the machine the developer runs it on, and a page their
//! browser visits can send requests to any of them — CORS response headers would only hide the
//! answer from that page, not stop the request arriving. So every request a BROWSER CLASSIFIED
//! (one carrying `Sec-Fetch-Site`, the browser's own unforgeable statement about the site that
//! caused it) is put through the core's own browser check, whatever its method, and one a
//! browser sent from another site is served only where the distribution it addresses NAMES its
//! origin — a statement made through the CONTROL plane, where no browser reaches.
//!
//! And one class the check is deliberately not run on: a READ no browser classified
//! ([`READ_ONLY_METHODS`], a request carrying no `Sec-Fetch-*` at all). The core already serves
//! such a client when it states no `Origin` either — "non-browser clients send neither header" —
//! and the `Origin` header alone does not make it a browser: it is a value any client may
//! state, and a server-side fetch, a proxy, a webview or a test harness states it. CloudFront
//! refuses no request for that header, so such a read is served here and simply carries
//! whichever `Access-Control-*` headers the matched behaviour's policy wrote
//! ([`super::response_headers`]). Narrow deliberately: a browser's own classification still
//! decides every request that carries one, and a method that could CHANGE what the origin holds
//! is checked whether a browser classified it or not.
//!
//! Both the rule and the bound it reads a configuration under live HERE rather than in the
//! address that applies them, so the reading is stated once: the address a distribution
//! publishes ([`crate::state::edge_endpoint`]) is where a viewer reaches this plane over a
//! socket, and it takes its reading from here.
//!
//! What this does NOT decide is anything of CloudFront's: the refusals the EDGE makes are the
//! matched behaviour's own and are taken inside the serving ([`super::serve`]).

/// The viewer methods that only READ what the origin holds — RFC 9110's "safe" methods, of the
/// ones a cache behaviour's `AllowedMethods` can admit: `GET` and `HEAD`, and the `OPTIONS` a
/// browser sends a CORS preflight as.
///
/// One half of what the browser check is not run on (the other half being that no browser
/// classified the request): what one of these can do to the origin is nothing, so the answer is
/// the only thing at stake, and which page may read that is the browser's own decision from the
/// response headers. A method that can change the origin is checked whoever sent it.
const READ_ONLY_METHODS: [&str; 3] = ["GET", "HEAD", "OPTIONS"];

/// Whether a viewer method only reads ([`READ_ONLY_METHODS`]). A method name is case-sensitive
/// (RFC 9110), so the comparison is.
pub fn reads_only(method: &str) -> bool {
    READ_ONLY_METHODS.contains(&method)
}

/// The request header a browser states the site that caused the request in: its own
/// classification, which is what makes a request one a browser sent at all.
pub const CLASSIFICATION: &str = "sec-fetch-site";

/// The request header any client may state the origin it acts for in.
pub const ORIGIN: &str = "origin";

/// The most origins the admission reads out of one distribution's configuration for one viewer
/// request.
///
/// A viewer request is decided before a path has selected a cache behaviour, so the grants of
/// EVERY behaviour's policy are read: a distribution carries at most
/// [`crate::state::MAX_CACHE_BEHAVIORS`] ordered behaviours plus the default one, and this
/// allows ten granted origins for each of them — the share CloudFront's published quota gives a
/// policy's other per-policy lists ([`crate::state::MAX_HEADERS_IN_POLICY`]). So what one
/// request costs here is a constant, whatever a caller's configuration holds, and an origin
/// past the bound is simply not admitted: this fails CLOSED.
pub const MAX_GRANTED_ORIGINS_READ_PER_REQUEST: usize =
    crate::state::MAX_HEADERS_IN_POLICY * (crate::state::MAX_CACHE_BEHAVIORS + 1);

/// Why this plane does not serve one viewer request, or `None` for one it serves.
/// `granted` is read ONLY for a request the rule above decides from the allow-list — never for
/// the read no browser classified — so a viewer request costs the records nothing where the
/// answer does not depend on them. The caller states the origins the distribution NAMES and
/// bounds how many of them it reads.
pub fn refusal(
    method: &str,
    origin: Option<&str>,
    classification: Option<&str>,
    granted: impl FnOnce() -> Vec<String>,
) -> Option<&'static str> {
    // A request no browser classified, asking only to READ, is served whatever `Origin` it
    // states: the core's own check is what decides every other one, including every request a
    // browser classified and every method that could change the origin.
    if classification.is_none() && reads_only(method) {
        return None;
    }
    match ::emulator_server::classify_browser_request(
        origin,
        classification,
        // The origins the distribution this request addresses NAMES, and nothing else.
        &::emulator_server::RemoteOrigins::Exact(granted()),
        // `true` because this is a VIEWER data plane and nothing else: it serves one
        // distribution's objects, never this emulator's control plane or its administrative
        // endpoint, which is what that flag keeps a named origin away from.
        true,
    ) {
        ::emulator_server::BrowserVerdict::Allow => None,
        ::emulator_server::BrowserVerdict::Forbid(reason) => Some(reason),
    }
}

#[cfg(test)]
mod tests {
    //! The rule itself, over the classes it distinguishes: a wire test drives it through one
    //! address apiece, and these rows state what both of them read.

    use super::*;

    /// The origins a distribution's configuration names in this test's rows.
    const GRANTED: &str = "https://app.example.com";
    const FOREIGN: &str = "https://other.example";

    /// The origins the rows that reach the allow-list are handed.
    fn named() -> Vec<String> {
        vec![GRANTED.to_string()]
    }

    #[test]
    fn a_read_no_browser_classified_is_served_whatever_origin_it_states() {
        for method in ["GET", "HEAD", "OPTIONS"] {
            for origin in [None, Some(GRANTED), Some(FOREIGN), Some("null")] {
                let refusal = refusal(method, origin, None, named);
                assert!(
                    refusal.is_none(),
                    "case {method} stating {origin:?}: expected the read to be served, got \
                     {refusal:?}"
                );
            }
        }
    }

    #[test]
    fn a_request_a_browser_classified_is_decided_by_the_origins_the_configuration_names() {
        let rows: [(&str, &str, Option<&str>, bool); 6] = [
            ("a same-origin read", "GET", Some("same-origin"), true),
            ("a read a browser made of its own accord", "GET", Some("none"), true),
            ("a cross-site read from a named origin", "GET", Some("cross-site"), true),
            ("a same-site read from a named origin", "GET", Some("same-site"), true),
            (
                "a read a browser classified with a value no browser sends",
                "GET",
                Some("not-a-classification"),
                false,
            ),
            ("a cross-site write from a named origin", "PUT", Some("cross-site"), true),
        ];
        for (case, method, classification, served) in rows {
            let refusal = refusal(method, Some(GRANTED), classification, named);
            assert_eq!(
                refusal.is_none(),
                served,
                "case {case:?}: expected served={served}, got {refusal:?}"
            );
        }
    }

    #[test]
    fn an_origin_the_configuration_does_not_name_is_refused_once_a_browser_classified_it() {
        for method in ["GET", "PUT"] {
            let refusal = refusal(method, Some(FOREIGN), Some("cross-site"), named);
            assert!(
                refusal.is_some(),
                "case a cross-site {method} from an origin nothing names: expected a refusal, \
                 got {refusal:?}"
            );
        }
        // And a method that can CHANGE what the origin holds is checked whoever sent it, so an
        // origin nothing names is refused even where no browser classified the request.
        let refusal = refusal("PUT", Some(FOREIGN), None, named);
        assert!(
            refusal.is_some(),
            "case an unclassified PUT from an origin nothing names: expected a refusal, got \
             {refusal:?}"
        );
    }
}
