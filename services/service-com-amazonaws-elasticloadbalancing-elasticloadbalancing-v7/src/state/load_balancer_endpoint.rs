// SPDX-License-Identifier: CC0-1.0

//! The ADDRESS a Classic load balancer PUBLISHES as its `DNSName`, and the socket that answers
//! there.
//!
//! `CreateAccessPointOutput$DNSName` is "the DNS name of the load balancer", and
//! `DescribeLoadBalancers` reports the same value under `DNSName` and, where the load balancer
//! has an alias target, `CanonicalHostedZoneName`. It is the ONE address a Classic client is
//! ever handed, and what a client DOES with it is open a connection to it and send its traffic
//! there.
//!
//! RULE: the value published is the `host:port` of a socket of THIS load balancer's own, opened
//! through the core (`engine.listeners()`, which owns the bind interface, the port range and the
//! connection caps) and read as the workspace's one reading of the address a service publishes
//! for a plane it serves on a core listener of its own
//! ([`::service_common::data_plane_addressing::published_listener_authority`]). Its HOST is
//! therefore an interface THIS EMULATOR is reached at — the loopback interface the core binds by
//! any of its spellings, or the address an operator bound it on — and its PORT is that socket's
//! own, which is what tells one load balancer's address from another's, since the core assigns
//! the port of every socket it opens and cannot take the one a listener's own
//! `LoadBalancerPort` names.
//!
//! Two values a load balancer could be published under are reachable by NOBODY, and neither is
//! published:
//!
//! * a NAME of this emulator's own, whether in Elastic Load Balancing's own zone or in the zone a
//!   resolver inside this emulator answers with the interface the core binds
//!   ([`published_dns_name`]): the first resolves nowhere near this process or, worse, at genuine
//!   AWS infrastructure, and nothing on the machine a client OUTSIDE this process runs on
//!   resolves the second, so a client handed one reaches nothing at all;
//! * ONE host of this emulator's own with no port — the address its API is served at — which
//!   would be the published address of EVERY load balancer at once, leaving nothing in a request
//!   addressed there to say which load balancer a client was handed it for.
//!
//! A load balancer of an emulator whose engine vends no listener at all has no socket to publish,
//! and the NAME this service mints for such a load balancer is published instead
//! ([`published_dns_name`], over the zone this emulator may announce a name of its own in —
//! [`announced_zone`]): a value of the modelled shape, naming the load balancer and nothing of
//! AWS's own zone, for an emulator that can hand out no dialable address of any kind.
//!
//! WHERE A CLIENT REACHES IT. Every request the socket accepts is handed to this load balancer's
//! own data plane ([`crate::service::listener_socket`], then [`crate::service::data_plane`]).
//! That plane also claims a request whose host IS the published value on whatever endpoint of
//! this emulator it arrived, so a client INSIDE this process that reads the address off the
//! control plane and carries it as its `Host` reaches the load balancer that published it.
//!
//! WHICH STORE ANSWERS. Neither reading resolves a load balancer from its region and name
//! GLOBALLY: the region and the name select a record WITHIN one store, and that store is this
//! service's own on the engine the control plane wrote to
//! ([`crate::state::service_state`], which is engine-scoped). The socket carries the handle
//! into the emulator it was opened by (`ctx.callback()`, an
//! [`::smithy_server_runtime::EmbeddedEmulator`]) and hands the request back to THAT emulator's
//! front door under the reserved data-plane path, so a request it accepts is answered out of
//! the store its own create wrote — never out of another emulator's, whatever names that one
//! holds.
//!
//! The record lives for exactly as long as the load balancer: it is held on the store under
//! the load balancer's region and name, and dropping it closes the port it kept open.

use ::smithy_server_runtime::OperationContext;

/// One load balancer's published address: the value it hands a client, the socket that load
/// balancer answers at, and the handle that keeps that port open.
pub struct LoadBalancerEndpoint {
    /// The address the load balancer publishes as its `DNSName`: the `host:port` of the socket
    /// opened for it, in the spelling the caller that is handed it can address, and the name
    /// minted for it ([`published_dns_name`]) for a load balancer of an emulator whose engine
    /// vends no listener at all (see the module docs).
    published_address: String,
    /// The `host:port` the CORE says that socket is dialable at — the address it BOUND, which
    /// is the same value as [`LoadBalancerEndpoint::published_address`] under every bind that
    /// names one address — and `None` for a load balancer of an emulator whose engine vends no
    /// listener at all.
    dialled_authority: Option<String>,
    /// The socket of its own this load balancer was given. Never read: it is held because
    /// dropping it closes the port.
    _listener: Option<::emulator_server::ResourceListener>,
}

impl ::std::fmt::Debug for LoadBalancerEndpoint {
    /// Everything about this record that is not a live socket: the address it publishes and
    /// the address its own socket answers at. `ResourceListener` is not `Debug`.
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        f.debug_struct("LoadBalancerEndpoint")
            .field("published_address", &self.published_address)
            .field("dialled_authority", &self.dialled_authority)
            .finish_non_exhaustive()
    }
}

impl LoadBalancerEndpoint {
    /// The address a client reaches this load balancer by — its `DNSName`.
    pub fn published_address(&self) -> &str {
        &self.published_address
    }

    /// The `host:port` a client dials this load balancer at, and `None` for a load balancer
    /// of an emulator whose engine vends no listener at all.
    pub fn dialled_authority(&self) -> Option<&str> {
        self.dialled_authority.as_deref()
    }
}

/// The label every Elastic Load Balancing name carries ahead of its zone, from the shape of
/// the names the service's own zone gives a load balancer
/// (`<name>-<id>.<region>.elb.amazonaws.com`).
pub const ELB_DNS_LABEL: &str = "elb";

/// The fixed prefix the name of an `internal` load balancer begins with — the one part of the
/// published name that says whether a load balancer's address resolves to private addresses.
pub const INTERNAL_NAME_PREFIX: &str = "internal-";

/// The name a load balancer `load_balancer_name` of `region` is published under where this
/// emulator can open it no socket at all: `[internal-]<name>-<id>.<region>.elb.<zone>`.
///
/// A value of the shape `DNSName` is modelled with, for an emulator whose engine vends no
/// listeners and so has no dialable address of any kind to hand out (see the module docs). The
/// fixed text is [`INTERNAL_NAME_PREFIX`] — carried only by the `internal` scheme, whose name
/// resolves to private addresses — [`ELB_DNS_LABEL`] and the separating dots; the
/// variable parts are the load balancer's own name, the id generated for it
/// ([`super::dns_suffix`], derived from the ACCOUNT the load balancer belongs to as well as
/// the region and the name, and stable for one record so every read reports the same name),
/// the region it was created in, and `zone`, the zone this emulator may announce a name of its
/// own in ([`announced_zone`]).
///
/// The account is the one this emulator serves
/// (`::emulator_server::emulator_account_id()`, the single source of truth for it): a load
/// balancer name is unique per account per region, so the id a name carries is scoped to the
/// account that holds the record rather than to its name alone.
///
/// The name is written as ONE DNS label per part
/// ([`::service_common::data_plane_addressing::dns_label`] for the caller's own name), so a
/// name carrying a host or path delimiter cannot make the published value name an authority
/// the caller chose.
#[must_use]
pub fn published_dns_name(
    region: &str,
    load_balancer_name: &str,
    scheme: &str,
    zone: &str,
) -> String {
    let label = ::service_common::data_plane_addressing::dns_label(load_balancer_name);
    let id = super::dns_suffix(
        ::emulator_server::emulator_account_id(),
        region,
        load_balancer_name,
    );
    let prefix = match scheme == super::SCHEME_INTERNAL {
        true => INTERNAL_NAME_PREFIX,
        false => "",
    };
    format!("{prefix}{label}-{id}.{region}.{ELB_DNS_LABEL}.{zone}")
}

/// The DNS zone this emulator may announce a name of its own in, for the request in `ctx`.
///
/// The workspace's one reading of that question
/// ([`::service_common::data_plane_addressing::announced_zone_of_authority`]), applied to the
/// address this request reached this emulator at: the loopback zone — which a resolver answers
/// with the interface the core binds its listeners on — for a request that reached an address,
/// the reached name itself for a request that reached one of this emulator's own names, and
/// never a zone AWS publishes its own endpoints in.
///
/// An emulator reached on no endpoint of its own has no address to read a zone off, and binds
/// every listener it opens on the loopback interface, so the zone a resolver answers with that
/// interface is the one a name of such a load balancer may sit in
/// ([`::service_common::data_plane_addressing::LOOPBACK_ZONE`]).
#[must_use]
pub fn announced_zone(ctx: &OperationContext<'_>) -> String {
    match endpoint_authority(ctx) {
        Some(authority) => {
            ::service_common::data_plane_addressing::announced_zone_of_authority(&authority)
        }
        None => ::service_common::data_plane_addressing::LOOPBACK_ZONE.to_string(),
    }
}

/// The `host[:port]` of THIS EMULATOR's own endpoint for the request in `ctx` — the address
/// the minted name's zone is read off ([`announced_zone`]) — or `None` for a request this
/// emulator has no endpoint of its own to name.
///
/// In the order the other data planes of this tree read it:
///
/// * a request that addressed the EMULATOR'S OWN endpoint
///   ([`::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts`]) comes
///   from a client that resolves nothing else, so that is the address it reached;
/// * a request on an emulator that IS served on a port
///   ([`::service_common::data_plane_addressing::served_endpoint_authority`]) — a caller that
///   addressed one of AWS's own hosts, including an in-process call of another service — is
///   read off the one address this process answers on.
///
/// `None` is the one case where there is no endpoint of this process to name: an emulator
/// embedded in a host's process, served on no port at all
/// ([`::smithy_server_runtime::UNSERVED_URL_BASE`], a host RFC 6761 reserves so that nothing
/// resolves it), reached by a caller that addressed one of AWS's own hosts.
fn endpoint_authority(ctx: &OperationContext<'_>) -> Option<String> {
    let base = ctx.endpoint();
    ::service_common::data_plane_addressing::reached_emulator_endpoint_of_parts(ctx.parts())
        .or_else(|| ::service_common::data_plane_addressing::served_endpoint_authority(base.as_str()))
}

/// The published address of the load balancer `load_balancer_name` one create is minting in
/// `region`: the socket of its own a client reaches it at, which is the value it publishes as
/// its `DNSName` (see the module docs).
pub async fn open_load_balancer_endpoint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    region: &str,
    load_balancer_name: &str,
    scheme: &str,
) -> LoadBalancerEndpoint {
    // A socket of this load balancer's OWN, whatever address this emulator's API is served
    // at: it is what a client OPENS A CONNECTION to, and its `host:port` is what the modelled
    // member carries, because that member is the one address a Classic client is ever handed
    // (see the module docs).
    let listener = open_listener(engine, region, load_balancer_name, ctx.callback().clone()).await;
    let dialled_authority = listener
        .as_ref()
        .map(::service_common::data_plane_addressing::listener_authority);
    // The address a client that is HANDED the published value dials: the socket's own where
    // the core's bind names one address, and the address THIS caller reached this emulator at
    // on the socket's own port where the bind took every address of the machine and names none
    // — the workspace's one reading of that question. A load balancer this emulator could open
    // no socket for publishes the name minted for it instead: there is no address of this
    // process to hand out.
    let published_address = match listener.as_ref() {
        Some(listener) => ::service_common::data_plane_addressing::published_listener_authority(
            listener,
            ctx.parts(),
        ),
        None => published_dns_name(region, load_balancer_name, scheme, &announced_zone(ctx)),
    };
    LoadBalancerEndpoint {
        published_address,
        dialled_authority,
        _listener: listener,
    }
}

/// Open the socket a load balancer is dialled at, or `None` when this engine vends no
/// listeners at all.
///
/// `callback` is the handle into the emulator this request is running within
/// (`ctx.callback()`), which is how a request the socket accepts reaches the data plane: the
/// socket is not a second emulator, it is a second ADDRESS of this one. It is also what makes
/// the region and name this handler carries a key within ONE store rather than a global one —
/// the request is handed back to THIS emulator, so it is answered out of the store its own
/// create wrote (see the module docs).
async fn open_listener<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    load_balancer_name: &str,
    callback: ::smithy_server_runtime::EmbeddedEmulator,
) -> Option<::emulator_server::ResourceListener> {
    let shared = (engine as &dyn ::std::any::Any).downcast_ref::<::engine::InMemoryEngine>()?;
    let listeners = shared.listeners();
    let handler = crate::service::listener_socket::ListenerSocket::new(
        region.to_string(),
        load_balancer_name.to_string(),
        callback,
        // The core's own TLS server, for a client that dials this address with `https://` —
        // which is what a client of an HTTPS or SSL listener does. The service never touches a
        // key or a certificate of its own.
        listeners.tls_upgrader().ok(),
    );
    // Opened on a task of its OWN, so a runtime that cannot bind a socket at all — one built
    // with no IO driver, which is what a host that drives this emulator in process may hand a
    // request — leaves this create without a socket instead of taking the request down with
    // it: the join answers `Err` and this answers `None`.
    ::tokio::spawn(async move { listeners.tcp_plaintext(handler).await.ok() })
        .await
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE, the FALLBACK half of the published value: an emulator that can open a load
    /// balancer no socket at all has no address of this process to hand out, so what it
    /// publishes is the NAME minted for that load balancer — one DNS label per part, carrying
    /// the fixed `internal-` prefix when and only when `Scheme` is `internal`, then the load
    /// balancer's own name, a generated id, the region and the `elb` label ahead of a zone this
    /// emulator may announce in, and never a zone AWS serves.
    ///
    /// The rows span what the minting generalises over: the scheme (`internal`, the explicit
    /// `internet-facing`, and a name that itself begins with the `internal-` text, so the
    /// prefix is shown to come from the scheme rather than from the name), the form of
    /// `LoadBalancerName` (short, hyphenated, mixed case, and the 32 characters
    /// `AccessPointName` allows at most), the region, and the zone the name sits in.
    #[test]
    fn a_load_balancer_with_no_socket_publishes_the_name_minted_for_it() {
        // (what the row exercises, region, name, scheme, zone)
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "an internal load balancer",
                "us-west-2",
                "sim2real-behav-clb",
                super::super::SCHEME_INTERNAL,
                "localhost",
            ),
            (
                "an internet-facing load balancer with a short name",
                "eu-west-1",
                "clb",
                super::super::SCHEME_INTERNET_FACING,
                "localhost",
            ),
            (
                "a name in mixed case, in a zone this emulator is served under",
                "ap-southeast-2",
                "Mixed-Case-CLB",
                super::super::SCHEME_INTERNET_FACING,
                "emulator.example",
            ),
            (
                "the longest name a create accepts",
                "us-gov-west-1",
                "a-load-balancer-name-of-32-chars",
                super::super::SCHEME_INTERNAL,
                "localhost",
            ),
            (
                "a load balancer whose own name begins with the internal- text",
                "us-east-1",
                "internal-named-elb",
                super::super::SCHEME_INTERNET_FACING,
                "localhost",
            ),
        ];
        let mut minted: Vec<String> = Vec::new();
        for (case, region, name, scheme, zone) in rows {
            let published = published_dns_name(region, name, scheme, zone);
            let internal = *scheme == super::super::SCHEME_INTERNAL;
            let label = ::service_common::data_plane_addressing::dns_label(name);
            let expected_start = match internal {
                true => format!("{INTERNAL_NAME_PREFIX}{label}-"),
                false => format!("{label}-"),
            };
            assert!(
                published.starts_with(&expected_start),
                "case {case:?}: expected a name beginning {expected_start:?}, got {published:?}"
            );
            if !internal {
                // A name that itself begins with the text is not a load balancer carrying the
                // prefix: what an internal one would publish is the prefix AHEAD of this very
                // start.
                assert!(
                    !published.starts_with(&format!("{INTERNAL_NAME_PREFIX}{expected_start}")),
                    "case {case:?}: only an internal load balancer carries the \
                     {INTERNAL_NAME_PREFIX:?} prefix, got {published:?}"
                );
            }
            let expected_end = format!(".{region}.{ELB_DNS_LABEL}.{zone}");
            assert!(
                published.ends_with(&expected_end),
                "case {case:?}: expected a name ending {expected_end:?}, got {published:?}"
            );
            // One DNS label per part, and no port, scheme or path: a host name carries none.
            for part in published.split('.') {
                assert!(
                    !part.is_empty()
                        && part.len() <= 63
                        && part
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'),
                    "case {case:?}: every label is a DNS label, got {part:?} in {published:?}"
                );
            }
            for suffix in ::service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES {
                assert!(
                    !published.ends_with(suffix),
                    "case {case:?}: the minted name must not sit in a zone AWS serves, got \
                     {published:?}"
                );
            }
            // The same inputs mint the same name, so every read of one record reports one
            // value.
            let again = published_dns_name(region, name, scheme, zone);
            assert_eq!(
                published, again,
                "case {case:?}: the minted name must be stable for one load balancer"
            );
            minted.push(published);
        }
        let distinct: ::std::collections::BTreeSet<&String> = minted.iter().collect();
        assert_eq!(
            distinct.len(),
            rows.len(),
            "each load balancer must mint a name of its own, got {minted:?}"
        );
    }
}
