// SPDX-License-Identifier: CC0-1.0

//! What the NETWORK a request arrived over answers in a policy decision: the address the
//! request was made from, under the global condition key a clause about the requester's
//! network is decided against.
//!
//! "`aws:SourceIp` — the requester's IP address" (AWS General Reference, *Global condition
//! context keys*) is a fact of the CONNECTION rather than of anything the request's own
//! parameters say, and a clause over it is what confines a trust policy's grant to a set of
//! addresses — the role an administrator lets a federated client assume only from the
//! office network, which is the documented way to bind a role session to where its caller
//! is. Every mint this service decides therefore ANSWERS the key, which is what makes such a
//! clause DECIDE a request rather than stay undecided and withhold the grant from everybody.
//!
//! The value is the one every other plane of this emulator reads for the same key: the
//! address the request states it was forwarded FOR, and otherwise the loopback host every
//! connection to this emulator's API is made from. A call another service of this emulator
//! makes on a caller's behalf is a request of its OWN, arriving over its own connection, so
//! what it answers here is that connection's address and never the original caller's.

/// The condition key carrying the address the request was made from: "`aws:SourceIp` — the
/// requester's IP address", compared under IAM's `IpAddress` / `NotIpAddress` operators,
/// which read both sides as addresses so a clause stating a CIDR block holds for every
/// address inside it.
pub const SOURCE_IP_KEY: &str = "aws:SourceIp";

/// The condition keys the CONNECTION a request arrived over answers for, as the policy
/// evaluator needs them: the keys whose absence from [`network_conditions`] would mean the
/// request carries no such value rather than this service not knowing the key.
///
/// The address is known for every request — a connection that stated no forwarded hop came
/// from the loopback host — so publishing it is what lets the `Null` and negated spellings of
/// a network clause decide too.
pub const PUBLISHED_NETWORK_CONDITION_KEYS: &[&str] = &[SOURCE_IP_KEY];

/// The header a request states the address it was forwarded FOR in, whose FIRST entry is the
/// client's own — the same reading every other service in this tree takes of a request's
/// source address.
const FORWARDED_FOR_HEADER: &str = "x-forwarded-for";

/// The address a request carries when nothing stated the hop it was forwarded for: this
/// emulator serves its API over the loopback interface, so a connection that reached it came
/// from the local host.
const LOOPBACK_SOURCE_ADDRESS: &str = "127.0.0.1";

/// The address a request stating `forwarded_for` as the hops it travelled was made from.
///
/// The FIRST entry of the chain is the client's own, and it is read only where it IS an
/// address: a value naming none states no address the request could have been made from, so
/// it reads as the loopback host — which also bounds the answer to one parsed address however
/// long a header the transport accepted.
#[must_use]
pub fn stated_source_address(forwarded_for: Option<&str>) -> String {
    forwarded_for
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .and_then(|address| address.parse::<::std::net::IpAddr>().ok())
        .map_or_else(
            || LOOPBACK_SOURCE_ADDRESS.to_string(),
            |address| address.to_string(),
        )
}

/// The address the request `parts` was made from, as [`SOURCE_IP_KEY`] carries it.
#[must_use]
pub fn source_address(parts: &::http::request::Parts) -> String {
    stated_source_address(
        parts
            .headers
            .get(FORWARDED_FOR_HEADER)
            .and_then(|value| value.to_str().ok()),
    )
}

/// What the request `parts`'s own network answers in a condition context: one pair, under the
/// key this service publishes it as ([`SOURCE_IP_KEY`]).
///
/// ONE place, so every decision taken about one request — the assume itself and each
/// additional grant a mint needs beside it — is decided against one reading of the connection
/// it arrived on.
#[must_use]
pub fn network_conditions(parts: &::http::request::Parts) -> Vec<(String, String)> {
    vec![(SOURCE_IP_KEY.to_string(), source_address(parts))]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the address a decision is taken against is the first hop the request states it
    /// was forwarded for, and the loopback host when it states none this service can read.
    ///
    /// The rows differ along what the request states: nothing, one address, a chain, a chain
    /// written with spaces, an IPv6 address and a value that names no address at all.
    #[test]
    fn the_decided_address_is_the_one_the_request_was_made_from() {
        let rows: [(&str, Option<&str>, &str); 6] = [
            (
                "a request that states no hop",
                None,
                LOOPBACK_SOURCE_ADDRESS,
            ),
            ("one stated address", Some("198.51.100.7"), "198.51.100.7"),
            (
                "a chain, whose first entry is the client's own",
                Some("198.51.100.7,203.0.113.9"),
                "198.51.100.7",
            ),
            (
                "a chain written with spaces",
                Some(" 192.0.2.10 , 203.0.113.9 "),
                "192.0.2.10",
            ),
            ("an IPv6 address", Some("2001:db8::1"), "2001:db8::1"),
            (
                "a value that names no address",
                Some("not-an-address"),
                LOOPBACK_SOURCE_ADDRESS,
            ),
        ];
        for (case, forwarded_for, expected) in rows {
            let stated = stated_source_address(forwarded_for);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the decision taken against {expected:?}, got {stated:?}"
            );
            let mut request = ::http::Request::builder().uri("/");
            if let Some(value) = forwarded_for {
                request = request.header(FORWARDED_FOR_HEADER, value);
            }
            let (parts, ()) = request
                .body(())
                .expect("a well-formed request")
                .into_parts();
            assert_eq!(
                network_conditions(&parts),
                vec![(SOURCE_IP_KEY.to_string(), expected.to_string())],
                "case {case:?}: expected one pair under {SOURCE_IP_KEY} holding {expected:?}"
            );
        }
    }
}
