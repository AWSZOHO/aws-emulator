// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS the relay URIs of an issued TURN credential set name.
//!
//! `IceServer$Uris` is not a label: a WebRTC client takes each URI verbatim and DIALS the
//! relay it names. So the address has to be one THIS emulator is SERVING the call on. An
//! address nothing here answers on is the failure to avoid — a host AWS publishes its own
//! endpoints at, or a `host:port` the request merely CARRIED (a forwarding front end, an
//! endpoint of an earlier run): a client either leaves the emulated environment for
//! infrastructure the test has no relationship with, or resolves nothing at all, while the
//! answer claims a relay is there for the reported `Ttl`.
//!
//! Which SOCKET this emulator answers on is one question with one reading for the whole tree
//! ([`::service_common::data_plane_addressing`]), and it is CALLED here rather than written
//! again. What is announced is the address that socket is PUBLISHED at — the reading the core
//! applies to every listener it publishes for a resource
//! ([`::service_common::data_plane_addressing::published_listener_authority`]), asked of the
//! front door:
//!
//! * the socket the core BOUND — the base
//!   [`::smithy_server_runtime::OperationContext::endpoint`] reports, which the core sets from
//!   the data port's POST-BIND address when it starts serving
//!   ([`::service_common::data_plane_addressing::served_endpoint_authority`]). Its PORT is
//!   announced in every case, because a relay address is dialled exactly as written and that
//!   port is the only one a listener of this process holds. Its HOST is announced too — except
//!   under a bind that took EVERY address of the machine (`0.0.0.0`, `::`), which accepts a
//!   connection at each of them and names none, so the one of them to announce is the address
//!   THIS CALLER reached this emulator at
//!   ([`::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts`] — the
//!   address a forwarding front end states the client dialled, else the `Host` the client
//!   wrote). The core reports such a bind as loopback, which reaches this emulator from the
//!   machine it runs on and reaches the CALLER'S OWN loopback — nothing of this emulator — from
//!   anywhere else: a container-external address, a hostname, a front end
//!   ([`front_door_authority`]);
//! * otherwise the EMULATOR'S OWN endpoint THIS REQUEST reached, whole, where this process
//!   answers on the host it names (the interface the core binds its listeners on,
//!   [`::service_common::data_plane_addressing::host_names_the_bound_interface`]). A process
//!   that reports no served socket of its own has nothing better: the endpoint the call
//!   arrived at is then the only evidence of where this emulator answers, and it beats the
//!   address below, which is only what the process was ASKED to serve on;
//! * otherwise the address this emulator is CONFIGURED to serve on
//!   ([`configured_authority`]) — a process answering on no socket that no request addressed
//!   either, where neither reading above has anything to report.
//!
//! So no PORT a request merely CARRIED is announced while this process reports a socket of its
//! own, and a carried HOST only where the bind itself leaves the host open. A carried authority
//! is whatever the client was pointed at — a forwarding front end, one of AWS's own names, an
//! endpoint of an earlier run, a port nothing here listens on — and announcing a port out of it
//! sends the client to a socket this process does not hold, which is exactly the failure above.
//!
//! It is the emulator's OWN FRONT DOOR that is named, not the socket this service opens for
//! a channel's peers ([`super::wss_endpoint`]): that one serves one protocol to a peer
//! holding the channel's own endpoint, while the address a relay is dialled at is simply
//! where this emulator answers — and the front door is the socket this operation's own
//! request arrived on.
//!
//! The announced value carries that address in the URI form `IceServer$Uris` documents —
//! `scheme ":" host [":" port] ["?transport=" transport]`, with no `//` authority marker —
//! and the reading that resolves an authority back OUT of such a URI is the tree's own
//! ([`::service_common::data_plane_addressing::announced_uri_authority`]), so the form this
//! module writes and the reading that judges which address it names cannot drift apart.
//!
//! The emulator serves no TURN relay of its own, so what this address gives a client is the
//! emulator itself: a dial that fails locally, in the environment the call was served from,
//! instead of one that leaves it. Were a TURN listener ever served in-process, its own
//! authority ([`::service_common::data_plane_addressing::listener_authority`]) would be the
//! address to name, and only this module would change.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// The transports one relay is offered over, each as the URI scheme that carries it and the
/// `transport` parameter naming it — the `I-D.petithuguenin-behave-turn-uris` form
/// `IceServer$Uris` documents (`smithy_query(query="shape", shape="IceServer")`), in the
/// order recorded behaviour lists them: the relay in the clear over UDP, and over TLS on
/// UDP and on TCP.
const RELAY_TRANSPORTS: [(&str, &str); 3] = [("turn", "udp"), ("turns", "udp"), ("turns", "tcp")];

/// The `host:port` the relay URIs of an issued credential set name: the address the socket
/// THIS process answers on is PUBLISHED at, by the reading this module's header states — the
/// front door the core bound ([`front_door_authority`]), else the emulator's own endpoint the
/// request `parts` reached where this process answers on its host, else the address this
/// emulator is configured to serve on.
///
/// The composition is written here rather than taken from
/// [`::service_common::data_plane_addressing::announced_bound_emulator_authority`], which
/// composes its two readings over the authority a request CARRIED, because what a client does
/// with the two values differs: an announced URL is FETCHED at whatever authority it carries,
/// so the endpoint the caller reached leads there, while a relay URI is DIALLED at exactly the
/// port it names — and the only port this process listens on is the one the core BOUND. So a
/// carried port is never announced while the core reports a bound socket: the request decides
/// the HOST alone, and only where the bind itself leaves the host open (see
/// [`front_door_authority`]). The request's own endpoint is read WHOLE only where this process
/// reports no socket at all, and the configured address only where there is no request either.
///
/// Reported with a port in every case, because an address a client DIALS a relay at names one:
/// an authority stating NO port is dialled on the port `https` implies
/// ([`::service_common::data_plane_addressing::IMPLICIT_HTTPS_PORT`]), which is where an
/// `https` endpoint carrying no port of its own is reached. An authority stating something
/// that is not a port at all is a different case and not that one — no socket of this process
/// answers there — so the next reading is taken rather than a port nothing here serves.
#[must_use]
pub fn relay_authority(parts: &::http::request::Parts, served_base: &str) -> String {
    relay_authority_bound_on(
        ::emulator_server::bind_address_from_env().ok(),
        parts,
        served_base,
    )
}

/// [`relay_authority`] over the bind the core made — which the environment answers for a served
/// process ([`::emulator_server::bind_address_from_env`]) and which is a PARAMETER here, so the
/// composition can be read, and asserted, on its own.
///
/// `None` is a bind this emulator cannot read, which names no interface a request may move the
/// announced host onto: the address the core published then stands as it is.
fn relay_authority_bound_on(
    bind: Option<IpAddr>,
    parts: &::http::request::Parts,
    served_base: &str,
) -> String {
    use ::service_common::data_plane_addressing as addressing;
    front_door_authority(bind, parts, served_base)
        .or_else(|| {
            addressing::reached_emulator_endpoint_of_parts(parts)
                .filter(|authority| addressing::host_names_the_bound_interface(authority))
                .and_then(|authority| dialable_authority(&authority))
        })
        .unwrap_or_else(configured_authority)
}

/// The address the socket this emulator serves its FRONT DOOR on is PUBLISHED at, for the
/// request being answered: `served_base`, the base the core publishes POST-BIND
/// ([`::smithy_server_runtime::OperationContext::endpoint`]), read as an address a client
/// DIALS. `None` for a process that reports no socket of its own.
///
/// The PORT is that socket's, always: it is the one port a listener of this process holds, and
/// a relay is dialled at exactly the port its URI names — so nothing a request or the
/// environment merely NAMED is announced while the core reports a bound socket.
///
/// The HOST is the one the core bound, EXCEPT under a bind that took every address of the
/// machine (`0.0.0.0`, `::`): such a bind accepts a connection at each of them and names none,
/// so the one of them to announce is the address THIS caller reached this emulator at
/// ([`::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts`], a
/// forwarding front end's statement included). The core reports such a bind as loopback, which
/// is this machine for a caller running on it and the CALLER'S OWN loopback — reaching nothing
/// of this emulator — for one that reached it from anywhere else: a container-external
/// address, a hostname, a front end. A caller that reached this emulator at no address of its
/// own (one addressed to a host of AWS's own, an in-process call that dialled nothing) keeps
/// the core's own reading, the address of this machine such a caller is handed everywhere else.
///
/// It is the reading the CORE applies to a listener it publishes for a resource
/// ([`::service_common::data_plane_addressing::published_listener_authority`]: "a socket bound
/// on ONE address accepts a connection at that address alone, so that address … is what is
/// published … a bind that took EVERY address of the machine accepts a connection at each of
/// them, and names none"), asked of the front-door socket — which no
/// [`::emulator_server::ResourceListener`] handle of this crate names.
fn front_door_authority(
    bind: Option<IpAddr>,
    parts: &::http::request::Parts,
    served_base: &str,
) -> Option<String> {
    use ::service_common::data_plane_addressing as addressing;
    let served = addressing::served_endpoint_authority(served_base)?;
    let (bound_host, bound_port) = dialable_host_and_port(&served)?;
    let answers_at_every_address = bind.is_some_and(|bound| bound.is_unspecified());
    let host = match answers_at_every_address {
        true => addressing::reached_emulator_endpoint_of_parts(parts)
            .map(|reached| addressing::host_only(&reached).to_string())
            .filter(|host| !host.is_empty())
            .unwrap_or(bound_host),
        false => bound_host,
    };
    Some(addressing::host_port_authority(&host, bound_port))
}

/// `authority` as the host and port a client DIALS a relay at: its host, and the port it states
/// or the one `https` implies for an authority stating none.
///
/// `None` for a value naming no host, and for one whose stated port no socket can hold —
/// neither is an address of this process, so the next reading of where this emulator answers is
/// taken instead.
fn dialable_host_and_port(authority: &str) -> Option<(String, u16)> {
    use ::service_common::data_plane_addressing as addressing;
    let host = addressing::host_only(authority);
    if host.is_empty() {
        return None;
    }
    let port = match addressing::addressed_port(Some(authority)) {
        None => addressing::IMPLICIT_HTTPS_PORT,
        Some(stated) => u16::try_from(stated).ok()?,
    };
    Some((host.to_string(), port))
}

/// [`dialable_host_and_port`] as the ONE value a URI carries.
fn dialable_authority(authority: &str) -> Option<String> {
    let (host, port) = dialable_host_and_port(authority)?;
    Some(::service_common::data_plane_addressing::host_port_authority(
        &host, port,
    ))
}

/// The relay URIs an issued credential set is good for: one per entry of
/// [`RELAY_TRANSPORTS`], all naming [`relay_authority`].
#[must_use]
pub fn relay_uris(parts: &::http::request::Parts, served_base: &str) -> Vec<String> {
    turn_uris(&relay_authority(parts, served_base))
}

/// How many relays this service OFFERS one signaling channel — the number of `IceServer`
/// objects `GetIceServerConfig` answers with.
///
/// `GetIceServerConfigResponse$IceServerList` is "the list of ICE server information
/// objects" (`smithy_query(query="operation", operation="GetIceServerConfig")`), a LIST
/// because the service answers with the whole set of relays it offers a channel rather than
/// one of them: an ICE agent gathers a relay candidate per entry and falls back to the next
/// when the one before it is unreachable, so an answer carrying a single entry leaves such a
/// client with no fallback at all.
///
/// Not an AWS count — a CHOSEN emulator policy, and not read off any recording: the model
/// fixes no number, AWS's own count is per-region and per-run, and this emulator offers the
/// smallest set that is still a set — a relay and ONE fallback — so a client that walks the
/// list exercises the fallback path it would against AWS. Only the number is this module's
/// to choose; what each entry carries is the modelled shape.
///
/// Each offered relay is reached at the one address this emulator answers on
/// ([`relay_authority`]), because that single socket is where this process answers and an
/// address nothing here answers on is the failure this module exists to avoid; what differs
/// between the entries is the credential set each one is logged in with, which is what a
/// client authenticates to a relay with.
pub const OFFERED_RELAYS: usize = 2;

/// The relay URIs that name `authority`, in the documented URI form.
///
/// That form is `scheme ":" host [":" port] ["?transport=" transport]` and carries NO `//`
/// authority marker: `IceServer$Uris` is "an array of URIs, in the form specified in the
/// I-D.petithuguenin-behave-turn-uris spec" (`smithy_query(query="shape", shape="IceServer")`),
/// which spells a relay address that way, and a WebRTC client parses the member by that
/// grammar — so the address goes on the wire as the spec writes it, not as an `https`-style
/// URL.
///
/// Which address a value in that form NAMES is read back with the tree's own reading of that
/// question ([`::service_common::data_plane_addressing::announced_uri_authority`]), which is
/// how an announced address is judged whichever of the two forms a URI writes its authority
/// in.
#[must_use]
pub fn turn_uris(authority: &str) -> Vec<String> {
    RELAY_TRANSPORTS
        .iter()
        .map(|(scheme, transport)| format!("{scheme}:{authority}?transport={transport}"))
        .collect()
}

/// The address this emulator is CONFIGURED to serve on: the interface its listeners bind
/// (`EMULATOR_BIND_ADDRESS`, loopback unless the operator says otherwise) and the port its
/// API is served at (`EMULATOR_DATA_PORT`, the well-known default when unset), both read
/// through the core's own resolvers so this crate holds no second reading of either.
///
/// A WILDCARD bind names no single address a client could dial, so it is reported as
/// loopback — the address that reaches a process bound on every interface from the machine
/// it runs on. A bind the core cannot read at all is reported as loopback too, which is
/// where it binds.
fn configured_authority() -> String {
    let bound = ::emulator_server::bind_address_from_env().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let dialable = match bound {
        IpAddr::V6(address) if address.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        address if address.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        address => address,
    };
    ::service_common::data_plane_addressing::host_port_authority(
        &dialable.to_string(),
        ::emulator_server::data_port_from_env(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request a case resolves an address for: `addressed` is the `Host` it carries, and
    /// `forwarded` the address a front end states the client dialled it at.
    fn request_parts(addressed: Option<&str>, forwarded: Option<&str>) -> ::http::request::Parts {
        let mut builder = ::http::Request::builder()
            .method("POST")
            .uri("/v1/get-ice-server-config");
        if let Some(addressed) = addressed {
            builder = builder.header(::http::header::HOST, addressed);
        }
        if let Some(forwarded) = forwarded {
            builder = builder.header(
                ::service_common::data_plane_addressing::FORWARDED_HOST_HEADER,
                forwarded,
            );
        }
        builder
            .body(())
            .expect("the request of a case is well formed")
            .into_parts()
            .0
    }

    /// One row: how the request states where it arrived, the base this process is served at,
    /// and the authority every relay URI must then name.
    struct Row {
        case: &'static str,
        /// The `Host` the request carries.
        addressed: Option<&'static str>,
        /// What a front end states about the address its client dialled it at.
        forwarded: Option<&'static str>,
        /// The base this process is served at.
        base: &'static str,
        /// The `host:port` the relay URIs must name.
        expected: String,
    }

    /// The rule: the relay authority names the socket THIS process answers on — the base the
    /// core publishes post-bind, else (for a process reporting no socket at all) the emulator's
    /// own endpoint this request reached, else the address it is configured to serve on — and a
    /// port is always named, because a client dials one.
    ///
    /// The rows differ along the addressing the request carries (none at all, the served
    /// endpoint itself, another port of this emulator, a loopback name, a bracketed IPv6
    /// literal, a name carrying no port, a host naming a service, a front end's statement) and
    /// along the form of the served base behind it (a loopback literal with a port, an
    /// ephemeral port, a name carrying no port, a trailing `/`, a value no port can hold, no
    /// port at all).
    #[test]
    fn the_relay_authority_names_the_socket_this_process_answers_on() {
        let configured = configured_authority();
        let unserved = ::smithy_server_runtime::UNSERVED_URL_BASE;
        let cases: [Row; 13] = [
            Row {
                case: "a request carrying no addressing at all: the served endpoint",
                addressed: None,
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "the served endpoint itself, which the client is already talking to",
                addressed: Some("127.0.0.1:9443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "a port this process does not serve is not announced",
                addressed: Some("127.0.0.1:35713"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "a loopback name the client reached this emulator at does not move it",
                addressed: Some("localhost:18443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "a bracketed IPv6 addressing, which names the other family's socket",
                addressed: Some("[::1]:9443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "a served IPv6 endpoint keeps the brackets the core published",
                addressed: Some("127.0.0.1:9443"),
                forwarded: None,
                base: "https://[::1]:9443",
                expected: "[::1]:9443".to_string(),
            },
            Row {
                case: "an addressing naming no port at all does not move it either",
                addressed: Some("localhost"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "the address a front end states its client dialled it at",
                addressed: Some("127.0.0.1:9443"),
                forwarded: Some("127.0.0.1:18443"),
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "a host naming a service is no endpoint of this process: the served \
                       endpoint",
                addressed: Some("kinesisvideo.us-east-1.amazonaws.com"),
                forwarded: None,
                base: "https://127.0.0.1:35713",
                expected: "127.0.0.1:35713".to_string(),
            },
            Row {
                case: "a served base naming no port is dialled on the https port",
                addressed: None,
                forwarded: None,
                base: "https://localhost",
                expected: "localhost:443".to_string(),
            },
            Row {
                case: "a served base with a trailing path separator",
                addressed: None,
                forwarded: None,
                base: "https://127.0.0.1:9443/",
                expected: "127.0.0.1:9443".to_string(),
            },
            Row {
                case: "served on no port at all and addressed at none: the configured address",
                addressed: None,
                forwarded: None,
                base: unserved,
                expected: configured,
            },
            Row {
                case: "a served base stating a value no port can hold: the endpoint the \
                       request reached",
                addressed: Some("127.0.0.1:18443"),
                forwarded: None,
                base: "https://127.0.0.1:70000",
                expected: "127.0.0.1:18443".to_string(),
            },
        ];
        for Row {
            case,
            addressed,
            forwarded,
            base,
            expected,
        } in cases
        {
            let parts = request_parts(addressed, forwarded);
            let resolved = relay_authority(&parts, base);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected the relay authority {expected:?}, got {resolved:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&resolved),
                "case {case:?}: the relay authority must not name an AWS endpoint, got \
                 {resolved:?}"
            );
            assert!(
                ::service_common::data_plane_addressing::authority_names_a_bound_socket(&resolved),
                "case {case:?}: the relay authority must name a socket of the interface this \
                 emulator is bound on, got {resolved:?}"
            );
        }
    }

    /// One row of the published-address rule: the bind the core made, how the request states
    /// where it arrived, the base the core published post-bind, and the `host:port` every relay
    /// URI must then name.
    struct BoundRow {
        case: &'static str,
        /// The address the core's listeners were bound on, or `None` for a bind this emulator
        /// cannot read.
        bind: Option<IpAddr>,
        /// The `Host` the request carries.
        addressed: Option<&'static str>,
        /// What a front end states about the address its client dialled it at.
        forwarded: Option<&'static str>,
        /// The base this process is served at, which the core sets from the data port's
        /// post-bind address.
        base: &'static str,
        /// The `host:port` the relay URIs must name.
        expected: &'static str,
    }

    /// RULE: the announced relay address is the address the socket this process answers on is
    /// PUBLISHED at — the PORT the core bound in every case, and its HOST except under a bind
    /// that took every address of the machine, where the address announced is the one THIS
    /// caller reached this emulator at.
    ///
    /// The rows differ along the bind (a single loopback address, a routable address an
    /// operator bound, both wildcard binds, a bind that cannot be read) and, under a wildcard
    /// bind, along how the caller reached this emulator (a routable literal of this machine, the
    /// same literal on a port nothing here binds, a front end's statement, this machine's own
    /// loopback, a bracketed IPv6 literal, a host that names a service, one of AWS's own hosts,
    /// no addressing at all).
    #[test]
    fn the_announced_relay_address_is_where_the_bound_socket_is_published() {
        const IPV4_WILDCARD: Option<IpAddr> = Some(IpAddr::V4(Ipv4Addr::UNSPECIFIED));
        const IPV6_WILDCARD: Option<IpAddr> = Some(IpAddr::V6(Ipv6Addr::UNSPECIFIED));
        const LOOPBACK: Option<IpAddr> = Some(IpAddr::V4(Ipv4Addr::LOCALHOST));
        let rows: [BoundRow; 11] = [
            BoundRow {
                case: "a wildcard bind reached at a routable address of this machine",
                bind: IPV4_WILDCARD,
                addressed: Some("198.51.100.7:9443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "198.51.100.7:9443",
            },
            BoundRow {
                case: "a wildcard bind reached at a port nothing here binds keeps the bound one",
                bind: IPV4_WILDCARD,
                addressed: Some("198.51.100.7:18443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "198.51.100.7:9443",
            },
            BoundRow {
                case: "a wildcard bind behind a front end states the address its client dialled",
                bind: IPV4_WILDCARD,
                addressed: Some("127.0.0.1:9443"),
                forwarded: Some("203.0.113.9:443"),
                base: "https://127.0.0.1:9443",
                expected: "203.0.113.9:9443",
            },
            BoundRow {
                case: "a wildcard bind reached over this machine's own loopback",
                bind: IPV4_WILDCARD,
                addressed: Some("127.0.0.1:9443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443",
            },
            BoundRow {
                case: "an IPv6 wildcard bind reached at a routable address of this machine",
                bind: IPV6_WILDCARD,
                addressed: Some("[2001:db8::7]:9443"),
                forwarded: None,
                base: "https://[::1]:9443",
                expected: "[2001:db8::7]:9443",
            },
            BoundRow {
                case: "a wildcard bind reached at a host naming a service, which is no endpoint \
                       of this process",
                bind: IPV4_WILDCARD,
                addressed: Some("front-door.example.net:9443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443",
            },
            BoundRow {
                case: "a wildcard bind addressed at one of AWS's own hosts",
                bind: IPV4_WILDCARD,
                addressed: Some("kinesisvideo.us-east-1.amazonaws.com"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443",
            },
            BoundRow {
                case: "a wildcard bind and a request carrying no addressing at all",
                bind: IPV4_WILDCARD,
                addressed: None,
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443",
            },
            BoundRow {
                case: "a single-address bind is the one address that socket accepts at",
                bind: LOOPBACK,
                addressed: Some("198.51.100.7:18443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443",
            },
            BoundRow {
                case: "a routable address an operator bound, reached by a loopback name",
                bind: Some(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 7))),
                addressed: Some("localhost:9443"),
                forwarded: None,
                base: "https://198.51.100.7:9443",
                expected: "198.51.100.7:9443",
            },
            BoundRow {
                case: "a bind this emulator cannot read leaves the published address standing",
                bind: None,
                addressed: Some("198.51.100.7:9443"),
                forwarded: None,
                base: "https://127.0.0.1:9443",
                expected: "127.0.0.1:9443",
            },
        ];
        for BoundRow {
            case,
            bind,
            addressed,
            forwarded,
            base,
            expected,
        } in rows
        {
            let parts = request_parts(addressed, forwarded);
            let resolved = relay_authority_bound_on(bind, &parts, base);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected the relay authority {expected:?}, got {resolved:?}"
            );
            // The port is the one the core BOUND in every row, whatever the request named:
            // it is the only port a listener of this process holds.
            let announced_port =
                ::service_common::data_plane_addressing::addressed_port(Some(resolved.as_str()));
            let bound_port = ::service_common::data_plane_addressing::addressed_port(Some(
                ::service_common::data_plane_addressing::url_authority(base),
            ));
            assert_eq!(
                announced_port, bound_port,
                "case {case:?}: the relay authority must name the port the core bound \
                 ({bound_port:?}), got {resolved:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&resolved),
                "case {case:?}: the relay authority must not name an AWS endpoint, got \
                 {resolved:?}"
            );
        }
    }

    /// RULE, on the one reading that is not the request's: a process served on no port that a
    /// request DID reach at one of this emulator's own endpoints announces that endpoint, not
    /// the host nothing resolves that such a process reports as its base.
    #[test]
    fn an_unserved_process_announces_the_endpoint_the_request_reached_it_at() {
        // The rows are the addressings a client of such a process can carry: this emulator's
        // own literal, its loopback name, and a bracketed IPv6 literal.
        for addressed in ["127.0.0.1:21443", "localhost:21443", "[::1]:21443"] {
            let parts = request_parts(Some(addressed), None);
            let resolved = relay_authority(&parts, ::smithy_server_runtime::UNSERVED_URL_BASE);
            assert_eq!(
                resolved, addressed,
                "case {addressed:?}: expected the relay authority {addressed:?}, got {resolved:?}"
            );
            assert!(
                !resolved.contains("invalid"),
                "case {addressed:?}: the relay authority must not name the host an unserved \
                 base reports, got {resolved:?}"
            );
        }
    }

    /// The URI form: one `turn:`/`turns:` URI per offered transport, each naming the relay
    /// authority in the documented form — no `//` marker — and the transport it is reached
    /// over.
    ///
    /// Asserted by READING each URI back, with the tree's own reading of which address a URI
    /// names, rather than by rebuilding the format string: the case then states what a holder
    /// of the value resolves out of it and not this function's own spelling.
    #[test]
    fn every_relay_uri_names_the_authority_in_the_documented_form() {
        // The rows differ along the authority's form: a loopback address with a port, a
        // name without one, and a bracketed IPv6 literal.
        for authority in ["127.0.0.1:9297", "localhost:443", "[::1]:9297"] {
            let uris = turn_uris(authority);
            assert_eq!(
                uris.len(),
                RELAY_TRANSPORTS.len(),
                "case {authority:?}: expected one URI per offered transport, got {uris:?}"
            );
            for (uri, (scheme, transport)) in uris.iter().zip(RELAY_TRANSPORTS) {
                let after_scheme = uri.strip_prefix(&format!("{scheme}:")).unwrap_or_else(|| {
                    panic!("case {authority:?}: expected a {scheme}: URI, got {uri:?}")
                });
                assert!(
                    !after_scheme.starts_with("//"),
                    "case {authority:?}: the documented TURN URI form carries no `//` authority \
                     marker, got {uri:?}"
                );
                let read_authority =
                    ::service_common::data_plane_addressing::announced_uri_authority(uri);
                assert_eq!(
                    read_authority, authority,
                    "case {authority:?}: the URI {uri:?} must name the relay authority, got \
                     {read_authority:?}"
                );
                let parameters = after_scheme.split_once('?').map(|(_, query)| query);
                assert_eq!(
                    parameters,
                    Some(format!("transport={transport}").as_str()),
                    "case {authority:?}: expected transport={transport} on {uri:?}, got \
                     {parameters:?}"
                );
            }
        }
    }
}
