// SPDX-License-Identifier: CC0-1.0

//! HOW a bootstrap string NAMES the brokers it lists, driven end to end over the same
//! `MultiServiceRouter` the emulator serves from (the shared harness in
//! `tests/all/kafka_harness.rs`).
//!
//! RULE under test: Amazon MSK publishes each broker node of a cluster by its own per-broker DNS
//! name — the node's `b-<index>` label on the ONE cluster DNS name every node of that cluster
//! shares, the name `ListNodes` reports for it — so every entry of every `bootstrapBrokerString*`
//! member is that name with the access method's single port: the FIRST dot-component of an
//! entry's host is the `b-<index>` label of a distinct broker node, and everything behind that
//! first dot is one identical remainder, the cluster's own DNS name. Those names RESOLVE for the
//! client that reads them: composed under the zone this emulator announces its own names in, the
//! platform's own resolver answers each of them with the interface the core bound that method's
//! socket on, and a broker of the cluster answers the Apache Kafka wire protocol at the pair as
//! published. A `b-<index>` the cluster does NOT have names nothing: no entry of any member
//! carries it, and `ListNodes` reports no node under it.
//!
//! What this adds to the suites beside it: `bootstrap_broker_cardinality` counts the entries,
//! `bootstrap_broker_ports` pins the per-method port, `bootstrap_endpoints_are_served_here` dials
//! them and `broker_endpoint_names` asks whether `ListNodes` and the register agree — none of them
//! asserts the FORM of the published host (a broker index label on one shared cluster DNS name),
//! which is what a client that derives a broker's index, strips the cluster name off an entry or
//! follows a broker through DNS reads off the string.
//!
//! The rows differ along what the rule generalises over: how many broker nodes the cluster holds
//! (one, two, three, and the model's own maximum of fifteen, where an index label carries two
//! digits), how many client subnets they are spread over, which access methods the cluster
//! publishes (in the clear, over TLS, over each SASL mechanism, and the public, multi-VPC and
//! dual-stack siblings of those), and the cluster NAME the shared remainder is minted from (short,
//! hyphenated, and one written in another case).

use std::collections::{BTreeMap, BTreeSet};
use std::net::{IpAddr, ToSocketAddrs};

use service_com_amazonaws_kafka_kafka::state::broker_plane::addressing::broker_id_of_label;

use crate::bootstrap_broker_cardinality::{published, split};
use crate::bootstrap_endpoints_are_served_here::encrypted;
use crate::bootstrap_hosts_name_each_broker::reported_names;
use crate::broker_data_plane::Client;
use crate::kafka_harness::{ClusterRequest, Emulator};

/// One row: the cluster to stand up, how many broker nodes it holds, and one member it is known
/// to publish — which is what the wait below looks for.
struct Row {
    case: &'static str,
    brokers: i32,
    created: ClusterRequest,
    awaited: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // `NumberOfBrokerNodes` is `__integerMin1Max15`, so one node is the published
            // minimum: one name, and no sibling to be told apart from.
            case: "one broker node in one subnet, in the clear and over TLS",
            brokers: 1,
            created: ClusterRequest {
                client_broker: Some("TLS_PLAINTEXT"),
                unauthenticated: Some(true),
                brokers: 1,
                subnets: vec!["subnet-a"],
                ..ClusterRequest::named("named-brokers-one")
            },
            awaited: "bootstrapBrokerString",
        },
        Row {
            // The shape the issue this suite answers was filed against: two nodes over two
            // subnets, admitted through SASL/IAM over TLS.
            case: "two broker nodes over two subnets, on both SASL mechanisms",
            brokers: 2,
            created: ClusterRequest {
                client_broker: Some("TLS"),
                sasl_scram: Some(true),
                sasl_iam: Some(true),
                brokers: 2,
                subnets: vec!["subnet-a", "subnet-b"],
                ..ClusterRequest::named("named-brokers-two")
            },
            awaited: "bootstrapBrokerStringSaslIam",
        },
        Row {
            // Every remaining member family at once: the public and multi-VPC siblings of a
            // scheme are access methods of their own, and a dual-stack cluster offers each
            // method it publishes over both network layers. The cluster name is written in
            // another case, which the shared remainder is folded through.
            case: "three broker nodes published publicly, over multi-VPC and on both layers",
            brokers: 3,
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
                ..ClusterRequest::named("Named-Brokers-Three")
            },
            awaited: "bootstrapBrokerStringPublicSaslIam",
        },
        Row {
            // The largest cluster the model admits, which is where an index label carries two
            // digits — so a reader that compares labels as text or takes one character is wrong
            // here and nowhere else.
            case: "the largest cluster the model admits, on SASL/SCRAM",
            brokers: 15,
            created: ClusterRequest {
                client_broker: Some("TLS"),
                sasl_scram: Some(true),
                brokers: 15,
                subnets: vec!["subnet-a"],
                ..ClusterRequest::named("named-brokers-fifteen-node-cluster")
            },
            awaited: "bootstrapBrokerStringSaslScram",
        },
    ]
}

/// The broker index label and the cluster DNS name an entry's host spells, as a client reads them:
/// the part before the FIRST dot, and the part behind it.
fn label_and_cluster_name(host: &str, case: &str) -> (String, String) {
    let (label, cluster) = host.split_once('.').unwrap_or_else(|| {
        panic!("case {case:?}: expected a per-broker DNS name of the form b-<index>.<cluster DNS name>, got {host:?}")
    });
    (label.to_ascii_lowercase(), cluster.to_ascii_lowercase())
}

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

/// RULE: see the module docs.
#[tokio::test]
async fn every_bootstrap_entry_names_one_broker_under_the_clusters_own_dns_name() {
    let emulator = Emulator::new();
    let rows = rows();
    let mut clusters = Vec::new();
    // Created first, together: the move out of `CREATING` is one the CLOCK owes each cluster, so
    // the rows serve their spans alongside each other rather than one after another.
    for row in &rows {
        clusters.push(emulator.create_ok(&row.created).await);
    }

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
        // The names the control plane holds for the nodes, which every entry below has to carry:
        // `ListNodes` reports each node's own `b-<index>` name under the cluster's one DNS name.
        let held: BTreeMap<i32, String> = reported_names(&emulator, cluster, case).await;

        for (member, pairs) in &members {
            let probe = format!("{case} / {member}");
            // ONE ENTRY PER BROKER NODE: what a client that splits the string counts is the
            // cluster's nodes.
            assert_eq!(
                pairs.len(),
                usize::try_from(row.brokers).unwrap_or_default(),
                "case {probe:?}: expected one hostname:port pair per broker node, got {pairs:?}"
            );
            let mut labels: BTreeSet<String> = BTreeSet::new();
            let mut cluster_names: BTreeSet<String> = BTreeSet::new();
            let mut ports: BTreeSet<u16> = BTreeSet::new();
            for pair in pairs {
                let (host, port) = split(pair, &probe);
                let (label, cluster_name) = label_and_cluster_name(&host, &probe);
                // The host is a NAME, not an address literal: its first component is a broker
                // index label, which no octet of an address is.
                assert!(
                    host.trim_matches(['[', ']']).parse::<IpAddr>().is_err(),
                    "case {probe:?}: expected a per-broker name rather than an address literal, \
                     got {pair:?}"
                );
                // And it is the very name the control plane reports for that node, so the entry
                // a client took addresses a node it can also read about.
                assert!(
                    held.values()
                        .any(|name| name.eq_ignore_ascii_case(&host)),
                    "case {probe:?}: expected one of the node names {held:?}, got {pair:?}"
                );
                assert_the_name_resolves_here(&host, &probe);
                // The label reads back as a broker id through the one reader this crate keeps of
                // it, and that id is a node the cluster holds.
                let id = broker_id_of_label(&label).unwrap_or_else(|| {
                    panic!("case {probe:?}: expected a b-<index> label, got {pair:?}")
                });
                assert!(
                    (1..=row.brokers).contains(&id),
                    "case {probe:?}: expected a broker index the cluster holds, got {pair:?}"
                );
                labels.insert(label);
                cluster_names.insert(cluster_name);
                ports.insert(port);
            }
            // THE LABELS ARE THE BROKER INDEXES, one per node of the cluster.
            assert_eq!(
                labels,
                (1..=row.brokers)
                    .map(|id| format!("b-{id}"))
                    .collect::<BTreeSet<String>>(),
                "case {probe:?}: expected the broker index labels of the cluster's nodes, got \
                 {pairs:?}"
            );
            // AND ONE CLUSTER DNS NAME BEHIND THEM, identical in every entry: that remainder is
            // what a client strips a broker label off to name the cluster itself.
            assert_eq!(
                cluster_names.len(),
                1,
                "case {probe:?}: expected one shared cluster DNS name behind the index labels, \
                 got {cluster_names:?} in {pairs:?}"
            );
            // The PORT is the method's, shared by every entry.
            assert_eq!(
                ports.len(),
                1,
                "case {probe:?}: expected every entry to carry the method's one port, got \
                 {ports:?} in {pairs:?}"
            );
            // A BROKER INDEX THE CLUSTER DOES NOT HAVE names nothing of it: no entry carries it,
            // and the control plane reports no node under it either.
            let cluster_name = cluster_names
                .iter()
                .next()
                .cloned()
                .unwrap_or_else(|| panic!("case {probe:?}: no cluster DNS name in {pairs:?}"));
            let unlisted = format!("b-{}.{cluster_name}", row.brokers + 1);
            assert!(
                !pairs
                    .iter()
                    .any(|pair| pair.to_ascii_lowercase().starts_with(&unlisted)),
                "case {probe:?}: expected no entry for a broker index the cluster does not have, \
                 got {unlisted:?} in {pairs:?}"
            );
            assert!(
                !held
                    .values()
                    .any(|name| name.eq_ignore_ascii_case(&unlisted)),
                "case {probe:?}: expected no node named {unlisted:?}, got {held:?}"
            );

            // And the pair AS PUBLISHED is answered: a broker of this cluster negotiates the
            // Apache Kafka protocol there, over the wire that access method is served on — so the
            // name is an address and not a decoration.
            for pair in pairs.iter().collect::<BTreeSet<&String>>() {
                let session = format!("{probe} / {pair}");
                let mut client = match encrypted(member) {
                    true => Client::tls(&session, pair).await,
                    false => Client::plaintext(&session, pair).await,
                };
                let negotiated = client.api_versions(&session).await;
                assert_eq!(
                    negotiated.error_code, 0,
                    "case {session:?}: the broker behind {pair:?} must negotiate ApiVersions, got \
                     error {}",
                    negotiated.error_code
                );
            }
        }
    }
}
