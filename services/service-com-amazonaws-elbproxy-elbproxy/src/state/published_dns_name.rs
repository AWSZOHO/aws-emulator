// SPDX-License-Identifier: CC0-1.0

//! WHICH host a proxy ANNOUNCES as its `dnsName`.
//!
//! `CreateProxyResponse$dnsName` is "The DNS name of the proxy", and `GetProxy`,
//! `ListProxies` and `UpdateProxyNetworkConfiguration` report the same value. It is not a
//! label a client reads back and puts away: it is the host a client RESOLVES and then sends
//! the traffic it wants proxied to. So the only thing the member may carry is a host THIS
//! emulator answers on — the host of the one endpoint it serves its whole surface at, read
//! through the tree's one reading of where that is
//! ([`::service_common::data_plane_addressing`]).
//!
//! A host under the zone AWS publishes this endpoint's own names in
//! (`<name>-<id>.elb-proxy.<region>.on.aws`, the form the model's examples carry) is a host
//! AWS serves: it resolves nowhere near this process or, worse, at genuine infrastructure, so
//! a client handed one leaves the emulated environment carrying the credentials it holds. A
//! host of this emulator's own invention is no better, whatever zone it is minted in:
//! a resolver answers the single label the loopback zone reserves and not labels prepended to
//! it ([`addressing::announced_dns_host`] states that reading for the whole workspace), so
//! `<name>-<id>.elb-proxy.<region>.localhost` identifies the proxy and resolves NOWHERE, and
//! the recorded traces report a host under such a name as one the responder does not own.
//!
//! ONE host therefore answers for every proxy of this emulator, where AWS mints a name per
//! proxy — and the scheme AWS encodes in that name's first label (the `internal-` an internal
//! load balancer's published name carries) is not expressible in it either, for the same
//! reason: a prefixed label is a name nothing resolves. A proxy's own identity travels in its
//! ARN, its name and its network configuration, which are per-record; the addressability a
//! proxy was created with is reported by `networkConfiguration.ipConfiguration`, which is the
//! member that carries it.
//!
//! The host is read per response rather than stored, so nothing persists an address this
//! emulator may no longer be reached at: a create, a read, a listing and a network update all
//! announce the address of the request being served. An emulator served on NO port has no
//! address of its own to announce, and the loopback zone is then what is named — the honest
//! answer for an in-process caller with no socket behind it, because it names no host of
//! AWS's and leads no client out of this process.
//!
//! Nothing serves Envoy traffic at that address: this slice of the service is its control
//! plane, and a socket that accepted a connection and spoke no protocol would be worse than
//! none, so none is opened.

use ::service_common::data_plane_addressing as addressing;
use ::smithy_server_runtime::OperationContext;

/// The host a proxy's `dnsName` announces for the request being served: the host of the
/// endpoint the request reached, or of the address this process is served at for a caller
/// that addressed one of AWS's own hosts — and the zone reserved for the loopback interface
/// when neither names a host a client can dial a name at (see the module docs).
///
/// A HOST, with no port: a client feeds this value to a resolver, writes it in a `Host`
/// header and uses it as a TLS server name.
#[must_use]
pub fn announced_dns_host(ctx: &OperationContext<'_>) -> String {
    let Some(reached) = addressing::reached_emulator_endpoint_of_parts(ctx.parts()) else {
        // No address of this emulator's own was addressed, so the question is where this
        // process is SERVED — the workspace's one reading of it.
        return addressing::announced_dns_host(ctx.endpoint().as_str());
    };
    let host = addressing::host_only(&reached);
    match addressing::is_announceable_host(host) {
        true => host.to_string(),
        false => addressing::LOOPBACK_ZONE.to_string(),
    }
}
