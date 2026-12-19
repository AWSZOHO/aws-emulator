// SPDX-License-Identifier: CC0-1.0

//! WHEN a cluster publishes its ZooKeeper connect strings.
//!
//! RULE under test: `ZookeeperConnectString` (and its TLS sibling) name the metadata
//! endpoints of the cluster's ensemble, and those endpoints exist only once the
//! service has finished provisioning it — so the members are ABSENT from every read
//! taken before the cluster reaches `ACTIVE`, and present from then on. A client
//! that keys off the member's presence therefore learns the endpoints exist exactly
//! when they do, rather than being handed addresses for brokers that are not up.
//!
//! The rows differ along what the rule generalises over: how many brokers the
//! cluster is created with, which create minted it (the V1 one and the V2 one's
//! provisioned body), and which reader is asked — `DescribeCluster`, which carries
//! the members inline, and `DescribeClusterV2`, which nests them in the provisioned
//! detail.
//!
//! Nothing here waits out a span: every read is taken by LOOKING AGAIN until the
//! state the clock owes the cluster is reported, so the rule is checked over
//! whatever reads a run happens to take.
//!
//! The router and the `Reply` wrapper come from [`crate::kafka_harness`].

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::kafka_harness::{Emulator, Reply};

/// How long this suite waits for the `ACTIVE` the clock owes a cluster before it
/// calls the emulator broken: far longer than the span the service owes that
/// transition, so the deadline says nothing about how fast the host runs.
const ACTIVE_DEADLINE: Duration = Duration::from_secs(60);

/// The cadence an unsettled cluster is re-read at — a probing interval, not a bound
/// on the transition.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The two readers, as (name, the pointer each reports the cluster at).
const READERS: &[(&str, &str)] = &[
    ("DescribeCluster", "/clusterInfo"),
    ("DescribeClusterV2", "/clusterInfo/provisioned"),
];

/// The state a read reports, and whether it carried each connect string.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Read {
    state: String,
    connect_strings: Vec<String>,
}

/// The reads of one round, each tagged with the reader that took it.
type Round<'a> = Vec<(&'a str, Read)>;

/// What `reply` reports for the cluster at `at`, with the state read off the shared
/// identity members (`DescribeClusterV2` reports the state beside the per-kind
/// detail rather than inside it).
fn read_of(reply: &Reply, at: &str) -> Read {
    let detail = reply.at(at).clone();
    Read {
        state: reply
            .at("/clusterInfo/state")
            .as_str()
            .unwrap_or_default()
            .to_string(),
        connect_strings: ["zookeeperConnectString", "zookeeperConnectStringTls"]
            .iter()
            .filter_map(|member| detail.get(*member).and_then(Value::as_str))
            .map(str::to_string)
            .collect(),
    }
}

/// RULE: no read before `ACTIVE` carries a connect string, and the `ACTIVE` read
/// carries both.
#[tokio::test]
async fn the_zookeeper_connect_strings_appear_only_once_the_cluster_is_active() {
    let emulator = Emulator::new();

    let rows: [(&str, i64, &str); 4] = [
        ("zk-v1-one", 1, "CreateCluster"),
        ("zk-v1-three", 3, "CreateCluster"),
        ("zk-v2-one", 1, "CreateClusterV2"),
        ("zk-v2-three", 3, "CreateClusterV2"),
    ];

    for (name, brokers, operation) in rows {
        let subnets: Vec<&str> = ["subnet-a", "subnet-b", "subnet-c"]
            .into_iter()
            .take(usize::try_from(brokers).unwrap_or(1))
            .collect();
        let mut provisioned = json!({
            "kafkaVersion": "3.9.x",
            "numberOfBrokerNodes": brokers,
            "brokerNodeGroupInfo": {
                "instanceType": "kafka.m5.large",
                "clientSubnets": subnets,
            },
        });
        let (uri, body) = match operation {
            "CreateCluster" => {
                provisioned["clusterName"] = json!(name);
                ("/v1/clusters", provisioned)
            }
            _ => (
                "/api/v2/clusters",
                json!({ "clusterName": name, "provisioned": provisioned }),
            ),
        };
        let case = format!("{operation}/{name}");
        let created = emulator.call("POST", uri, Some(body)).await;
        assert_eq!(
            created.status, 200,
            "case {case}: expected the create to answer 200, got {} {}",
            created.status, created.body
        );
        let cluster_arn = created
            .at("/clusterArn")
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: the create returned no clusterArn"))
            .to_string();
        assert_eq!(
            created.at("/state").as_str(),
            Some("CREATING"),
            "case {case}: a create answers the state it left the cluster in, got {}",
            created.body
        );

        // Read BOTH readers over and over until the cluster reports ACTIVE, keeping
        // every read taken before that: NONE of them may carry a connect string.
        let deadline = Instant::now() + ACTIVE_DEADLINE;
        let mut before: Vec<(&str, Read)> = Vec::new();
        let active: Vec<(&str, Read)> = loop {
            let mut reads: Vec<(&str, Read)> = Vec::new();
            for (reader, at) in READERS {
                let reply = match *reader {
                    "DescribeCluster" => emulator.describe(&cluster_arn).await,
                    _ => emulator.describe_v2(&cluster_arn).await,
                };
                assert_eq!(
                    reply.status, 200,
                    "case {case}/{reader}: expected the reader to answer 200, got {} {}",
                    reply.status, reply.body
                );
                reads.push((reader, read_of(&reply, at)));
            }
            if reads.iter().all(|(_, read)| read.state == "ACTIVE") {
                break reads;
            }
            assert!(
                Instant::now() < deadline,
                "case {case}: the cluster never reported ACTIVE, last reads {reads:?}"
            );
            // The two readers are two calls, so one round can STRADDLE the instant the clock
            // owes the cluster its `ACTIVE`: the later read reports the cluster active while
            // the earlier one still reported it provisioning. A read that itself reports
            // `ACTIVE` is not a read taken BEFORE `ACTIVE` — it is an `ACTIVE` read, and it is
            // judged as one right here, so no read of a straddling round escapes the rule —
            // and only the reads reporting a state short of `ACTIVE` are kept for the
            // before-`ACTIVE` half below. Without that split, WHICH half of the rule a
            // straddling round is judged by would depend on how fast this host interleaves the
            // two calls.
            let (reached, provisioning): (Round<'_>, Round<'_>) = reads
                .into_iter()
                .partition(|(_, read)| read.state == "ACTIVE");
            for (reader, read) in &reached {
                assert_eq!(
                    read.connect_strings.len(),
                    2,
                    "case {case}/{reader}: an ACTIVE cluster publishes both connect strings, got \
                     {read:?}"
                );
            }
            before.extend(provisioning);
            std::thread::sleep(POLL_INTERVAL);
        };
        assert!(
            !before.is_empty(),
            "case {case}: the create must leave the cluster provisioning, so at least one read \
             is taken before it is ACTIVE"
        );
        let carried: Vec<&(&str, Read)> = before
            .iter()
            .filter(|(_, read)| !read.connect_strings.is_empty())
            .collect();
        assert!(
            carried.is_empty(),
            "case {case}: a cluster that has not reached ACTIVE publishes no connect string, got \
             {carried:?}"
        );
        for (reader, read) in &active {
            assert_eq!(
                read.connect_strings.len(),
                2,
                "case {case}/{reader}: an ACTIVE cluster publishes both connect strings, got \
                 {read:?}"
            );
            // Each is a comma-separated list of distinct host:port endpoints sharing
            // one port — the ensemble's nodes, one entry each.
            for endpoints in &read.connect_strings {
                let pairs: Vec<&str> = endpoints.split(',').collect();
                let hosts: BTreeSet<&str> = pairs
                    .iter()
                    .filter_map(|pair| pair.rsplit_once(':').map(|(host, _)| host))
                    .collect();
                let ports: BTreeSet<&str> = pairs
                    .iter()
                    .filter_map(|pair| pair.rsplit_once(':').map(|(_, port)| port))
                    .collect();
                assert_eq!(
                    (hosts.len(), ports.len()),
                    (pairs.len(), 1),
                    "case {case}/{reader}: expected distinct hosts on one port, got {endpoints:?}"
                );
            }
        }
    }
}
