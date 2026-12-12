// SPDX-License-Identifier: CC0-1.0

//! What an Aurora GLOBAL DATABASE publishes for its WRITER endpoint is ONE composition, and no
//! name under a DNS suffix of this process's own.
//!
//! The rule under test: **`GlobalCluster$Endpoint` is "the writer endpoint for the new global
//! database cluster", a value a client RESOLVES and then DIALS, so this front door mints no name
//! under a suffix of its own for it — nothing on the machine a client runs on resolves such a
//! name — but publishes the one host this process answers those writer sessions at, composed by a
//! single reading (`crate::state::global_cluster_endpoint_host`): the current primary member
//! cluster's own published writer host, else the host the create reached this emulator at in the
//! spelling the caller that was handed it can address, else the name RFC 6761 reserves for the
//! interface the core binds on — the last covering a call that reached this process at no address
//! of its own, which includes one addressed to a host of AWS's own. Never a port, this shape
//! carrying none, and never a host in a zone AWS serves.**
//!
//! What this suite drives is the SERVICE publishing through that one reading over the wire, for
//! every CLASS of address a create arrives at: this service's own AWS host, both loopback
//! literals, the loopback by name, a host an operator serves this emulator at, and a host that
//! names some service by the front door's own reading (`emulator_server::service_from_host`) —
//! the last two being the classes
//! `service_common::data_plane_addressing::reached_emulator_endpoint` tells apart — and that the
//! address survives the read a later client makes. The composition's own rows, and the branch a
//! PRIMARY member cluster's writer host answers, are covered where they already live: the unit
//! table of `crate::state::global_cluster_endpoint_host` and the sibling suite below.
//!
//! Each published host is held to the shared endpoint-shape rule of this test target
//! ([`assert_own_endpoint_host`]) — the one every suite that reads an endpoint member of a served
//! resource asserts. ONE row cannot be: a create that reached this emulator at a host an operator
//! serves it at is published THAT host, which is a name of more than one label and no spelling of
//! the loopback interface, so the shared rule's "an address of the interface the core bound, not a
//! name beneath one" cannot hold for it. It is still an address its own caller dials, because it
//! is the very authority that caller addressed, which is what the row asserts instead.
//!
//! `global_cluster_writer_endpoint.rs` drives the membership half of the rule (a member joining,
//! the promotion that moves the primary, the detach that empties the global database, and a
//! session opened on the published pair); this suite is the reached-address half and asserts
//! nothing about membership, so neither restates the other.
//!
//! The awsQuery harness (the router, the addressed call, the status assertion and the element
//! readers) is `db_instances`'; nothing here restates it.

use crate::db_clusters::assert_own_endpoint_host;
use crate::db_instances::{
    call_addressed_to, emulator, expect_ok, optional_text, text, AWS_ENDPOINT, REGION,
};
use smithy_server_runtime::MultiServiceRouter;

/// One class of address a create arrives at, and the host a global database created by it
/// publishes.
struct ReachedCase {
    case: &'static str,
    /// The endpoint the client is configured with, which is the address its request reached
    /// this emulator at.
    addressed_to: &'static str,
    /// The `GlobalClusterIdentifier` this row creates.
    identifier: &'static str,
    /// The engine the global database runs, spanning both engine families a global database of
    /// this front door's own control plane is created with.
    engine: &'static str,
    /// The host the row's global database publishes while it holds no member cluster.
    published: &'static str,
    /// Whether the row's create reached this emulator at a host of the operator's own, which is
    /// published as the caller addressed it and so sits outside the shared endpoint-shape rule
    /// (see the module docs).
    reached_an_operators_host: bool,
}

/// The classes of address a create reaches this emulator at.
const REACHED_CASES: &[ReachedCase] = &[
    ReachedCase {
        case: "a create addressed to this service's own AWS host",
        addressed_to: AWS_ENDPOINT,
        identifier: "emu-grae-aws-host",
        engine: "aurora-mysql",
        // A caller that resolves AWS's own hostnames reached this process at no address of its
        // own, so what is published is the interface the core binds on.
        published: "localhost",
        reached_an_operators_host: false,
    },
    ReachedCase {
        case: "a create that reached the IPv4 loopback literal",
        addressed_to: "https://127.0.0.1:9297/",
        identifier: "emu-grae-loopback",
        engine: "aurora-postgresql",
        published: "127.0.0.1",
        reached_an_operators_host: false,
    },
    ReachedCase {
        case: "a create that reached the IPv6 loopback",
        addressed_to: "https://[::1]:9297/",
        identifier: "emu-grae-ipv6",
        engine: "aurora-mysql",
        published: "[::1]",
        reached_an_operators_host: false,
    },
    ReachedCase {
        case: "a create that reached this emulator by the loopback name",
        addressed_to: "https://localhost:41509/",
        identifier: "emu-grae-by-name",
        engine: "aurora-postgresql",
        published: "localhost",
        reached_an_operators_host: false,
    },
    ReachedCase {
        case: "a create that reached a host an operator serves this emulator at",
        addressed_to: "https://localhost.emulator.internal:9297/",
        identifier: "emu-grae-operator-host",
        engine: "aurora-mysql",
        published: "localhost.emulator.internal",
        reached_an_operators_host: true,
    },
    ReachedCase {
        case: "a create that reached a host naming some service",
        addressed_to: "https://db.example.invalid:443/",
        identifier: "emu-grae-names-a-service",
        engine: "aurora-postgresql",
        // Such a host keeps answering as the service it names, so it is no address of this
        // emulator to publish either.
        published: "localhost",
        reached_an_operators_host: false,
    },
];

/// The authority of `endpoint`, the URL a row's client is configured with, without its port: the
/// host that caller dials this emulator at.
fn addressed_host(endpoint: &str) -> &str {
    let authority =
        ::service_common::data_plane_addressing::url_authority(endpoint).trim_end_matches('/');
    ::service_common::data_plane_addressing::host_only(authority)
}

/// Hold `endpoint`, the host the global database of `row` publishes, to the endpoint-shape rule
/// that applies to it: the shared one for every row whose published host is a spelling of the
/// interface the core binds on, and for the row published a host of the operator's own, that it
/// is the very authority that caller addressed, carries no port, and sits in no zone AWS serves.
fn assert_the_published_host_is_dialable(row: &ReachedCase, what: &str, endpoint: &str) {
    let case = row.case;
    if !row.reached_an_operators_host {
        assert_own_endpoint_host(case, &format!("global writer ({what})"), endpoint);
        return;
    }
    assert_eq!(
        endpoint,
        addressed_host(row.addressed_to),
        "case {case:?}: {what}: expected the host this caller addressed this emulator at, got \
         {endpoint:?}"
    );
    assert!(
        ::service_common::data_plane_addressing::addressed_port(Some(endpoint)).is_none(),
        "case {case:?}: {what}: an endpoint member carries no port of its own, got {endpoint:?}"
    );
    assert!(
        !::service_common::data_plane_addressing::addresses_an_aws_endpoint(endpoint),
        "case {case:?}: {what}: a global database of this process publishes no host in a zone AWS \
         serves, got {endpoint:?}"
    );
}

/// The `Endpoint` the global database `identifier` publishes, read back through
/// `DescribeGlobalClusters` addressed to `addressed_to`.
async fn described_endpoint(
    router: &MultiServiceRouter,
    case: &str,
    addressed_to: &str,
    identifier: &str,
) -> String {
    let described = expect_ok(
        case,
        call_addressed_to(
            router,
            addressed_to,
            REGION,
            "DescribeGlobalClusters",
            &[("GlobalClusterIdentifier", identifier.to_string())],
        )
        .await,
    );
    text(&described, "Endpoint")
}

/// RULE: a global database holding no member cluster publishes the host the create reached this
/// emulator at — the reserved loopback name where that call reached it at no address of its own —
/// and the read of that global database publishes the same host.
#[tokio::test]
async fn the_writer_endpoint_is_the_address_the_create_reached_this_emulator_at() {
    for row in REACHED_CASES {
        let case = row.case;
        let router = emulator();
        // "You can create a global database that is initially empty": it holds no member
        // cluster, so what is published is the address the call itself arrived at.
        let created = expect_ok(
            case,
            call_addressed_to(
                &router,
                row.addressed_to,
                REGION,
                "CreateGlobalCluster",
                &[
                    ("GlobalClusterIdentifier", row.identifier.to_string()),
                    ("Engine", row.engine.to_string()),
                ],
            )
            .await,
        );
        let endpoint = optional_text(&created, "Endpoint").unwrap_or_else(|| {
            panic!("case {case:?}: a global database publishes a writer endpoint, got {created}")
        });
        assert_eq!(
            endpoint, row.published,
            "case {case:?}: expected the writer plane's host {:?}, got {endpoint:?}",
            row.published
        );
        assert_the_published_host_is_dialable(
            row,
            "the create of an empty global database",
            &endpoint,
        );
        let read_back = described_endpoint(&router, case, row.addressed_to, row.identifier).await;
        assert_eq!(
            read_back, endpoint,
            "case {case:?}: the read must publish the host the create did, got {read_back:?}"
        );
    }
}
