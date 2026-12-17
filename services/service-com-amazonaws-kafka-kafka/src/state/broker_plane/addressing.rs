// SPDX-License-Identifier: CC0-1.0

//! WHERE a cluster's BROKERS are published, and how its broker nodes are NAMED: the name one
//! broker node answers at, the name the whole cluster's nodes share, and the address this
//! emulator accepts a connection at.
//!
//! Amazon MSK gives each broker node a host of its OWN under one name the cluster's nodes
//! share — `b-<id>.<cluster>.<suffix>.kafka.<region>.…`, the name `ListNodes` reports under
//! `BrokerNodeInfo$Endpoints` — so the FIRST LABEL of a node's name is that node's `b-<id>`
//! label, never repeated inside one cluster, and everything behind it is the one cluster DNS
//! name ([`cluster_dns_name`]) every node is named under. Those names are a node's IDENTITY:
//! they are REPORTED for it, and ANSWERED as that node wherever a name reaches this emulator —
//! the DNS of the VPC the cluster's client subnets sit in answers the per-node name with that
//! node's own interface address and the cluster DNS name with every node's
//! ([`crate::state::vpc_broker_names`]), and the register of the planes this emulator serves in
//! process answers each of them as that node's broker.
//!
//! They are NOT what a cluster publishes for a client to DIAL. A published `host:port` is handed
//! to a client's own resolver and then to its socket, and a resolver answers the single label
//! the loopback zone reserves rather than labels prepended to it
//! ([`::service_common::data_plane_addressing::announced_dns_host`]) — a name nothing outside
//! this process resolves is no address to hand out, however well it is formed. So every pair of
//! a bootstrap string, of a `Metadata` answer and of a coordinator answer carries the address a
//! core listener accepts connections at ([`published_broker_host`]), on the one PORT the access
//! method is answered on ([`super::AccessPath`]) — and a name composed here is still composed in
//! a zone this process may announce its own names in ([`announced_zone`]) rather than in one of
//! Amazon Web Services' own, because a REPORTED name must name no infrastructure of theirs
//! either.

use ::service_common::data_plane_addressing as addressing;

/// The ONE DNS name every broker node of a cluster is named under:
/// `<cluster>.<suffix>.kafka.<region>.<zone>`, where `dns_suffix` is the opaque cluster id and
/// cell every endpoint of that cluster sits under and `zone` is the zone this emulator announces
/// its own names in ([`announced_zone`]).
///
/// The name a client reads off a node's own name once it has taken that node's `b-<id>` label
/// off it — shared by every node of the cluster, so a client that resolves the cluster by name
/// discovers the whole broker set there, and distinct for every cluster of the account, since the
/// suffix is the cluster's own.
///
/// `name` is CALLER-SUPPLIED (`ClusterName` declares a length and no pattern at all), and here it
/// becomes one label of a host this service reports — so it is folded through the tree's one
/// reading of a value as a DNS label ([`addressing::dns_label`]): a value carrying a host or path
/// delimiter would otherwise make the reported authority name something the caller chose, where
/// a `:` moves the port and a `/` a path.
#[must_use]
pub fn cluster_dns_name(region: &str, name: &str, dns_suffix: &str, zone: &str) -> String {
    let name = addressing::dns_label(name);
    let region = addressing::dns_label(region);
    format!("{name}.{dns_suffix}.kafka.{region}.{zone}")
}

/// The host Amazon MSK names the broker node `id` by: its own `b-<id>` label on the one
/// `cluster_dns_name` the cluster's nodes share.
///
/// The ONE statement of that form: a node's stored endpoint host
/// ([`crate::state::BrokerNode::endpoint_host`]), which `ListNodes` reports and which the DNS
/// of the cluster's client VPC answers with that node's own interface address, is composed
/// here. Two nodes of one cluster therefore differ in that first label and in nothing else,
/// and no two clusters share a name.
///
/// This emulator ANSWERS the name as that node wherever a name reaches it: in the DNS of the
/// cluster's client VPC and in the register of the planes it serves in process. It is a
/// REPORTED name, not the host of a pair a client is told to dial ([`published_broker_host`]
/// is that), so it is composed under a zone this emulator announces its own names in
/// ([`announced_zone`]) and never under one of Amazon Web Services' own.
#[must_use]
pub fn broker_endpoint_host(cluster_dns_name: &str, id: i32) -> String {
    format!("b-{id}.{cluster_dns_name}")
}

/// The `b-<id>` label the broker node `id` is named by, which is the first label of its
/// endpoint host and the only part of it that differs between two nodes of one cluster.
#[must_use]
pub fn broker_label(id: i32) -> String {
    format!("b-{id}")
}

/// The broker node a `b-<id>` label names, or `None` for a label of any other form — a label
/// naming no node of any cluster.
///
/// The reading the in-VPC resolution of a broker name takes a label apart with
/// ([`crate::state::vpc_broker_names`]), so the label this module COMPOSES and the label that
/// register reads back are one form.
#[must_use]
pub fn broker_id_of_label(label: &str) -> Option<i32> {
    label.strip_prefix("b-")?.parse::<i32>().ok()
}

/// The DNS ZONE this emulator may announce a name of its OWN in, for the emulator serving `ctx`
/// ([`announced_zone_of_base`]).
#[must_use]
pub fn announced_zone(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    announced_zone_of_base(ctx.endpoint().as_str())
}

/// The zone an emulator whose own endpoint is `served_base` announces its names in: read off the
/// authority that base names ([`addressing::announced_zone_of_authority`]), which answers the
/// loopback zone for a process reached at an address literal, at no endpoint at all, or at a host
/// Amazon Web Services publishes its own endpoints at.
///
/// RFC 6761 reserves `localhost` and "any names falling within `.localhost.`" for the loopback
/// interface the core binds its listeners on, so a name composed under that zone resolves to this
/// process rather than to anything of Amazon Web Services' own. What ANSWERS such a name for a
/// client outside this process is that client's own resolver — the reading of the loopback zone
/// RFC 6761 states — while a client running inside it resolves the name through the register of
/// the planes this emulator serves and a client inside the cluster's VPC through that VPC's DNS
/// ([`crate::state::vpc_broker_names`]), neither of which depends on the host's resolver at all.
///
/// An operator who serves this emulator under a NAME of their own gets that name as the zone, and
/// the cluster's per-node names are then composed under it: such a name is answered wherever that
/// operator's own zone is answered, and by the two in-emulator readings above either way. That is
/// the same zone the names `ListNodes` reports have always been composed under; publishing them
/// changes which values carry it, not the zone.
#[must_use]
pub fn announced_zone_of_base(served_base: &str) -> String {
    let served = addressing::served_endpoint_authority(served_base).unwrap_or_default();
    addressing::announced_zone_of_authority(&served)
}

/// The host this emulator ANSWERS a cluster's brokers at, read off a `host:port` one of its
/// broker sockets is dialled at: the interface it is accepting on, which is the host EVERY pair
/// the access method publishes carries.
///
/// Read through the one shared reading of a listener's address
/// ([`::service_common::data_plane_addressing::host_only`]), so an IPv6 bind keeps the brackets
/// its own colons live in.
#[must_use]
pub fn served_broker_host(listener_authority: &str) -> String {
    ::service_common::data_plane_addressing::host_only(listener_authority).to_string()
}

/// The host every pair of one access method is PUBLISHED at: the address the socket the core
/// bound for it accepts connections at, for the caller whose request opened it.
///
/// The workspace's one reading of that question
/// ([`::service_common::data_plane_addressing::published_listener_authority`]): a socket bound
/// on ONE address accepts a connection at that address alone and is published there, and a bind
/// that took every address of the machine is published at the address the caller reached this
/// emulator at. Either way the pair is dialable by the client that read it, which is the whole
/// point of publishing it — and the PORT is this listener's own, never the control plane's.
#[must_use]
pub fn published_broker_host(
    listener: &::emulator_server::ResourceListener,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> String {
    served_broker_host(&addressing::published_listener_authority(
        listener,
        ctx.parts(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the host a cluster's brokers are ANSWERED at is the one the core bound the socket
    /// on, so every name published above leads back to this process rather than to a name it
    /// does not serve.
    #[test]
    fn the_served_broker_host_is_the_address_the_core_bound() {
        // The rows span the forms a listener's address comes in: a loopback bind, an IPv6
        // literal (whose brackets carry its own colons), a bind on a routable address, an
        // emulator reached under a name of its own, and an authority naming no port.
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback-bound socket", "127.0.0.1:38211", "127.0.0.1"),
            ("an IPv6 literal", "[::1]:40127", "[::1]"),
            ("a routable address", "10.0.0.7:9092", "10.0.0.7"),
            (
                "an emulator reached under a name of its own",
                "emulator.internal:9297",
                "emulator.internal",
            ),
            ("an authority naming no port", "127.0.0.1", "127.0.0.1"),
        ];
        for (case, authority, expected) in rows {
            let published = served_broker_host(authority);
            assert_eq!(
                &published, expected,
                "case {case:?}: expected the host {expected:?}, got {published:?}"
            );
            assert!(
                ::service_common::data_plane_addressing::is_host_shaped(&published),
                "case {case:?}: a served broker host must be host-shaped, got {published:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&published),
                "case {case:?}: a served broker host must name no zone of AWS's own, got \
                 {published:?}"
            );
        }
    }

    /// RULE: a node's name carries its own `b-<id>` label on the one cluster DNS name every node
    /// of its cluster shares, under a zone this emulator answers in — so one cluster's nodes
    /// differ only in that first label, no two clusters share a name, and every published name
    /// resolves to the interface the core is accepting on.
    #[test]
    fn a_brokers_endpoint_host_is_its_own_label_on_the_clusters_shared_name() {
        // The rows span what the composition generalises over: the ids a cluster lays out, the
        // clusters and Regions they belong to, a cluster name spelled in another case, and one
        // carrying characters no DNS label may hold (`ClusterName` declares no pattern).
        let rows: &[(&str, &str, &str, &str, i32, &str)] = &[
            (
                "the first node",
                "us-west-2",
                "demo",
                "a1b2c3.c4",
                1,
                "b-1.demo.a1b2c3.c4.kafka.us-west-2.localhost",
            ),
            (
                "the fifteenth node",
                "us-west-2",
                "demo",
                "a1b2c3.c4",
                15,
                "b-15.demo.a1b2c3.c4.kafka.us-west-2.localhost",
            ),
            (
                "another cluster's node",
                "eu-west-1",
                "orders",
                "9f8e7d.c2",
                1,
                "b-1.orders.9f8e7d.c2.kafka.eu-west-1.localhost",
            ),
            (
                "a cluster named in another case",
                "us-east-1",
                "MixedCase",
                "0a1b2c.c1",
                2,
                "b-2.mixedcase.0a1b2c.c1.kafka.us-east-1.localhost",
            ),
            (
                "a cluster whose name carries a host delimiter",
                "us-east-1",
                "a:b/c",
                "0a1b2c.c1",
                1,
                "b-1.a-b-c.0a1b2c.c1.kafka.us-east-1.localhost",
            ),
        ];
        let loopback = ::service_common::data_plane_addressing::LOOPBACK_ZONE;
        let mut seen: Vec<String> = Vec::new();
        for (case, region, name, dns_suffix, id, expected) in rows {
            let shared = cluster_dns_name(region, name, dns_suffix, loopback);
            let host = broker_endpoint_host(&shared, *id);
            assert_eq!(
                &host, expected,
                "case {case:?}: expected {expected:?}, got {host:?}"
            );
            // The node's own label is the first one, and the rest is the cluster's shared name.
            assert_eq!(
                host.split_once('.'),
                Some((broker_label(*id).as_str(), shared.as_str())),
                "case {case:?}: expected the b-{id} label on {shared:?}, got {host:?}"
            );
            assert_eq!(
                broker_id_of_label(&broker_label(*id)),
                Some(*id),
                "case {case:?}: the label the node is named by must read back as its id"
            );
            assert!(
                !seen.contains(&host),
                "case {case:?}: two broker nodes must not share a host, got {host:?} again \
                 among {seen:?}"
            );
            // And the name leads back to this process: it names the interface the core binds
            // its listeners on, and no zone of AWS's own.
            assert!(
                ::service_common::data_plane_addressing::names_the_loopback_interface(&host),
                "case {case:?}: expected a name of the interface the core bound, got {host:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&host),
                "case {case:?}: expected no zone of AWS's own, got {host:?}"
            );
            assert!(
                ::service_common::data_plane_addressing::is_host_shaped(&host),
                "case {case:?}: a published host must be host-shaped, got {host:?}"
            );
            seen.push(host);
        }
    }

    /// RULE: a label that is no `b-<id>` names no broker node at all.
    #[test]
    fn only_a_broker_index_label_names_a_node() {
        // The rows span the forms a first label comes in: the labels a cluster's own nodes
        // carry, an index no cluster lays out (still a label of the form), and the values that
        // are no such label — another naming of this service, an address literal's leading
        // octet, an empty label and a label carrying no number.
        let rows: &[(&str, &str, Option<i32>)] = &[
            ("the first node's label", "b-1", Some(1)),
            ("a two-digit index", "b-15", Some(15)),
            ("an index no cluster has", "b-9", Some(9)),
            ("the ZooKeeper naming", "z-1", None),
            ("an address literal's first octet", "127", None),
            ("the prefix alone", "b-", None),
            ("no label at all", "", None),
        ];
        for (case, label, expected) in rows {
            let read = broker_id_of_label(label);
            assert_eq!(
                read, *expected,
                "case {case:?}: expected {expected:?} for {label:?}, got {read:?}"
            );
        }
    }

    /// RULE: the zone a cluster's names are composed under is one this emulator answers in —
    /// the loopback zone the core binds its listeners on, or the name an operator serves this
    /// emulator under — and never a zone Amazon Web Services publishes its own endpoints in.
    #[test]
    fn the_announced_zone_is_one_this_emulator_answers_in() {
        let loopback = ::service_common::data_plane_addressing::LOOPBACK_ZONE;
        // The rows span the bases `OperationContext::endpoint` reports: a loopback literal with
        // a port, a name an operator serves this emulator under, a routable address, a
        // bracketed IPv6 literal, an emulator served on no port at all, and a base in a zone
        // AWS serves.
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", loopback),
            ("a name of its own", "https://emulator.test:39355", "emulator.test"),
            ("a routable address", "https://198.51.100.7:8443", loopback),
            ("a bracketed IPv6 literal", "https://[::1]:8443", loopback),
            (
                "an emulator served on no port",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                loopback,
            ),
            (
                "a base in a zone AWS serves",
                "https://kafka.us-west-2.amazonaws.com",
                loopback,
            ),
        ];
        for (case, base, expected) in rows {
            let zone = announced_zone_of_base(base);
            assert_eq!(
                &zone, expected,
                "case {case:?}: expected the zone {expected:?}, got {zone:?}"
            );
            let host = broker_endpoint_host(
                &cluster_dns_name("us-west-2", "demo", "a1b2c3.c4", &zone),
                1,
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&host),
                "case {case:?}: a published name must name no endpoint of AWS's own, got \
                 {host:?}"
            );
        }
    }
}
