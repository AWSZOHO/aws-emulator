// SPDX-License-Identifier: CC0-1.0

//! WHERE a cluster's connection endpoints are ANNOUNCED — the value `CreateCluster`
//! publishes and every read of that cluster reports, and the VPC connection endpoint
//! `GetVpcEndpointServiceName` reports beside the endpoint service's name.
//!
//! `Endpoint` is "The connection endpoint for the created cluster"
//! (`smithy_query(query="operation", operation="CreateCluster")`) and `ClusterVpcEndpoint`
//! is "The VPC connection endpoint for the cluster": neither is a label a client only reads,
//! but a host it then DIALS to reach that cluster's data plane. So neither may name anything
//! outside this emulator — a name in a zone Amazon Web Services publishes its own endpoints
//! in ([`addressing::AWS_ENDPOINT_DNS_SUFFIXES`]) resolves nowhere near this process or,
//! worse, at genuine infrastructure, so a client handed one leaves the emulated environment
//! carrying the credentials it holds and reaches no cluster at all.
//!
//! Both members therefore carry the SAME reading: the host of the one endpoint this process
//! answers its whole surface at ([`addressing::announced_dns_host`]). The cluster's own
//! `endpoint` is that host ([`cluster_endpoint`]), and so is its VPC CONNECTION endpoint
//! ([`cluster_vpc_endpoint`]) — where Amazon Web Services gives each cluster a private DNS
//! name of its own, this process has ONE address, and nothing in it answers for a SUB-NAME of
//! the host it is reached at. A name minted by prepending the cluster's own labels to a zone
//! identifies the cluster but resolves nowhere: a resolver answers the single name RFC 6761
//! reserves for the loopback interface and not labels prepended to it, and a zone an operator
//! serves this emulator under answers for that host and not for sub-names of it. A client
//! handed such a name reaches no cluster at all, which is the one thing a member whose purpose
//! is to be dialled may not do, and a recorded trace replayed against this emulator reports a
//! host under it as one the responder does not own.
//!
//! WHICH cluster a reply is about therefore travels where it can: in the request's own
//! `identifier`, in the cluster's ARN, and in the endpoint service's name beside this member.
//! A per-resource name is publishable where the resource's identity can travel in the PATH of
//! a URL this emulator serves; a bare host leaves the address as the only thing it can carry.
//!
//! The member is a HOSTNAME and nothing else — no scheme, no path and no port, which is also
//! all `Endpoint`'s and `ClusterVpcEndpoint`'s `^[a-zA-Z0-9.-]+$` admit
//! ([`is_endpoint_host`]) — so a client dials it on the database's own port, exactly as it
//! does the name Amazon Web Services publishes. WHICH port the core assigned a cluster's
//! listener is read off the plane the store holds beside the cluster record
//! ([`crate::state::ClusterDataPlane::served_endpoint`]), since no member of this reply can
//! carry one.
//!
//! What neither host carries is the endpoint service's NAME: which endpoint service fronts a
//! cluster is `com.amazonaws.{region}.dsql-{suffix}` and not a host at all
//! ([`crate::state::vpc_endpoint_service_name`]), and that one IS read off the stored cluster,
//! so the reply still names the cluster's own endpoint service.
//!
//! Nothing of a REQUEST moves either answer: where this emulator is served is a property of
//! the PROCESS and not of the host a request happened to carry — so the address the create
//! publishes and the address every later read reports cannot drift from one another.

use ::service_common::data_plane_addressing as addressing;

/// The DNS name a cluster's own data-plane endpoint is announced at, for the emulator serving
/// `ctx`: the host of the one endpoint this process answers on, with no port and no path
/// ([`announced_host`]).
///
/// The reading for the address of the cluster's own DATA PLANE — `CreateCluster`'s and
/// `GetCluster`'s `endpoint`, the host a client opens a database session on — so the address
/// the create publishes cannot drift onto one this process does not answer on. A cluster's
/// VPC connection endpoint is the same address, read the same way
/// ([`cluster_vpc_endpoint`]).
///
/// What it is read from is the tree's one statement of where this emulator answers
/// ([`::smithy_server_runtime::OperationContext::endpoint`], "the base URL a later request
/// addresses… Callers send normally signed requests to it"), so this service states no
/// second rule for it.
#[must_use]
pub fn cluster_endpoint(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    announced_host(ctx.endpoint().as_str())
}

/// The host a cluster is announced at for an emulator whose own endpoint is `served_base`:
/// the host of the endpoint this process answers on, with no port, because the member carries
/// a name a client dials on the database's own port rather than an address carrying one.
///
/// The workspace's one reading of that question
/// ([`addressing::announced_dns_host`]): an emulator that is served on no endpoint at all (one
/// embedded in another process, whose base names a host RFC 6761 reserves against resolution),
/// and one reached at an address no client can dial a cluster at (a bracketed IPv6 literal,
/// which no hostname member can carry, or a wildcard address naming no one interface), announce
/// the loopback zone instead ([`addressing::LOOPBACK_ZONE`]) — the interface the core binds its
/// listeners on, and the only name left that leads back here.
#[must_use]
pub fn announced_host(served_base: &str) -> String {
    addressing::announced_dns_host(served_base)
}

/// Whether `value` is a host `Endpoint`'s `^[a-zA-Z0-9.-]+$` admits
/// (`smithy_query(query="shape", shape="Endpoint")`), which `ClusterVpcEndpoint` — the member
/// `GetVpcEndpointServiceName` reports a cluster's VPC connection endpoint in — declares too.
#[must_use]
pub fn is_endpoint_host(value: &str) -> bool {
    !value.is_empty()
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '-'))
}

/// The VPC CONNECTION endpoint a cluster is reported at, for the emulator serving `ctx`: the
/// host of the one endpoint this process answers on, with no port — the very address the
/// cluster's own data-plane `endpoint` carries ([`cluster_endpoint`]), so the two members of
/// one cluster name one address and neither can drift onto a host nothing answers at.
///
/// `ClusterVpcEndpoint` is "The VPC connection endpoint for the cluster"
/// (`smithy_query(query="doc", shape="GetVpcEndpointServiceNameOutput",
/// member="clusterVpcEndpoint")`): a client resolves this value and then DIALS it, so the only
/// thing it may carry is a host this process is reached at (see the module docs for why a
/// cluster-labelled sub-name of that host is not one). WHICH cluster the reply is about is
/// carried by the request's `identifier` and by the endpoint service's name beside this
/// member; WHICH port the core assigned that cluster's listener is read off the plane the
/// store holds beside the cluster record.
#[must_use]
pub fn cluster_vpc_endpoint(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    cluster_endpoint(ctx)
}

/// Whether `host` is an address this emulator can ANNOUNCE for a client to dial: a host
/// `ClusterVpcEndpoint`'s and `Endpoint`'s pattern admits ([`is_endpoint_host`]), naming
/// neither an endpoint of Amazon Web Services' own nor every interface at once.
///
/// The workspace's one reading of that question
/// ([`addressing::is_announceable_host`]), which admits exactly the hosts those patterns do: a
/// wildcard bind (`0.0.0.0`, `::`) is the address of no single interface, so it is the one
/// address literal a listener reports that names nowhere to connect to.
#[must_use]
pub fn is_dialable_host(host: &str) -> bool {
    addressing::is_announceable_host(host)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cluster identifier of the form `ClusterId`'s `^[a-z0-9]{26}$` admits, and another, so
    /// no row below depends on one draw.
    const FIRST_CLUSTER: &str = "01m93hacn8xtx3p0wr6fwq7r0x";
    const SECOND_CLUSTER: &str = "abcdefghijklmnopqrstuvwxyz";

    /// RULE: the announced host is the host this emulator is served at, whatever form its
    /// endpoint takes — never a port, a scheme, a host no hostname member can carry, or a
    /// host Amazon Web Services publishes its own endpoints at.
    ///
    /// The rows span the forms an endpoint base takes: a loopback literal with a port, a
    /// name with another port, a name with no port, a routable address, a wildcard address
    /// (which names no one interface), a bracketed IPv6 literal (which no hostname member can
    /// carry), the base of an emulator served on no port at all, and a base in a zone Amazon
    /// Web Services serves.
    #[test]
    fn the_announced_host_is_the_host_this_emulator_is_served_at() {
        let loopback = addressing::LOOPBACK_ZONE;
        // (case, the base this emulator is served at, the host it announces)
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", "127.0.0.1"),
            ("a name with a port", "https://localhost:39355", "localhost"),
            ("a name with no port", "https://emulator-host", "emulator-host"),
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
                "https://dsql.us-west-2.on.aws",
                loopback,
            ),
        ];
        for (case, base, want) in rows {
            let announced = announced_host(base);
            assert_eq!(
                announced, *want,
                "case {case:?}: expected {want:?}, got {announced:?}"
            );
            assert!(
                is_endpoint_host(&announced),
                "case {case:?}: {announced:?} must satisfy Endpoint's pattern"
            );
        }
    }

    /// RULE: `Endpoint`'s pattern admits a hostname and nothing else — not a port, not a
    /// scheme, not a path, and not the brackets an IPv6 literal is written in.
    #[test]
    fn the_endpoint_pattern_admits_a_hostname_and_nothing_else() {
        // (case, the value, whether the pattern admits it)
        let rows: &[(&str, &str, bool)] = &[
            ("a loopback literal", "127.0.0.1", true),
            ("the loopback zone", "localhost", true),
            ("a hyphenated name", "emulator-host.internal", true),
            ("a host carrying a port", "127.0.0.1:9297", false),
            ("a bracketed IPv6 literal", "[::1]", false),
            ("a URL", "https://127.0.0.1:9297", false),
            ("a host carrying userinfo", "user@127.0.0.1", false),
            ("nothing at all", "", false),
        ];
        for (case, value, want) in rows {
            let admitted = is_endpoint_host(value);
            assert_eq!(
                admitted, *want,
                "case {case:?}: expected {want:?} for {value:?}, got {admitted:?}"
            );
        }
    }

    /// RULE: the host announced for a cluster's connection endpoints is the host this emulator
    /// is reached at and NOTHING prepended to it — a client resolves the value and then dials
    /// it, and nothing in this process answers for a sub-name of that host.
    ///
    /// The rows span every base this emulator can be served at, and each case is asserted
    /// against the labels the served authority itself carries: a resource-labelled name would
    /// carry more labels than the host does, and would lead a client that resolves it nowhere.
    #[test]
    fn the_announced_host_carries_no_label_of_a_resources_own() {
        let loopback = addressing::LOOPBACK_ZONE;
        // (case, the base this emulator is served at, the host it announces)
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", "127.0.0.1"),
            ("the loopback name", "https://localhost:39355", "localhost"),
            (
                "a name an operator serves it under",
                "https://emulator.test:39355",
                "emulator.test",
            ),
            ("a routable address", "https://198.51.100.7:8443", "198.51.100.7"),
            ("a bracketed IPv6 literal", "https://[::1]:8443", loopback),
            (
                "an emulator served on no port",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                loopback,
            ),
            (
                "a base in a zone Amazon Web Services serves",
                "https://dsql.us-west-2.on.aws",
                loopback,
            ),
        ];
        for (case, base, want) in rows {
            let host = announced_host(base);
            assert_eq!(host, *want, "case {case:?}: expected {want:?}, got {host:?}");
            assert!(
                is_endpoint_host(&host),
                "case {case:?}: {host:?} must satisfy ClusterVpcEndpoint's pattern"
            );
            assert!(
                is_dialable_host(&host),
                "case {case:?}: {host:?} must be an address a client can dial"
            );
            assert!(
                !addressing::addresses_an_aws_endpoint(&host),
                "case {case:?}: {host:?} must name no endpoint of Amazon Web Services' own"
            );
            // No cluster of this emulator's is a label of the announced host: the value is the
            // address this PROCESS answers at, which is the only thing a resolver leads back
            // here.
            for cluster in [FIRST_CLUSTER, SECOND_CLUSTER] {
                assert!(
                    !host.contains(cluster),
                    "case {case:?}: {host:?} must carry no cluster label ({cluster:?})"
                );
            }
        }
    }

    /// RULE: an address this emulator may announce for a client to dial is one the member's
    /// pattern admits, that names no endpoint of Amazon Web Services' own and that names one
    /// interface rather than every interface at once.
    #[test]
    fn only_an_address_a_client_can_dial_is_announced() {
        // (case, the value, whether it may be announced)
        let rows: &[(&str, &str, bool)] = &[
            ("a loopback literal", "127.0.0.1", true),
            ("the loopback zone", "localhost", true),
            ("a routable address", "198.51.100.7", true),
            ("the IPv4 wildcard bind", "0.0.0.0", false),
            ("the IPv6 wildcard bind", "::", false),
            ("a bracketed IPv6 literal", "[::1]", false),
            ("a host carrying a port", "127.0.0.1:9297", false),
            ("an endpoint of Amazon Web Services' own", "dsql.us-west-2.on.aws", false),
            ("nothing at all", "", false),
        ];
        for (case, value, want) in rows {
            let announceable = is_dialable_host(value);
            assert_eq!(
                announceable, *want,
                "case {case:?}: expected {want:?} for {value:?}, got {announceable:?}"
            );
        }
    }
}
