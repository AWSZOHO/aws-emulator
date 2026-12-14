// SPDX-License-Identifier: CC0-1.0

//! The HOST a REGIONAL custom domain name publishes for the endpoint that serves it — API
//! Gateway's `DomainName$regionalDomainName` and API Gateway V2's
//! `DomainNameConfiguration$ApiGatewayDomainName` — read once for both API Gateway surfaces.
//!
//! RULE: the member is a DNS HOST NAME, not a transport address. "You set up this association
//! by adding a DNS record that points the custom domain name to this regional domain name"
//! (`DomainName$regionalDomainName`), and the record a caller then writes is a `CNAME` or a
//! Route 53 ALIAS, whose target may carry neither a port nor an address literal — so what both
//! surfaces publish is a PORTLESS, MULTI-LABEL name whose parent zone a resolver can be asked
//! for name servers and which those name servers answer: the endpoint's own minted id behind
//! `d-`, the `execute-api` label and the Region the record was created in, written over the zone
//! this emulator may announce a name of its own in ([`announced_zone`],
//! [`minted_regional_endpoint_host`]).
//!
//! An `<address>:<port>` AUTHORITY is NOT a value of this member: it carries a port, its leading
//! labels are numeric, and it lies in no zone at all, so there is no delegating zone to ask and
//! no name server that can answer for it — a caller that does exactly what the member documents
//! cannot even write the record. Neither is a host in the zone AWS publishes its OWN endpoints
//! in: a name under that one resolves nowhere near this process or, worse, at genuine API Gateway
//! infrastructure, so a client handed it leaves the emulated environment carrying the credentials
//! it holds.
//!
//! What the published name STANDS FOR is this emulator's own: the zone it is written in is the
//! one RFC 6761 reserves for the loopback interface the core binds its listeners on
//! ([`crate::data_plane_addressing::LOOPBACK_ZONE`]) unless this emulator is served at a name of
//! its own, so a resolver answers the name with that interface, and the owning service records
//! the name as a plane it answers for ([`crate::published_data_planes`], which is where Route 53
//! reads what an alias or a `CNAME` pointed at the value resolves to). The PORT the per-record
//! socket landed on travels out of band — the control plane is where a client of this machine
//! reads it, exactly as DNS carries an address and never a port.
//!
//! Both API Gateway surfaces compose their value here, so the two cannot drift:
//! `service_com_amazonaws_apigateway_backplanecontrolservice` for
//! `DomainName$regionalDomainName` and `service_com_amazonaws_apigatewayv2_apigatewayv2` for
//! `DomainNameConfiguration$ApiGatewayDomainName`.

use crate::data_plane_addressing as addressing;

/// The host this emulator is reached at as a NAME, which is the ZONE a published endpoint name
/// is written under ([`announced_zone`]) — for the request that MINTS the record, which stores
/// the composed name, so every later read of that record reports the same one.
///
/// The host this emulator is reached at, read through [`endpoint_host_reached_at`] from the
/// address this request STATED and the address this emulator is SERVED at: the one host a client
/// that resolved the caller's own DNS record and dialled it arrives at, and the host every custom
/// domain name of the account is answered on.
#[must_use]
pub fn served_endpoint_host(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    let base = ctx.endpoint();
    endpoint_host_reached_at(
        addressing::reached_emulator_endpoint_of_parts(ctx.parts()).as_deref(),
        addressing::served_endpoint_authority(base.as_str()).as_deref(),
    )
}

/// The host this emulator is reached at as a NAME: `reached` is the `host[:port]` the request
/// STATED it reached this emulator at (`None` for a request that stated none of its own), and
/// `served` the address this emulator is served at (`None` for one served on no port at all,
/// which is an in-process router).
///
/// The stated address is taken only where this emulator really ANSWERS there
/// ([`answers_at_the_stated_address`]) — a `Host` is the CLIENT's statement, and the value is
/// published to every later reader of the record, so a host a caller merely stated must not
/// become the host those readers are sent to. Otherwise the address this emulator is served at
/// is, and an emulator served at none binds every listener it opens on the loopback interface, so
/// the name RFC 6761 reserves for that interface is what such a record publishes.
///
/// Which NAME an address gives is the tree's one reading of it
/// ([`addressing::announced_zone_of_authority`]): the host's own name where it is a name, and the
/// loopback name — which a resolver answers with the interface the core binds its listeners on —
/// where it is an address, where it is a host AWS publishes its own endpoints at, or where there
/// is no address at all ([`addressing::LOOPBACK_ZONE`]).
#[must_use]
pub fn endpoint_host_reached_at(reached: Option<&str>, served: Option<&str>) -> String {
    let answering = reached
        .filter(|reached| answers_at_the_stated_address(reached, served))
        .or(served);
    match answering {
        Some(authority) => addressing::announced_zone_of_authority(authority),
        None => addressing::LOOPBACK_ZONE.to_string(),
    }
}

/// Whether this emulator answers at `reached`, the address a request STATED: the loopback
/// interface its listeners are bound on
/// ([`addressing::names_the_loopback_interface`], which is what a client configured with one
/// local endpoint URL dials), or the very host it is SERVED at — the two addresses that are this
/// emulator's own however a client spelled them.
///
/// Anything else a request may state is a host of the CALLER's choosing, which this emulator
/// answers nothing at: publishing one would hand the next reader of the record a host the caller
/// picked, and bound the set of hosts this service records as its own to what callers send.
fn answers_at_the_stated_address(reached: &str, served: Option<&str>) -> bool {
    if addressing::names_the_loopback_interface(reached) {
        return true;
    }
    served.is_some_and(|served| {
        addressing::host_only(served).eq_ignore_ascii_case(addressing::host_only(reached))
    })
}

/// The DNS ZONE this emulator announces a name of its own in, for the request in `ctx` — which
/// is [`endpoint_host_reached_at`] read as a zone to write labels UNDER.
///
/// The zone BOTH API Gateway surfaces write a regional endpoint's host name under
/// ([`minted_regional_endpoint_host`]): a resolver answers a name in it with the interface the
/// core binds its listeners on, which is the address the published name stands for.
#[must_use]
pub fn announced_zone(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    served_endpoint_host(ctx)
}

/// The host a regional custom domain name publishes for the endpoint that serves it: the
/// `d-<id>.execute-api.<region>` labels AWS gives that endpoint, written over `zone`
/// ([`announced_zone`]), with `endpoint_id` the id the owning service minted and stored for the
/// record.
///
/// THE composer for both surfaces, so one record's `DomainName$regionalDomainName` and another's
/// `DomainNameConfiguration$ApiGatewayDomainName` are values of one shape. The endpoint's own
/// label and the Region are folded to single DNS labels ([`addressing::dns_label`]) because they
/// become ones — the id WITH its prefix, so the label a resolver is asked for stays one it
/// admits — and the name carries no port: the socket the record is served on is the ADDRESS this
/// name stands for, and its port is read from the control plane.
///
/// The zone is read the same way, by [`written_under`], so the value is a DNS name whatever the
/// caller derived the zone from: an authority, an address or nothing at all is a zone this
/// emulator may announce in before any label is written over it, and never a part of the host
/// published. A part that folds to NO label at all is written as none rather than as an empty
/// one, because a name carrying an empty label is one no resolver admits — so what is published
/// is a portless name of at least the `execute-api` label and the zone holding it, whatever the
/// owning service derived its parts from.
#[must_use]
pub fn minted_regional_endpoint_host(endpoint_id: &str, region: &str, zone: &str) -> String {
    let endpoint = addressing::dns_label(&format!("{ENDPOINT_LABEL_PREFIX}{endpoint_id}"));
    let region = addressing::dns_label(region);
    let zone = written_under(zone);
    [endpoint.as_str(), ENDPOINT_LABEL, region.as_str(), zone.as_str()]
        .into_iter()
        .filter(|label| !label.is_empty())
        .collect::<Vec<&str>>()
        .join(".")
}

/// The ZONE labels are written over, read from the value a caller derived for it
/// ([`announced_zone`]) — the tree's one reading of which zone this emulator may announce a name
/// of its own in ([`addressing::announced_zone_of_authority`]), applied to the ROOTLESS spelling
/// of that value, because a zone written under is named by its labels and the root is not one of
/// them.
///
/// The composition is TOTAL in its zone: whatever a caller hands it — an authority carrying a
/// port, an address literal, a host AWS publishes its own endpoints at, or no value at all — is
/// read as a zone of this emulator's own before a label is written over it, so the host published
/// is a PORTLESS, MULTI-LABEL name in every case. That is what the member is for: a caller asks
/// the zone HOLDING the name for its name servers and then asks those servers for the host, and a
/// value with no zone part has neither to offer, so it is not a value of this member whatever
/// derivation produced it.
fn written_under(zone: &str) -> String {
    addressing::announced_zone_of_authority(zone.trim().trim_end_matches('.'))
}

/// What API Gateway writes a regional endpoint's own id behind, in the first label of the host it
/// publishes for it (`d-<id>.execute-api.<region>.amazonaws.com`).
const ENDPOINT_LABEL_PREFIX: &str = "d-";

/// The label API Gateway writes an endpoint host under, in front of the Region
/// (`Api$ApiEndpoint`, `{api-id}.execute-api.{region}.amazonaws.com`).
pub const ENDPOINT_LABEL: &str = "execute-api";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: whatever value a caller derived for the zone, the host published is a PORTLESS,
    /// MULTI-LABEL DNS name whose parent zone can be asked for name servers — so the zone is
    /// read as one this emulator may announce in before any label is written over it, and a
    /// derivation that yields an authority, an address or nothing at all never reaches the
    /// member.
    ///
    /// The rows span what that reading generalises over: a derivation that yielded nothing, one
    /// that yielded an `<address>:<port>` authority, the loopback name with and without a port, a
    /// bracketed IPv6 literal, an IPv6 literal carrying a zone id, a host AWS publishes its own
    /// endpoints at, and the name an operator serves this emulator under — written plainly, with
    /// the root dot, in capitals and carrying the port it is served on.
    #[test]
    fn a_published_endpoint_host_has_a_parent_zone_whatever_the_zone_was_derived_from() {
        // (case, the value derived for the zone, the zone the name is written under)
        let rows: &[(&str, &str, &str)] = &[
            ("a derivation that yielded nothing", "", addressing::LOOPBACK_ZONE),
            (
                "a derivation that yielded an address and a port",
                "127.0.0.1:39675",
                addressing::LOOPBACK_ZONE,
            ),
            (
                "the loopback name carrying the port it is served on",
                "localhost:9297",
                addressing::LOOPBACK_ZONE,
            ),
            (
                "a bracketed IPv6 literal",
                "[::1]:9297",
                addressing::LOOPBACK_ZONE,
            ),
            (
                "an IPv6 literal carrying a zone id",
                "[fe80::1%eth0]:9297",
                addressing::LOOPBACK_ZONE,
            ),
            (
                "a host AWS publishes its own endpoints at",
                "apigateway.us-west-2.amazonaws.com",
                addressing::LOOPBACK_ZONE,
            ),
            (
                "the name an operator serves this emulator under",
                "emulator.example.test",
                "emulator.example.test",
            ),
            (
                "that name spelled with the root",
                "emulator.example.test.",
                "emulator.example.test",
            ),
            (
                "that name in capitals, carrying the port it is served on",
                "EMULATOR.Example.Test:8443",
                "emulator.example.test",
            ),
        ];
        for (case, derived, zone) in rows {
            let published = minted_regional_endpoint_host("a1b2c3d4e5", "us-west-2", derived);
            assert_eq!(
                published,
                format!("d-a1b2c3d4e5.{ENDPOINT_LABEL}.us-west-2.{zone}"),
                "case {case:?}: expected the labels written over {zone:?}, got {published:?}"
            );
            assert!(
                !published.contains(':'),
                "case {case:?}: a published domain name carries no port, got {published:?}"
            );
            assert!(
                published.parse::<::std::net::IpAddr>().is_err(),
                "case {case:?}: a published domain name is no address literal, got {published:?}"
            );
            // The leg a dotless or port-carrying value dies on: the zone HOLDING the name, which
            // is what a caller asks for name servers before pointing a record of its own at it.
            let parent = published
                .split_once('.')
                .map(|(_label, parent)| parent.to_string())
                .unwrap_or_default();
            let labels: Vec<&str> = parent.split('.').collect();
            assert!(
                labels.len() >= 2
                    && labels.iter().all(|label| !label.is_empty()
                        && label.len() <= addressing::MAX_DNS_LABEL_LENGTH),
                "case {case:?}: expected a parent zone whose name servers can be asked for the \
                 host, got {parent:?}"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&published),
                "case {case:?}: a published domain name is never a host AWS publishes its own \
                 endpoints at, got {published:?}"
            );
        }
    }

    /// RULE (the same composition, where a PART of it folds to no label): a part carrying no
    /// character a DNS label holds is written as no label rather than as an empty one, so the
    /// host published stays a name a resolver admits — every label non-empty — instead of
    /// carrying a hole between two dots.
    ///
    /// The rows span which part can fold away: the Region, which can; the endpoint's own id,
    /// which cannot, because the prefix it is written behind is a label of its own; and both at
    /// once.
    #[test]
    fn a_part_that_folds_to_no_label_is_written_as_no_label() {
        // (case, the minted endpoint id, the Region, the name published)
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "a Region that folds to no label",
                "a1b2c3d4e5",
                "___",
                "d-a1b2c3d4e5.execute-api.localhost",
            ),
            (
                "an endpoint id that folds to no label of its own",
                "___",
                "us-west-2",
                "d.execute-api.us-west-2.localhost",
            ),
            ("both of them", "", "___", "d.execute-api.localhost"),
        ];
        for (case, endpoint_id, region, expected) in rows {
            let published =
                minted_regional_endpoint_host(endpoint_id, region, addressing::LOOPBACK_ZONE);
            assert_eq!(
                published, *expected,
                "case {case:?}: expected {expected:?}, got {published:?}"
            );
            assert!(
                published.split('.').all(|label| !label.is_empty()
                    && label.len() <= addressing::MAX_DNS_LABEL_LENGTH),
                "case {case:?}: expected every label to be one a resolver admits, got \
                 {published:?}"
            );
        }
    }

    /// RULE: the host a regional custom domain name publishes is a PORTLESS, MULTI-LABEL DNS
    /// name in the zone this emulator announces its own names in — never an authority with a
    /// port, never an address literal, and never a host AWS publishes its own endpoints at — so
    /// the zone holding it can be asked for its name servers and those name servers answer it.
    ///
    /// The rows span what the composition generalises over: the minted endpoint id (a plain one,
    /// one carrying characters no DNS label holds, one longer than a label may be), the Region
    /// (one carrying a digit, one spelled in capitals), and the zone the name is written under
    /// (the loopback zone an emulator reached at an address announces in, and the name an
    /// emulator served at one of its own announces in).
    #[test]
    fn a_published_endpoint_host_is_a_portless_name_in_the_announced_zone() {
        // (case, the minted endpoint id, the Region, the announced zone, the name published)
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "a record of an emulator reached at an address",
                "a1b2c3d4e5",
                "us-west-2",
                addressing::LOOPBACK_ZONE,
                "d-a1b2c3d4e5.execute-api.us-west-2.localhost",
            ),
            (
                "a Region whose name carries a digit, in capitals",
                "0123456789",
                "AP-SOUTHEAST-4",
                addressing::LOOPBACK_ZONE,
                "d-0123456789.execute-api.ap-southeast-4.localhost",
            ),
            (
                "an id carrying characters no DNS label holds",
                "id_with.separators:9999",
                "eu-west-3",
                addressing::LOOPBACK_ZONE,
                "d-id-with-separators-9999.execute-api.eu-west-3.localhost",
            ),
            (
                "an id longer than one label may be",
                // 64 characters, one past the longest label RFC 1035 admits.
                "0123456789012345678901234567890123456789012345678901234567890123",
                "us-east-1",
                addressing::LOOPBACK_ZONE,
                "d-0123456789012345678901234567890123456789012345678901234567890\
                 .execute-api.us-east-1.localhost",
            ),
            (
                "a record of an emulator served at a name of its own",
                "a1b2c3d4e5",
                "us-east-1",
                "emulator.example.test",
                "d-a1b2c3d4e5.execute-api.us-east-1.emulator.example.test",
            ),
        ];
        for (case, endpoint_id, region, zone, expected) in rows {
            let published = minted_regional_endpoint_host(endpoint_id, region, zone);
            assert_eq!(
                published, *expected,
                "case {case:?}: expected {expected:?}, got {published:?}"
            );
            assert!(
                !published.contains(':'),
                "case {case:?}: a published domain name carries no port, got {published:?}"
            );
            assert!(
                published.parse::<::std::net::IpAddr>().is_err(),
                "case {case:?}: a published domain name is no address literal, got {published:?}"
            );
            let labels: Vec<&str> = published.split('.').collect();
            assert!(
                labels.len() >= 4 && labels.iter().all(|label| !label.is_empty()),
                "case {case:?}: expected a multi-label name whose parent zone can be asked for \
                 its name servers, got {published:?}"
            );
            assert!(
                labels
                    .iter()
                    .all(|label| label.len() <= addressing::MAX_DNS_LABEL_LENGTH),
                "case {case:?}: expected every label to be one a resolver admits, got \
                 {published:?}"
            );
            let parent = published
                .split_once('.')
                .map(|(_label, parent)| parent.to_string())
                .unwrap_or_default();
            assert_eq!(
                parent,
                format!("execute-api.{}.{zone}", addressing::dns_label(region)),
                "case {case:?}: expected the zone the name is written under, got {parent:?}"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&published),
                "case {case:?}: a published domain name is never a host AWS publishes its own \
                 endpoints at, got {published:?}"
            );
        }
    }

    /// RULE: the host a record with no socket of its own falls back to publishing is a host this
    /// emulator is reached at, as a name, with no port — a host this emulator itself answers on,
    /// and never one of AWS's own nor one a caller merely stated.
    ///
    /// The rows span what the reading generalises over: the address a request stated it reached
    /// this emulator at (a loopback address, an IPv6 literal, a loopback name, the very host this
    /// emulator is served at, a host AWS publishes its own endpoints at, a host of the CALLER's
    /// choosing), whether that address carried a port, whether this emulator is served at an
    /// address of its own at all, and a request that stated no address.
    #[test]
    fn the_published_host_is_a_host_this_emulator_is_reached_at() {
        // (case, the address the request stated, the address this emulator is served at, the
        // host published)
        let rows: &[(&str, Option<&str>, Option<&str>, &str)] = &[
            (
                "an emulator reached at a loopback address",
                Some("127.0.0.1:9297"),
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "an emulator reached at an IPv6 loopback literal",
                Some("[::1]:9297"),
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "an emulator reached at the loopback name itself",
                Some("localhost:9297"),
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "an emulator reached at the name it is served at",
                Some("emulator.example.test:8443"),
                Some("emulator.example.test:8443"),
                "emulator.example.test",
            ),
            (
                "an emulator reached at the name it is served at, carrying no port",
                Some("emulator.example.test"),
                Some("emulator.example.test:8443"),
                "emulator.example.test",
            ),
            (
                "a request that addressed a host AWS publishes its own endpoints at",
                Some("apigateway.us-west-2.amazonaws.com"),
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "a request stating a host of the caller's own choosing",
                Some("localhost.chosen-by-the-caller.test"),
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "a request stating a host of the caller's own choosing, on an emulator served at \
                 a name",
                Some("localhost.chosen-by-the-caller.test"),
                Some("emulator.example.test:8443"),
                "emulator.example.test",
            ),
            (
                "a request that stated no address, on an emulator served at one",
                None,
                Some("127.0.0.1:9297"),
                "localhost",
            ),
            (
                "a request that stated no address, on an emulator served at none",
                None,
                None,
                "localhost",
            ),
        ];
        for (case, reached, served, expected) in rows {
            let published = endpoint_host_reached_at(*reached, *served);
            assert_eq!(
                published, *expected,
                "case {case:?}: expected {expected:?}, got {published:?}"
            );
            assert!(
                !published.contains(':'),
                "case {case:?}: a published domain name carries no port, got {published:?}"
            );
            assert!(
                published.parse::<::std::net::IpAddr>().is_err(),
                "case {case:?}: a published domain name is no address literal, got {published:?}"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&published),
                "case {case:?}: a published domain name is never a host AWS publishes its own \
                 endpoints at, got {published:?}"
            );
            assert!(
                addressing::names_the_loopback_interface(&published)
                    || served.is_some_and(|served| {
                        addressing::host_only(served).eq_ignore_ascii_case(&published)
                    }),
                "case {case:?}: a published domain name is a host this emulator answers on — the \
                 loopback interface or the address it is served at ({served:?}) — got \
                 {published:?}"
            );
        }
    }
}
