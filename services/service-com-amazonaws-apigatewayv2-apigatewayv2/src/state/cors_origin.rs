// SPDX-License-Identifier: CC0-1.0

//! The ORIGINS a CORS configuration may allow: the form a `Cors$AllowOrigins` entry has to
//! be written in, and the sentence API Gateway refuses one that is not with.
//!
//! A module of its own under [`crate::state`], beside the document's own rules
//! ([`crate::state::cors`], which applies this one): an entry of that list is an ORIGIN —
//! the value the browser sends in `Origin` and the value the gateway answers in
//! `Access-Control-Allow-Origin` — so the grammar is a reading of what an origin is written
//! as and nothing about any one operation.
//!
//! What the service REQUIRES of such a value is the part that says which endpoint it is: a
//! SCHEME and a HOST. The one other value the member admits is the wildcard
//! [`crate::state::CORS_WILDCARD`], "the special value `*` which allows all origins". A value
//! stating neither — a bare host, a word that is no URL — names no endpoint the data plane
//! could ever match a request's `Origin` against, so the configuration is refused instead of
//! being stored on an api that then reports a CORS policy it cannot apply.
//!
//! What follows the authority is NOT inspected and is stored exactly as the caller wrote it:
//! a front end served on an explicit port, or published under a path prefix, states its
//! origin that way, and the recorded service accepts such an entry and reports it back
//! verbatim. The host is not held to the DNS name grammar either: a caller may write a host
//! carrying the wildcard character (`https://*.example.com`), and this service accepts it —
//! which is what the api-update suite's CORS table pins.

/// `Ok(())`, or the sentence a configuration naming a value that is not an origin is refused
/// with — the message for the operation's `BadRequestException`.
///
/// The FIRST offending entry is the one reported, in the order the request lists them, so
/// the answer does not depend on how many of them are malformed; a request that fixes it is
/// checked again.
pub fn validate_cors_origins<'a, I>(origins: I) -> Result<(), String>
where
    I: IntoIterator<Item = &'a str>,
{
    for origin in origins {
        if !is_origin(origin) {
            return Err(invalid_origin_message(origin));
        }
    }
    Ok(())
}

/// How API Gateway words the refusal of one malformed origin: the fixed text `Invalid format
/// for origin ` and the value the REQUEST sent for it, which is the only thing the caller can
/// act on.
pub fn invalid_origin_message(origin: &str) -> String {
    format!("Invalid format for origin {origin}")
}

/// Whether `value` is a value `Cors$AllowOrigins` may carry: the wildcard, or a value
/// carrying the scheme and the host an origin names an endpoint by.
///
/// The value is a URL a caller sent, so it is READ by the maintained `url` parser rather
/// than split here: what this adds is the ORIGIN rule on top of the parse — a scheme the
/// parse resolves and a host to answer the `Access-Control-Allow-Origin` header with.
/// Whatever the caller wrote after the authority is part of the value it asked to allow and
/// is neither inspected nor rewritten here, so an origin naming an explicit port or a path
/// prefix is stored as sent.
fn is_origin(value: &str) -> bool {
    if value == crate::state::CORS_WILDCARD {
        return true;
    }
    let Ok(parsed) = ::url::Url::parse(value) else {
        return false;
    };
    parsed.host_str().is_some_and(|host| !host.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_origin_is_the_wildcard_or_a_scheme_and_host() {
        // The rows span what the grammar generalises over: the wildcard, each part of an
        // origin (scheme, host, port), what a caller may write after the authority (a path,
        // a query, a fragment), a host carrying the wildcard character, an IPv6 literal, and
        // the ways a value stops naming an endpoint at all (no scheme, no host, a port that
        // is no number, whitespace inside the host).
        let rows: &[(&str, bool)] = &[
            ("*", true),
            ("https://example.com", true),
            ("http://example.com", true),
            ("http://localhost:3000", true),
            ("https://*.example.com", true),
            ("https://example.com:443", true),
            ("http://[::1]", true),
            ("http://[::1]:8080", true),
            ("ws://example.com", true),
            // The parse normalises an empty path to the root, so an origin written with the
            // trailing separator and one written without it are the same value.
            ("https://example.com/", true),
            // Everything after the authority is the caller's to write.
            ("https://example.com/path", true),
            ("http://localhost:8080/app", true),
            ("https://example.com?query", true),
            ("https://example.com#fragment", true),
            // Userinfo sits before the host rather than after it, and the parse still
            // resolves a scheme and a host through it, so the value names an endpoint and is
            // accepted as written.
            ("https://user@example.com", true),
            ("not-a-url", false),
            ("example.com", false),
            ("https://", false),
            ("https://example.com:port", false),
            ("https://exa mple.com", false),
            ("://example.com", false),
            ("1https://example.com", false),
            ("", false),
            ("**", false),
        ];
        for (value, expected) in rows {
            assert_eq!(
                is_origin(value),
                *expected,
                "case {value:?}: expected an origin={expected}, got {}",
                is_origin(value)
            );
        }
    }

    #[test]
    fn the_first_malformed_origin_is_the_one_the_refusal_names() {
        let validated = validate_cors_origins(["https://ok.example.com", "nope", "also-nope"]);
        assert_eq!(
            validated,
            Err("Invalid format for origin nope".to_string()),
            "expected the first malformed entry to be named, got {validated:?}"
        );
        assert!(
            validate_cors_origins(["*", "https://ok.example.com"]).is_ok(),
            "a list of origins must be accepted"
        );
    }
}
