// SPDX-License-Identifier: CC0-1.0

//! Where a license endpoint is ANNOUNCED: the `dnsName` a read of one reports.
//!
//! `GetLicenseEndpointResponse$dnsName` is "the DNS name" of a license endpoint — not a
//! label a client only reads, but a host it then DIALS to reach the licence plane. So it
//! may not name anything outside this emulator: a name in a zone Amazon Web Services
//! publishes its own endpoints in
//! ([`addressing::AWS_ENDPOINT_DNS_SUFFIXES`]) resolves nowhere near this process or,
//! worse, at genuine infrastructure, so a client handed one leaves the emulated
//! environment carrying the credentials it holds and reaches no endpoint at all.
//!
//! The member therefore carries the host of the ONE endpoint this process answers its whole
//! surface at ([`addressing::announced_dns_host`], the workspace's one reading of that
//! question). Nothing in this process answers for a SUB-NAME of that host — a resolver
//! answers the single name RFC 6761 reserves for the loopback interface and not labels
//! prepended to it, and a zone an operator serves this emulator under answers for that host
//! and not for sub-names of it — so no label of the endpoint's own, of the VPC endpoint it
//! would be served through or of the Region is prepended to it. WHICH endpoint a reply is
//! about travels where it can: in the request's own `licenseEndpointId`, and in the
//! endpoint's ARN beside this member.

use ::service_common::data_plane_addressing as addressing;

/// The DNS name a read reports for a license endpoint, for the emulator whose own endpoint
/// is `served_base`: the host of the one endpoint this process answers on, with no port and
/// no path, so a client resolves it and reaches this emulator.
///
/// What it is read from is the tree's one statement of where this emulator answers
/// ([`::smithy_server_runtime::OperationContext::endpoint`], "the base URL a later request
/// addresses… Callers send normally signed requests to it"), through the workspace's one
/// reading of which host of it may be announced ([`addressing::announced_dns_host`]): an
/// emulator served on no endpoint at all, one reached at a wildcard address naming no one
/// interface, at a bracketed IPv6 literal no hostname member can carry, or at a host of
/// Amazon Web Services' own, announces the loopback zone instead
/// ([`addressing::LOOPBACK_ZONE`]) — the interface the core binds its listeners on, and the
/// only name left that leads back here.
///
/// Nothing of a REQUEST moves the answer: where this emulator is served is a property of the
/// PROCESS and not of the host a request happened to carry, so two reads of one endpoint
/// report one name.
#[must_use]
pub fn license_endpoint_dns_name(served_base: &str) -> String {
    addressing::announced_dns_host(served_base)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the announced name is the host this emulator is served at, whatever form its
    /// endpoint takes — never a port, a scheme, a host no hostname member can carry, a host
    /// Amazon Web Services publishes its own endpoints at, or a label of a resource's own.
    ///
    /// The rows span the forms an endpoint base takes: a loopback literal with a port, a
    /// name with another port, a name with no port, a routable address, a wildcard address
    /// (which names no one interface), a bracketed IPv6 literal (which no hostname member can
    /// carry), the base of an emulator served on no port at all, and a base in a zone Amazon
    /// Web Services serves.
    #[test]
    fn the_dns_name_is_the_host_this_emulator_is_served_at() {
        let loopback = addressing::LOOPBACK_ZONE;
        // (case, the base this emulator is served at, the host it announces)
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", "127.0.0.1"),
            ("a name with a port", "https://localhost:39355", "localhost"),
            ("a name with no port", "https://emulator-host", "emulator-host"),
            (
                "a name an operator serves it under",
                "https://emulator.test:39355",
                "emulator.test",
            ),
            ("a routable address", "https://198.51.100.7:8443", "198.51.100.7"),
            ("a wildcard address", "https://0.0.0.0:9297", loopback),
            ("a bracketed IPv6 literal", "https://[::1]:8443", loopback),
            (
                "an emulator served on no port",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                loopback,
            ),
            (
                "a base in a zone Amazon Web Services serves",
                "https://deadline.us-west-2.amazonaws.com",
                loopback,
            ),
        ];

        for (case, base, want) in rows {
            let announced = license_endpoint_dns_name(base);
            assert_eq!(
                announced, *want,
                "case {case:?}: expected {want:?}, got {announced:?}"
            );
            assert!(
                addressing::is_announceable_host(&announced),
                "case {case:?}: {announced:?} must be an address a client can dial"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&announced),
                "case {case:?}: {announced:?} must name no endpoint of Amazon Web Services' own"
            );
            // No endpoint of this emulator's is a label of the announced host: the value is
            // the address this PROCESS answers at, which is the only thing a resolver leads
            // back here.
            for license_endpoint_id in [
                "le-0123456789abcdef0123456789abcdef",
                "le-fedcba9876543210fedcba9876543210",
            ] {
                assert!(
                    !announced.contains(license_endpoint_id),
                    "case {case:?}: {announced:?} must carry no endpoint label \
                     ({license_endpoint_id:?})"
                );
            }
        }
    }

    /// RULE: two reads of one emulator report one name, and the name depends on nothing of
    /// the endpoint or the Region a call names.
    #[test]
    fn one_emulator_announces_one_name_for_every_endpoint() {
        let base = "https://127.0.0.1:9297";
        let first = license_endpoint_dns_name(base);
        let again = license_endpoint_dns_name(base);
        assert_eq!(
            first, again,
            "expected one announced name for one emulator, got {first:?} then {again:?}"
        );
    }
}
