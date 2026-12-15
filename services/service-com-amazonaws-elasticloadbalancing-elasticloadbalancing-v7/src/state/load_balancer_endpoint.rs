// SPDX-License-Identifier: CC0-1.0

//! The NAME a Classic load balancer PUBLISHES as its `DNSName`, and the socket a client that
//! holds that name reaches it at.
//!
//! `CreateAccessPointOutput$DNSName` is "the DNS name of the load balancer", and
//! `DescribeLoadBalancers` reports the same value under `DNSName` and, where the load balancer
//! has an alias target, `CanonicalHostedZoneName`. `Scheme` documents what that value is: an
//! internet-facing load balancer "has a public DNS name that resolves to a public IP address"
//! and an `internal` one "a DNS name that resolves to private IP addresses".
//!
//! RULE: the value is a DNS HOST NAME minted for THIS load balancer — one DNS label per part,
//! no scheme, no path and no port, since a host name carries none — and it names the load
//! balancer it belongs to: the fixed `internal-` prefix for the `internal` scheme and nothing
//! for an internet-facing one, the load balancer's own name, a generated id, the region it was
//! created in and a zone this emulator may announce a name of its own in
//! ([`published_dns_name`]). The id is derived from the ACCOUNT the load balancer belongs to
//! as well — a name is unique per account per region — so no two load balancers of this
//! emulator publish one value, and the scheme and the load balancer are both recoverable from
//! it.
//!
//! The name is never a host in a zone AWS serves: such a name resolves nowhere near this
//! process or, worse, at genuine AWS infrastructure, so the zone is the one read off the
//! address this emulator was reached at ([`announced_zone`]).
//!
//! WHERE A CLIENT REACHES IT. The modelled member carries the name and nothing of this
//! emulator's routing, so the dialable address is kept BESIDE it rather than in it: every load
//! balancer is given a socket of its OWN, opened through the core (`engine.listeners()`, which
//! owns the bind interface, the port range and the connection caps), and every request that
//! socket accepts is handed to this load balancer's own data plane
//! ([`crate::service::listener_socket`], then [`crate::service::data_plane`]). That plane also
//! claims a request whose host IS the published name on whatever endpoint of this emulator it
//! arrived, so a client that reads the name off the control plane and addresses it reaches the
//! load balancer the name belongs to.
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
//! A load balancer of an emulator whose engine vends no listener at all has no socket of its
//! own, and is published under the same name: the value is the load balancer's, not the
//! socket's.
//!
//! The record lives for exactly as long as the load balancer: it is held on the store under
//! the load balancer's region and name, and dropping it closes the port it kept open.

use ::smithy_server_runtime::OperationContext;

/// One load balancer's published address: the name it hands a client, the socket that load
/// balancer answers at, and the handle that keeps that port open.
pub struct LoadBalancerEndpoint {
    /// The DNS host name the load balancer publishes as its `DNSName`
    /// ([`published_dns_name`]).
    published_name: String,
    /// The `host:port` of the socket this load balancer was given — the address a client
    /// opens a connection to — and `None` for a load balancer of an emulator whose engine
    /// vends no listener at all.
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
            .field("published_name", &self.published_name)
            .field("dialled_authority", &self.dialled_authority)
            .finish_non_exhaustive()
    }
}

impl LoadBalancerEndpoint {
    /// The name a client reaches this load balancer by — its `DNSName`.
    pub fn published_name(&self) -> &str {
        &self.published_name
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

/// The name load balancer `load_balancer_name` of `region` is published under:
/// `[internal-]<name>-<id>.<region>.elb.<zone>`.
///
/// The fixed text is [`INTERNAL_NAME_PREFIX`] — carried only by the `internal` scheme, whose
/// name resolves to private addresses — [`ELB_DNS_LABEL`] and the separating dots; the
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
/// `region`: the name it publishes as its `DNSName` ([`published_dns_name`]) and the socket of
/// its own a client reaches it at.
pub async fn open_load_balancer_endpoint<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    region: &str,
    load_balancer_name: &str,
    scheme: &str,
) -> LoadBalancerEndpoint {
    // A socket of this load balancer's OWN, whatever address this emulator's API is served
    // at: it is what a client OPENS A CONNECTION to, and it is kept beside the published name
    // rather than inside it, because the modelled member carries a host name and a host name
    // carries no port (see the module docs).
    let listener = open_listener(engine, region, load_balancer_name, ctx.callback().clone()).await;
    let dialled_authority = listener
        .as_ref()
        .map(::service_common::data_plane_addressing::listener_authority);
    LoadBalancerEndpoint {
        published_name: published_dns_name(
            region,
            load_balancer_name,
            scheme,
            &announced_zone(ctx),
        ),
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
