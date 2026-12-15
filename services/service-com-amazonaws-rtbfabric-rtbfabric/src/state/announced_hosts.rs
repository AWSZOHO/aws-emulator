// SPDX-License-Identifier: CC0-1.0

//! The ONE reading of the HOST this service ANNOUNCES for a client to resolve and dial,
//! and the three members that carry it: a requester gateway's `domainName`, an
//! `EXTERNAL` responder gateway's `externalInboundEndpoint`, and the `domainName` of an
//! inbound external link such a gateway takes.
//!
//! Each of those is "The domain name of the …" — a value a client feeds to a resolver,
//! writes in a `Host` header and uses as a TLS server name to reach the gateway, not a
//! label it only reads.
//!
//! RULE: a host this emulator announces for a client to resolve and dial is the host
//! this emulator IS REACHED AT, and never a name derived from it. Nothing resolves a
//! name of this emulator's own invention: a sub-name of the address a client reaches
//! this process at resolves nowhere, and the name AWS itself publishes lives in a zone
//! AWS serves, which resolves nowhere near this process — or, worse, at genuine AWS
//! infrastructure, which sends the client out of the emulated environment carrying the
//! credentials it is holding. No port travels in the value either: the modelled
//! `DomainName` admits none, and the port a client then connects on is the emulator's
//! own ([`addressing::host_only`]).
//!
//! WHICH gateway or link a value belongs to is carried where this API already carries
//! their identity — `gatewayId`, `linkId` and the ARNs built from them — so nothing of
//! the resource is written into the host.
//!
//! The host is read through the tree's one reading of the address this emulator
//! ANNOUNCES for a value it PERSISTS
//! ([`addressing::announced_bound_emulator_authority`]): the endpoint the request
//! addressed where this process answers on it, else the one address this process is
//! served at. A value this service announces is stored on the record the create writes
//! and echoed by every later read of it, so the create and the reads agree on one
//! address.

use ::service_common::data_plane_addressing as addressing;

/// The IPv4 loopback literal, which the modelled `DomainName` admits (its labels are
/// digits) and which names the interface the core binds its listeners on.
///
/// What is announced when the host this emulator is reached at is one no `DomainName`
/// can carry — a bracketed IPv6 literal, or a name of a single label, neither of which
/// the modelled pattern admits — so the announced value still names this process.
const LOOPBACK_LITERAL: &str = "127.0.0.1";

/// The host this service announces for the request `parts`, on a process served at
/// `served_base` ([`::smithy_server_runtime::OperationContext::endpoint`]): the host this
/// emulator is reached at, normalised to a value the modelled `DomainName` admits.
///
/// Normalised because a `Host` header may be written in any case and may carry the root
/// dot a resolver accepts: the value is lower-cased and the root dot left off, as a host
/// is compared and as the header carries it.
#[must_use]
pub fn announced_host(parts: &::http::request::Parts, served_base: &str) -> String {
    let authority = addressing::announced_bound_emulator_authority(parts, served_base);
    let host = addressing::host_only(&authority)
        .trim_end_matches('.')
        .to_ascii_lowercase();
    match is_domain_name(&host) {
        true => host,
        false => LOOPBACK_LITERAL.to_string(),
    }
}

/// Whether `value` is a name the modelled `DomainName` admits: 1..255 octets of two or
/// more labels, each of at most 63 octets of lowercase letters, digits and inner
/// hyphens (`smithy_query(query="shape", shape="DomainName")`).
///
/// The one reading of that pattern in this crate, so what this service announces and
/// what it accepts are held to one grammar.
#[must_use]
pub fn is_domain_name(value: &str) -> bool {
    let is_label = |label: &str| {
        (1..=63).contains(&label.len())
            && label
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !label.starts_with('-')
            && !label.ends_with('-')
    };
    (1..=255).contains(&value.len())
        && value.split('.').count() >= 2
        && value.split('.').all(is_label)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request `parts` of a call that addressed `host`, as a client writes it.
    fn addressed(host: &str) -> ::http::request::Parts {
        let request = ::http::Request::builder()
            .method("GET")
            .uri("/requester-gateway/rtb-gw-0000000000000001")
            .header(::http::header::HOST, host)
            .body(())
            .expect("build the request");
        request.into_parts().0
    }

    /// RULE: the announced host is the host this emulator is reached at — never a name
    /// derived from it, never a port, and never a name in a zone AWS publishes its own
    /// endpoints in — and it is always a value the modelled `DomainName` admits.
    #[test]
    fn the_announced_host_is_the_host_this_emulator_is_reached_at() {
        let unserved = ::smithy_server_runtime::UNSERVED_URL_BASE;
        // (case, the host the request addressed, the base this process is served at,
        //  the host announced)
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "a client that reached the loopback address",
                "127.0.0.1:9297",
                "https://127.0.0.1:9297",
                "127.0.0.1",
            ),
            (
                "a client that reached the loopback name",
                "localhost:9297",
                "https://127.0.0.1:9297",
                // A single label is no `DomainName`, so the interface it names is
                // announced as the address the core binds.
                LOOPBACK_LITERAL,
            ),
            (
                "a client that reached a name an operator serves this emulator under",
                "emulator.test:39355",
                "https://emulator.test:39355",
                "emulator.test",
            ),
            (
                "a host written in upper case",
                "Emulator.TEST:39355",
                "https://emulator.test:39355",
                "emulator.test",
            ),
            (
                "a host carrying the root dot",
                "emulator.test.:39355",
                "https://emulator.test:39355",
                "emulator.test",
            ),
            (
                "a client that addressed one of AWS's own hosts",
                "rtbfabric.us-west-2.amazonaws.com",
                "https://127.0.0.1:9297",
                // Never the host it addressed: that name is AWS's, not this process's.
                "127.0.0.1",
            ),
            (
                "a client that addressed a host this process does not answer on",
                "gateway.example.com",
                "https://127.0.0.1:9297",
                "127.0.0.1",
            ),
            (
                "a bracketed IPv6 literal",
                "[::1]:9297",
                "https://[::1]:9297",
                LOOPBACK_LITERAL,
            ),
            (
                "an emulator served on no port at all",
                "rtbfabric.us-west-2.amazonaws.com",
                unserved,
                // RFC 6761 reserves `.invalid` against resolution, which is the truth
                // about a process nothing can dial.
                "emulator.invalid",
            ),
        ];
        for (case, host, served_base, want) in rows {
            let announced = announced_host(&addressed(host), served_base);
            assert_eq!(
                announced, *want,
                "case {case:?}: expected {want:?}, got {announced:?}"
            );
            assert!(
                is_domain_name(&announced),
                "case {case:?}: {announced:?} must satisfy the modelled DomainName pattern"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&announced),
                "case {case:?}: {announced:?} must name no endpoint of AWS's own"
            );
            assert!(
                !announced.contains(':'),
                "case {case:?}: expected no port in {announced:?}"
            );
        }
    }

    /// RULE: the modelled `DomainName` admits two or more labels of lowercase letters,
    /// digits and inner hyphens, and nothing else.
    #[test]
    fn the_domain_name_pattern_admits_a_name_of_two_or_more_labels() {
        // (case, the value, whether the pattern admits it)
        let rows: &[(&str, &str, bool)] = &[
            ("a two-label name", "emulator.test", true),
            ("an IPv4 literal", "127.0.0.1", true),
            ("a hyphenated label", "rtb-gw-1.emulator.test", true),
            ("a single label", "localhost", false),
            ("a bracketed IPv6 literal", "[::1]", false),
            ("a host carrying a port", "127.0.0.1:9297", false),
            ("a label in upper case", "Emulator.test", false),
            ("a label ending in a hyphen", "emulator-.test", false),
            ("an empty label", "emulator..test", false),
            ("nothing at all", "", false),
        ];
        for (case, value, want) in rows {
            let admitted = is_domain_name(value);
            assert_eq!(
                admitted, *want,
                "case {case:?}: expected {want:?} for {value:?}, got {admitted:?}"
            );
        }
    }
}
