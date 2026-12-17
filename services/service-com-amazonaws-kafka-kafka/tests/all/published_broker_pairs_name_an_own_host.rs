// SPDX-License-Identifier: CC0-1.0

//! WHOSE host a published broker pair carries, driven end to end over the same
//! `MultiServiceRouter` the emulator serves from (the shared harness in
//! `tests/all/kafka_harness.rs`).
//!
//! RULE under test: every `host:port` this service publishes for a client to CONNECT TO — each
//! entry of each `bootstrapBrokerString*` member, and every broker address the data plane behind
//! one of them reports — names a SOCKET THIS EMULATOR BOUND: the interface a core listener of its
//! own is accepting on, at that listener's port
//! (`service_common::data_plane_addressing::authority_names_a_bound_socket`). A published address
//! is handed to a client that holds nothing of this emulator's naming: it goes to that client's
//! OWN resolver and then to its socket, and a resolver answers the single label the loopback zone
//! reserves and not labels prepended to it
//! (`service_common::data_plane_addressing::announced_dns_host` states that reading for the whole
//! workspace) — so a host MINTED under that zone is no address at all, however well formed.
//!
//! The other half of the rule, asserted here beside it: a broker node's own
//! `b-<index>.<cluster DNS name>` name is not lost. It stays that node's IDENTITY — `ListNodes`
//! reports it, one per node, and the register of the planes this emulator serves in process
//! answers it as that node's broker at the method's port — it is simply not the host of a pair a
//! foreign client is told to dial.
//!
//! What this adds to the suites beside it: `bootstrap_broker_cardinality` counts the entries,
//! `bootstrap_broker_ports` pins the per-method port, `bootstrap_endpoints_are_served_here` and
//! `bootstrap_addresses_dialled_as_published` open sessions through this crate's shared Kafka
//! client (which dials a pair's PORT on the loopback literal), and
//! `bootstrap_host_is_resolved_and_answered` asks the in-process register — none of them asks
//! whether the HOST a pair carries is one this emulator is reached at by a client that was taught
//! nothing, which is the only kind of client a published address exists for.
//!
//! The rows differ along what the rule generalises over: how many broker nodes stand behind one
//! published address (one, two, three, and the model's own maximum of fifteen), how many client
//! subnets they are spread over, and which access-method families the cluster publishes — in the
//! clear, over TLS, over each SASL mechanism, and the public, multi-VPC and dual-stack siblings of
//! those. The boundary is the cluster kind that holds no broker node of its own (MSK Serverless),
//! which publishes the one endpoint it stands behind.

use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, ToSocketAddrs};

use ::service_common::dialable_data_planes::DialablePlanes;
use ::tokio::net::TcpStream;
use service_com_amazonaws_kafka_kafka::state::broker_plane::addressing::broker_id_of_label;

use crate::bootstrap_broker_cardinality::{published, split};
use crate::bootstrap_hosts_name_each_broker::reported_names;
use crate::kafka_harness::{ClusterRequest, Emulator};

/// Assert the platform's OWN resolver — which this process has taught nothing — answers `host`
/// with the interface the core binds this emulator's listeners on.
///
/// `pub(crate)` because the suites that ask what a published host resolves to share this one
/// reading of it rather than each keeping a copy.
pub(crate) fn assert_the_name_resolves_here(host: &str, case: &str) {
    let answered: Vec<IpAddr> = (host.trim_matches(['[', ']']), 0_u16)
        .to_socket_addrs()
        .map(|addresses| addresses.map(|address| address.ip()).collect())
        .unwrap_or_default();
    assert!(
        !answered.is_empty() && answered.iter().all(IpAddr::is_loopback),
        "case {case:?}: expected the platform's own resolver to answer {host:?} with the \
         interface this emulator's listeners are bound on, got {answered:?}"
    );
}

/// Assert `authority` is a pair a client that holds nothing of this emulator's own naming can
/// use: the workspace's reading of an address published for a plane served on a core listener
/// (the interface the core bound, at that listener's port), the host named as an own host and
/// not as a label under the zone this emulator announces its names in, and the platform's own
/// resolver answering it here.
///
/// `pub(crate)` because the suites that read a published Kafka address share this one reading
/// of it rather than each keeping a copy.
pub(crate) fn assert_the_pair_names_a_bound_socket(authority: &str, case: &str) {
    assert!(
        ::service_common::data_plane_addressing::authority_names_a_bound_socket(authority),
        "case {case:?}: expected a host:port this emulator accepts connections at, got \
         {authority:?}"
    );
    let host = ::service_common::data_plane_addressing::host_only(authority).to_string();
    // The emulator's OWN host: the interface the core bound, by its own reading of that
    // question.
    assert!(
        ::service_common::data_plane_addressing::host_names_the_bound_interface(&host),
        "case {case:?}: expected the host of the interface this emulator's listeners are bound \
         on, got {host:?}"
    );
    // And NOT a name minted by prepending labels to the zone this emulator announces its own
    // names in: a resolver answers the single label that zone reserves, so such a name is one
    // only this process can answer.
    let zone = ::service_common::data_plane_addressing::LOOPBACK_ZONE;
    assert!(
        !host
            .to_ascii_lowercase()
            .trim_end_matches('.')
            .ends_with(&format!(".{zone}")),
        "case {case:?}: expected the host this emulator is reached at rather than a name minted \
         under the {zone:?} zone, got {host:?}"
    );
    assert!(
        !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&host),
        "case {case:?}: a published host must name no endpoint of AWS's own, got {host:?}"
    );
    assert!(
        ::service_common::data_plane_addressing::is_host_shaped(&host),
        "case {case:?}: a published host must be host-shaped, got {host:?}"
    );
    assert_the_name_resolves_here(&host, case);
}

/// One row: the cluster to stand up, how many broker nodes it holds, whether it is created
/// through the serverless body, and one member it is known to publish — which is what the wait
/// below looks for.
struct Row {
    case: &'static str,
    name: &'static str,
    brokers: i32,
    serverless: bool,
    created: ClusterRequest,
    awaited: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // `NumberOfBrokerNodes` is `__integerMin1Max15`, so one node is the published
            // minimum: one pair, in the clear and over TLS.
            case: "one broker node reached in the clear and over TLS",
            name: "own-host-one",
            brokers: 1,
            serverless: false,
            created: ClusterRequest {
                client_broker: Some("TLS_PLAINTEXT"),
                unauthenticated: Some(true),
                brokers: 1,
                subnets: vec!["subnet-a"],
                ..ClusterRequest::named("own-host-one")
            },
            awaited: "bootstrapBrokerString",
        },
        Row {
            // The shape the e2e sequence this suite answers drives: a SASL/SCRAM cluster whose
            // advertised string a foreign client takes to its own resolver.
            case: "two broker nodes reached over both SASL mechanisms",
            name: "own-host-two",
            brokers: 2,
            serverless: false,
            created: ClusterRequest {
                client_broker: Some("TLS"),
                sasl_scram: Some(true),
                sasl_iam: Some(true),
                brokers: 2,
                subnets: vec!["subnet-a", "subnet-b"],
                ..ClusterRequest::named("own-host-two")
            },
            awaited: "bootstrapBrokerStringSaslScram",
        },
        Row {
            // Every remaining member family: the public and multi-VPC siblings of a scheme are
            // access methods of their own, and a dual-stack cluster offers each method it
            // publishes over both network layers.
            case: "three broker nodes published publicly, over multi-VPC and on both layers",
            name: "own-host-three",
            brokers: 3,
            serverless: false,
            created: ClusterRequest {
                client_broker: Some("TLS"),
                tls_auth: Some(true),
                sasl_iam: Some(true),
                public_access: Some("SERVICE_PROVIDED_EIPS"),
                vpc_tls: Some(true),
                vpc_iam: Some(true),
                network_type: Some("DUAL"),
                brokers: 3,
                subnets: vec!["subnet-a", "subnet-b", "subnet-c"],
                ..ClusterRequest::named("own-host-three")
            },
            awaited: "bootstrapBrokerStringPublicSaslIam",
        },
        Row {
            // The model's own maximum: the most nodes one published address stands for, and
            // where a node's index label carries two digits.
            case: "the largest cluster the model admits, in one subnet",
            name: "own-host-fifteen",
            brokers: 15,
            serverless: false,
            created: ClusterRequest {
                client_broker: Some("TLS_PLAINTEXT"),
                unauthenticated: Some(true),
                brokers: 15,
                subnets: vec!["subnet-a"],
                ..ClusterRequest::named("own-host-fifteen")
            },
            awaited: "bootstrapBrokerString",
        },
        Row {
            // The boundary: MSK Serverless provisions its brokers itself, so it holds no node
            // of its own and publishes the one endpoint it stands behind, on its one method.
            case: "an MSK Serverless cluster authenticating with IAM",
            name: "own-host-serverless",
            brokers: 1,
            serverless: true,
            created: ClusterRequest::named("own-host-serverless"),
            awaited: "bootstrapBrokerStringSaslIam",
        },
    ]
}

/// RULE: see the module docs.
#[tokio::test]
async fn every_published_pair_carries_a_host_this_emulator_is_reached_at() {
    let emulator = Emulator::new();
    let rows = rows();
    let mut clusters = Vec::new();
    // Created first, together: the move out of `CREATING` is one the CLOCK owes each cluster,
    // so the rows serve their spans alongside each other rather than one after another.
    for row in &rows {
        clusters.push(match row.serverless {
            true => {
                emulator
                    .create_serverless_ok(
                        row.name,
                        &[vec!["subnet-0a1b2c3d", "subnet-1b2c3d4e"]],
                        Some(true),
                    )
                    .await
            }
            false => emulator.create_ok(&row.created).await,
        });
    }
    let planes = DialablePlanes::of(&*emulator.engine)
        .expect("the engine vends the register of the planes it serves");

    for (row, cluster) in rows.iter().zip(&clusters) {
        let case = row.case;
        // A cluster still provisioning publishes no endpoints, and that move is one the clock
        // owes it, so this LOOKS AGAIN until it publishes rather than waiting out a span.
        emulator
            .published_bootstrap(cluster, row.awaited, case)
            .await;
        let members = published(&emulator, cluster, case).await;
        assert!(
            members.iter().any(|(member, _)| member == row.awaited),
            "case {case:?}: expected {} to be published, got {members:?}",
            row.awaited
        );

        let mut ports: BTreeSet<u16> = BTreeSet::new();
        let mut dialled = 0_usize;
        for (member, pairs) in &members {
            let probe = format!("{case} / {member}");
            // One pair per broker node the cluster holds: what a client that splits the string
            // counts is the cluster's nodes.
            assert_eq!(
                pairs.len(),
                usize::try_from(row.brokers).unwrap_or_default(),
                "case {probe:?}: expected one hostname:port pair per broker node, got {pairs:?}"
            );
            for pair in pairs.iter().collect::<BTreeSet<&String>>() {
                let (_host, port) = split(pair, &probe);
                assert_the_pair_names_a_bound_socket(pair, &probe);
                // And the pair is ACCEPTED: the assertion above has pinned the published host
                // to the interface the core bound — the loopback one for these rows, which the
                // platform's own resolver answers it with — so the connection is opened to that
                // interface, named as a literal on the line that opens it, on the port the pair
                // carries.
                let accepted = TcpStream::connect(("127.0.0.1", port)).await;
                assert!(
                    accepted.is_ok(),
                    "case {probe:?}: {pair:?} must accept a connection as published, got {:?}",
                    accepted.err()
                );
                ports.insert(port);
                dialled += 1;
            }
        }
        assert!(
            dialled > 0,
            "case {case:?}: every row must publish an address to dial"
        );

        // The IDENTITY half: a node's own name is still reported for it, one per node, under
        // the one cluster DNS name they share — and the register of the planes this emulator
        // serves in process answers each of those names as that node's broker, which is where a
        // name can be told apart at all. A serverless cluster holds no broker node of its own,
        // so it reports no such name.
        if row.serverless {
            continue;
        }
        let held: BTreeMap<i32, String> = reported_names(&emulator, cluster, case).await;
        let labels: BTreeSet<String> = (1..=row.brokers)
            .map(|id| {
                let name = held
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| panic!("case {case:?}: ListNodes reported no broker {id}"));
                let (label, suffix) = name.split_once('.').unwrap_or_else(|| {
                    panic!("case {case:?}: expected broker {id}'s own b-<index> name, got {name:?}")
                });
                assert_eq!(
                    broker_id_of_label(label),
                    Some(id),
                    "case {case:?}: expected broker {id}'s label to read back as its id, got \
                     {name:?}"
                );
                assert!(
                    !suffix.is_empty(),
                    "case {case:?}: broker {id}'s name must sit under the cluster's own DNS \
                     name, got {name:?}"
                );
                for port in &ports {
                    assert!(
                        planes.dialable(&name, *port).is_some(),
                        "case {case:?}: broker {id}'s own name {name:?} must be answered as that \
                         node at the method's port {port}"
                    );
                }
                label.to_ascii_lowercase()
            })
            .collect();
        assert_eq!(
            labels.len(),
            usize::try_from(row.brokers).unwrap_or_default(),
            "case {case:?}: expected a name of its own for every broker node, got {held:?}"
        );
    }
}
