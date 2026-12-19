// SPDX-License-Identifier: CC0-1.0

//! The four ADDRESSES every stage this service reports announces — the event channel a
//! client subscribes to and the three real-time endpoints it publishes on — built here and
//! nowhere else, so every operation that projects a `Stage` announces the same set.
//!
//! All four name THIS emulator, because this emulator is the only thing serving the stage.
//! `StageEndpoints` is "Summary information about various endpoints for a stage. We
//! recommend that you cache these values at stage creation", and each member is an address
//! a client then DIALS — "the endpoint to be used for IVS real-time streaming using the
//! WHIP protocol", the RTMP and RTMPS endpoints beside it, and the events endpoint
//! (`smithy_query(query="shape",shape="StageEndpoints")`). A client does exactly what the
//! member says: it caches the value and connects to it.
//!
//! RULE: a member a service fills with the address of a data plane a client DIALS WITH ITS
//! OWN WIRE PROTOCOL announces that plane as a DNS NAME — a host a client RESOLVES and then
//! dials — and never as the bare address LITERAL of the interface the answering socket
//! happens to be bound on. A client does not hold such a value as an opaque string: an
//! encoder completes `rtmps://<endpoint><ingest key>` over TLS, where a literal can be
//! carried in no `server_name` extension and matched against no certificate, and an encoder,
//! console or UI that validates its ingest-server field as a host name refuses a literal
//! before it dials at all; a WHIP publisher POSTs its offer to the announced `https` endpoint
//! and verifies that host the same way. So the HOST of each such member is composed, per
//! member, out of three parts ([`announced_stage_endpoints`]):
//!
//! * the labels that name the PLANE answering that member, which is what makes a
//!   contribution address and a WHIP address two different names rather than one —
//!   [`CONTRIBUTE_PLANE_LABELS`] for the two contribution endpoints and
//!   [`WHIP_PLANE_LABELS`] for the WHIP endpoint;
//! * this DEPLOYMENT's own label ([`deployment_label`]) — the account every resource of this
//!   emulator is minted under, so one deployment announces one pair of contribution and WHIP
//!   names and two deployments announce their own;
//! * the ZONE this emulator may announce a name of its own in ([`announced_zone`]), read off
//!   the address the plane ANSWERING that member is reached at: the name an operator serves
//!   that address under where it is a name, and otherwise the zone RFC 6761 reserves for the
//!   LOOPBACK interface the core binds its listeners on — which is the zone whose names a
//!   resolver answers with that interface, so the composed name leads back to the socket that
//!   answers it rather than to a host of anyone else's. The zone is never one AWS publishes
//!   its own endpoints in: a client that resolved such a name would leave the emulated
//!   environment carrying the credentials it holds and reach no stage of this emulator at
//!   all.
//!
//! The EVENTS endpoint is the one member left as the `host[:port]` its caller reached this
//! emulator at ([`announced_authority`]). An SDK opens that channel back to the endpoint it
//! is already talking to — the one address it has demonstrably routed to — and the recorded
//! form of that member names one shared events host carrying no part of the deployment, so
//! there is nothing of this deployment to compose a name of its own from.
//!
//! The PORT each value carries is the one the plane behind that name really listens on,
//! because a name is only half of an address and an address nothing answers on is the one
//! thing a member whose whole purpose is to be dialed may not carry. That splits the four in
//! two, by WHICH socket of this deployment answers them:
//!
//! * the event channel and the WHIP endpoint are answered at this emulator's own front door,
//!   so they carry the port their caller reached it on ([`announced_authority`]);
//! * the two CONTRIBUTION endpoints are dialed by an ENCODER speaking RTMP, which the front
//!   door does not serve, so both carry the port this deployment's own contribution plane
//!   answers that protocol on ([`super::ingest_plane`], whose socket the core assigns). A
//!   deployment that could open no such plane announces neither member.
//!
//! A client inside this process resolves the composed name through the register of the planes
//! this emulator serves rather than through a resolver of the host's
//! ([`::service_common::dialable_data_planes::DialablePlanes::dialable`], which resolves every
//! spelling of the loopback interface — the names under its reserved zone included — against
//! the socket the core opened on it), so the announced value reaches the contribution plane
//! as it stands.
//!
//! What stays fixed beside the host is each member's PROTOCOL: the scheme a client parses out
//! of the value (`wss`, `https`, `rtmp`, `rtmps`) and the path that protocol dials under the
//! host — the event channel and the WHIP endpoint are dialed at the host itself, while an
//! RTMP or RTMPS contribution dials the application path both carry. Nothing of the stage's
//! own identity is in any of them: which stage a connection joins is carried by the
//! participant token the client presents on the WHIP and events endpoints (its audience is
//! the stage's ARN) and by the ingest key an encoder authenticates with on the two
//! contribution endpoints, which is why the model's four endpoints are a summary a client
//! may cache and reuse.
//!
//! All four are therefore composed at PROJECTION time, per request
//! ([`announced_stage_endpoints`]), and none is stored: a stage reached through one
//! addressing is never answered another addressing's, and a read composes the values without
//! writing anything.
//!
//! Nothing here is ever CONNECTED to. This module formats strings into a response and holds
//! no outbound client, socket or resolver; every address it composes names this process's
//! own inbound addresses — the port the request was answered on, and the socket the core
//! bound for the contribution plane — so no value it reports leads off this machine.

use crate::ops::types::StageEndpoints;

/// The application an RTMP or RTMPS contribution dials under the host, which is the path
/// both of those endpoints carry — the application name an encoder appends its stream key
/// to.
const CONTRIBUTE_APPLICATION_PATH: &str = "/app/";

/// The labels that name the CONTRIBUTION plane in the host of the two endpoints an encoder
/// publishes to, as the recorded form of those members spells them — the contribution host
/// of a stage is a name of its own, distinct from the subscriber hosts beside it.
const CONTRIBUTE_PLANE_LABELS: &str = "global-contribute";

/// The labels that name the WHIP plane in the host of the endpoint a WHIP publisher POSTs
/// its offer to, as the recorded form of that member spells them.
const WHIP_PLANE_LABELS: &str = "global-bm.whip";

/// The four endpoints every stage of this deployment announces, as this service reports
/// them to the request in `ctx`, contributed to on the plane open at `contribute`.
///
/// Every operation that answers a `Stage` runs it through this, so the create, the read and
/// the update all announce one set — which is what the model's "cache these values at stage
/// creation" depends on.
///
/// Each value is `<scheme>://<name>[:<port>]<path>`, with the name composed for the plane
/// that answers that member and the port that plane listens on (the module's RULE).
///
/// `contribute` is the `host:port` this deployment's contribution plane answers RTMP and
/// RTMPS on ([`super::contribute_authority`]), or `None` for a deployment that could open
/// none — and then the stage announces no contribution address at all, for either member,
/// because an address nothing answers on is the one thing a member whose whole purpose is
/// to be dialed may not carry.
#[must_use]
pub fn announced_stage_endpoints(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    contribute: Option<&str>,
) -> StageEndpoints {
    let reached = announced_authority(ctx);
    // Each announced NAME is composed in the zone of the address the plane ANSWERING that
    // member is reached at: the front door for the WHIP endpoint, which carries its port too,
    // and the contribution socket for the two endpoints an encoder dials. The event channel
    // is the one member announced as the address its caller reached, which is where an SDK
    // opens it.
    let whip = announced_plane_authority(&announced_whip_host(&announced_zone(&reached)), &reached);
    let contribute = contribute.map(|plane| {
        announced_plane_authority(&announced_contribute_host(&announced_zone(plane)), plane)
    });
    StageEndpoints {
        events: Some(format!("wss://{reached}")),
        whip: Some(format!("https://{whip}")),
        rtmp: contribute
            .as_ref()
            .map(|plane| format!("rtmp://{plane}{CONTRIBUTE_APPLICATION_PATH}")),
        rtmps: contribute
            .as_ref()
            .map(|plane| format!("rtmps://{plane}{CONTRIBUTE_APPLICATION_PATH}")),
    }
}

/// The DNS zone a name announced for the plane reached at the `host[:port]` `reached` is
/// composed in — the workspace's one reading of that question
/// ([`::service_common::data_plane_addressing::announced_zone_of_authority`]): that host's
/// own name where it is a name, and the zone RFC 6761 reserves for the loopback interface
/// where it is an address literal, names no host at all, or is a host AWS publishes its own
/// endpoints at.
///
/// Read per PLANE, off the address that plane is reached at, so a name leads back to the
/// interface that answers it: the front door for the subscriber members, the contribution
/// socket for the two members an encoder dials.
#[must_use]
pub fn announced_zone(reached: &str) -> String {
    ::service_common::data_plane_addressing::announced_zone_of_authority(reached)
}

/// The host this deployment's CONTRIBUTION plane is announced at in the zone `zone`:
/// `<deployment>.global-contribute.<zone>`, the name both the `rtmp` and the `rtmps` member
/// carry.
#[must_use]
pub fn announced_contribute_host(zone: &str) -> String {
    announced_plane_host(CONTRIBUTE_PLANE_LABELS, zone)
}

/// The host this deployment's WHIP plane is announced at in the zone `zone`:
/// `<deployment>.global-bm.whip.<zone>`, a name of its own rather than the contribution
/// host, because the two are dialed with different protocols at different sockets.
#[must_use]
pub fn announced_whip_host(zone: &str) -> String {
    announced_plane_host(WHIP_PLANE_LABELS, zone)
}

/// The host one plane of this deployment is announced at: its own `plane_labels` under this
/// deployment's label ([`deployment_label`]), in the zone `zone` — and the plane's labels
/// alone for a deployment that has no label to name itself by, so the value stays a host
/// rather than growing an empty label.
///
/// The EVENT channel is composed nowhere here: that member carries the `host[:port]` its
/// caller reached this emulator at ([`announced_authority`]), the address an SDK opens the
/// channel back to.
fn announced_plane_host(plane_labels: &str, zone: &str) -> String {
    let deployment = deployment_label();
    match deployment.is_empty() {
        true => format!("{plane_labels}.{zone}"),
        false => format!("{deployment}.{plane_labels}.{zone}"),
    }
}

/// The label this DEPLOYMENT is named by in the host of the endpoints it announces: the
/// account every resource of this emulator is minted under (`engine::emulator_account_id`,
/// the account in every ARN this service reports), as one DNS label
/// ([`::service_common::data_plane_addressing::dns_label`]).
///
/// One deployment therefore announces one contribution host and one WHIP host for every
/// stage of the account — which is what lets a client cache them as the model's
/// `StageEndpoints` doc tells it to — while nothing of a stage's own identity enters any
/// announced name.
#[must_use]
pub fn deployment_label() -> String {
    ::service_common::data_plane_addressing::dns_label(::engine::emulator_account_id())
}

/// `host` carrying the PORT the plane reached at `authority` answers on — the half of the
/// address this emulator supplies, because the plane listens on a port the core assigned
/// rather than on the protocol's own.
///
/// An authority naming no port is announced as the host alone (the plane is then reached at
/// its scheme's own default), and so is one whose port is outside the range a socket can
/// carry, which names no port anything is reached at.
fn announced_plane_authority(host: &str, authority: &str) -> String {
    match ::service_common::data_plane_addressing::addressed_port(Some(authority))
        .and_then(|port| u16::try_from(port).ok())
    {
        Some(port) => ::service_common::data_plane_addressing::host_port_authority(host, port),
        None => host.to_string(),
    }
}

/// The `host[:port]` this service is reached at, which is the port every address it
/// announces for a plane served at the front door carries, and the authority its zone is
/// read off.
///
/// The same reading the sibling IVS plane announces a channel's addresses by, in the same
/// order:
///
/// * a request that addressed the EMULATOR'S OWN endpoint
///   (`service_common::data_plane_addressing::reached_emulator_endpoint_of_parts`) comes
///   from a client that resolves nothing else, so the address is announced on that same
///   host, port included;
/// * a stage read through any other request on an emulator that IS served on a port
///   (`service_common::data_plane_addressing::served_endpoint_authority`) is announced on
///   that port, the one address this process answers on, so a stage reported to an
///   in-process caller of another service names an address its own client can reach;
/// * an emulator served on no port at all has one base and announces it, so the value still
///   names this emulator rather than a host belonging to someone else.
#[must_use]
pub fn announced_authority(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    let base = ctx.endpoint();
    ::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts(ctx.parts())
        .or_else(|| {
            ::service_common::data_plane_addressing::served_endpoint_authority(base.as_str())
        })
        .unwrap_or_else(|| {
            ::service_common::data_plane_addressing::url_authority(base.as_str())
                .trim_end_matches('/')
                .to_string()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the host announced for a plane a client dials with its own wire protocol is a
    /// NAME — the plane's own labels under this deployment's, in a zone this emulator
    /// answers in — and never the bare address literal of the interface a caller reached it
    /// on.
    #[test]
    fn every_announced_host_is_a_name_of_this_deployments() {
        let loopback = ::service_common::data_plane_addressing::LOOPBACK_ZONE;
        // The rows span the authorities a caller reaches this emulator at: both loopback
        // literals, a routable literal, a bracketed IPv6 literal, a name an operator serves
        // this emulator under, one of AWS's own hosts, and an authority naming no port.
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "127.0.0.1:36119", loopback),
            ("another loopback literal", "127.0.0.53:9297", loopback),
            ("a routable literal", "198.51.100.7:8443", loopback),
            ("a bracketed IPv6 literal", "[::1]:9297", loopback),
            (
                "a name of the operator's own",
                "emulator.test:8443",
                "emulator.test",
            ),
            (
                "one of AWS's own hosts",
                "ivs.us-east-1.amazonaws.com",
                loopback,
            ),
            ("an authority naming no port", "127.0.0.1", loopback),
        ];
        for (case, reached, expected_zone) in rows {
            let zone = announced_zone(reached);
            assert_eq!(
                &zone, expected_zone,
                "case {case:?}: expected the zone {expected_zone:?}, got {zone:?}"
            );
            let contribute = announced_contribute_host(&zone);
            let whip = announced_whip_host(&zone);
            for (member, host) in [("rtmp/rtmps", &contribute), ("whip", &whip)] {
                assert!(
                    host.ends_with(&format!(".{zone}")),
                    "case {case:?}: {member} must be named in this emulator's own zone \
                     {zone:?}, got {host:?}"
                );
                assert!(
                    host.parse::<std::net::IpAddr>().is_err(),
                    "case {case:?}: {member} must be a name rather than an address literal, \
                     got {host:?}"
                );
                assert!(
                    ::service_common::data_plane_addressing::is_host_shaped(host),
                    "case {case:?}: {member} must be host-shaped, got {host:?}"
                );
                assert!(
                    !::service_common::data_plane_addressing::addresses_an_aws_endpoint(host),
                    "case {case:?}: {member} must name no endpoint of AWS's own, got {host:?}"
                );
            }
            // The contribution plane and the WHIP plane are two names, because they are two
            // sockets speaking two protocols.
            assert_ne!(
                contribute, whip,
                "case {case:?}: the contribution host and the WHIP host must differ, got \
                 {contribute:?} for both"
            );
        }
    }

    /// RULE: a name composed for a deployment reached at an address literal lies in the zone
    /// RFC 6761 reserves for the loopback interface, so it leads back to the interface the
    /// core bound its listeners on rather than to a host of anyone else's.
    #[test]
    fn a_name_composed_for_a_literal_names_the_bound_interface() {
        let names_this_machine =
            ::service_common::data_plane_addressing::names_the_loopback_interface;
        // The rows span the plane each member names, and the ports those planes answer on:
        // the front door the WHIP endpoint is served at, the contribution socket, and a plane
        // reached at an authority naming no port at all.
        let zone = announced_zone("127.0.0.1:36119");
        let rows: &[(&str, String, &str)] = &[
            (
                "the contribution host",
                announced_contribute_host(&zone),
                "127.0.0.1:36119",
            ),
            ("the WHIP host", announced_whip_host(&zone), "127.0.0.1:9297"),
            (
                "a plane reached at no port",
                announced_whip_host(&zone),
                "127.0.0.1",
            ),
        ];
        for (case, host, authority) in rows {
            assert!(
                names_this_machine(host),
                "case {case:?}: expected a name of the interface the core bound, got {host:?}"
            );
            assert_eq!(
                host.split('.').next(),
                Some(deployment_label().as_str()),
                "case {case:?}: expected this deployment's own label first in {host:?}"
            );
            let announced = announced_plane_authority(host, authority);
            let port = ::service_common::data_plane_addressing::addressed_port(Some(authority));
            match port {
                Some(port) => assert_eq!(
                    announced,
                    format!("{host}:{port}"),
                    "case {case:?}: expected the port {port} the plane answers on, got \
                     {announced:?}"
                ),
                None => assert_eq!(
                    &announced, host,
                    "case {case:?}: an authority naming no port is announced as the host \
                     alone, got {announced:?}"
                ),
            }
            assert!(
                names_this_machine(&announced),
                "case {case:?}: the announced address must still name this machine, got \
                 {announced:?}"
            );
        }
    }
}
