// SPDX-License-Identifier: CC0-1.0

//! What a CLIENT LIBRARY of Apache Kafka reaches on a cluster's published address.
//!
//! RULE: the address `GetBootstrapBrokers` publishes is one an Apache Kafka client LIBRARY
//! completes its own bring-up over and then produces to and consumes from — it negotiates the
//! versions it uses from the endpoint's own `ApiVersions`, resolves the cluster's brokers from
//! `Metadata` and dials the broker it is sent to for each partition, and every request it makes
//! on the way is ANSWERED. A client whose request is met with a closed connection, or whose
//! partition leader is published at an address nothing answers, has no exchange to fail on: it
//! reconnects and waits, so a cluster that hangs one library hangs every program built on it,
//! and nothing of the hang is reported anywhere.
//!
//! Every other suite over this endpoint frames its requests itself, which asks only for what
//! this crate's own encoder writes; the client here is a library of the protocol
//! (`rskafka`), so what it sends and what it insists on reading back are a CLIENT's and not
//! this crate's. The rows differ along what the rule generalises over: how many partitions the
//! topic has, which partition a record goes to, whether a record carries a key and headers, and
//! how many records one produce carries.

use std::collections::BTreeMap;
use std::time::Duration;

use ::chrono::DateTime;
use ::rskafka::client::partition::{Compression, UnknownTopicHandling};
use ::rskafka::client::ClientBuilder;
use ::rskafka::record::Record;

use crate::kafka_harness::{ClusterRequest, Emulator};

/// How long any one leg of the client's work is given before the suite calls it a hang.
///
/// GENEROUS: nothing here is timed, and the span exists only so a leg that would wait for an
/// answer that never comes fails the suite with the leg it was on instead of running to the
/// test harness's own ceiling.
const HANG_GUARD: Duration = Duration::from_secs(60);

/// How long the client is told to wait for the brokers to place a topic it creates, which is a
/// value in its request rather than a bound on this suite.
const CREATE_TOPIC_TIMEOUT_MS: i32 = 5_000;

/// The timestamp the records below carry, as a producer sets one: a fixed instant, since what
/// the rule is about is the bytes that come back and not which clock stamped them.
const STAMPED_MS: i64 = 1_767_225_600_000;

/// Run one leg of the client's work under the hang guard, naming the leg in the failure.
async fn without_hanging<T>(
    case: &str,
    leg: &str,
    work: impl std::future::Future<Output = T>,
) -> T {
    match ::tokio::time::timeout(HANG_GUARD, work).await {
        Ok(answered) => answered,
        Err(_) => panic!(
            "case {case:?}: {leg} never finished — a client library's request to this endpoint \
             was left without an answer"
        ),
    }
}

/// One record a row produces.
fn record(key: Option<&str>, value: &str, headers: &[(&str, &str)]) -> Record {
    Record {
        key: key.map(|key| key.as_bytes().to_vec()),
        value: Some(value.as_bytes().to_vec()),
        headers: headers
            .iter()
            .map(|(name, value)| ((*name).to_string(), value.as_bytes().to_vec()))
            .collect::<BTreeMap<String, Vec<u8>>>(),
        timestamp: DateTime::from_timestamp_millis(STAMPED_MS).expect("a stamp inside the range"),
    }
}

/// One row: the topic a client library stands up, how many partitions it has, and how many
/// records go to each of its partitions.
struct Row {
    /// What the row IS, named in every assertion it makes.
    case: &'static str,
    /// The topic this row creates over the client's own `CreateTopics`.
    topic: &'static str,
    /// How many partitions that topic is created with.
    partitions: i32,
    /// How many records go to each partition, as `(partition, count)`.
    produced: &'static [(i32, usize)],
}

/// RULE: a Kafka client library brings itself up on the published address, creates a topic,
/// produces to each partition it names and reads back exactly the records it produced.
#[tokio::test]
async fn a_client_library_produces_and_consumes_over_the_published_address() {
    let rows: &[Row] = &[
        Row {
            case: "one partition, one record",
            topic: "library-one",
            partitions: 1,
            produced: &[(0, 1)],
        },
        Row {
            case: "three partitions, several records each",
            topic: "library-three",
            partitions: 3,
            produced: &[(0, 3), (1, 1), (2, 2)],
        },
    ];
    let emulator = Emulator::new();
    let cluster = emulator
        .create_ok(&ClusterRequest {
            client_broker: Some("PLAINTEXT"),
            unauthenticated: Some(true),
            ..ClusterRequest::named("client-library")
        })
        .await;
    let authority = emulator
        .published_bootstrap(&cluster, "bootstrapBrokerString", "the published address")
        .await;

    for row in rows {
        let Row {
            case,
            topic,
            partitions,
            produced,
        } = *row;
        // The client's OWN bring-up: the version negotiation and the metadata read it makes
        // before it will talk to a broker at all.
        let client = without_hanging(case, "the client's bring-up", async {
            ClientBuilder::new(vec![authority.clone()])
                .build()
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: the client must bring itself up, got {error}")
                })
        })
        .await;

        let controller = client.controller_client().unwrap_or_else(|error| {
            panic!("case {case:?}: the client must find the controller, got {error}")
        });
        without_hanging(case, "the topic create", async {
            controller
                .create_topic(topic, partitions, 1, CREATE_TOPIC_TIMEOUT_MS)
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: the client must create {topic:?}, got {error}")
                });
        })
        .await;

        for (partition, count) in produced.iter().copied() {
            let written: Vec<Record> = (0..count)
                .map(|index| {
                    record(
                        (index % 2 == 0).then_some("a-key"),
                        &format!("{topic}-{partition}-{index}"),
                        match index % 2 {
                            0 => &[("a-trace", "one")],
                            _ => &[],
                        },
                    )
                })
                .collect();
            let reader = without_hanging(case, "the partition client", async {
                client
                    .partition_client(topic, partition, UnknownTopicHandling::Retry)
                    .await
                    .unwrap_or_else(|error| {
                        panic!(
                            "case {case:?}: the client must reach {topic}-{partition}, got {error}"
                        )
                    })
            })
            .await;
            let offsets = without_hanging(case, "the produce", async {
                reader
                    .produce(written.clone(), Compression::NoCompression)
                    .await
                    .unwrap_or_else(|error| {
                        panic!(
                            "case {case:?}: the client must produce to {topic}-{partition}, got \
                             {error}"
                        )
                    })
            })
            .await;
            assert_eq!(
                offsets.len(),
                written.len(),
                "case {case:?}: expected one offset per record produced to {topic}-{partition}, \
                 got {offsets:?}"
            );

            // And the records come back to a consumer of that partition, byte for byte, in the
            // order the log holds them.
            let (read, watermark) = without_hanging(case, "the fetch", async {
                reader
                    .fetch_records(0, 1..1_000_000, 1_000)
                    .await
                    .unwrap_or_else(|error| {
                        panic!(
                            "case {case:?}: the client must fetch {topic}-{partition}, got {error}"
                        )
                    })
            })
            .await;
            let values: Vec<Option<Vec<u8>>> = read
                .iter()
                .map(|held| held.record.value.clone())
                .collect();
            let expected: Vec<Option<Vec<u8>>> =
                written.iter().map(|record| record.value.clone()).collect();
            assert_eq!(
                values, expected,
                "case {case:?}: expected {topic}-{partition} to read back the records produced, \
                 got {} record(s) at watermark {watermark}",
                read.len()
            );
            let keys: Vec<Option<Vec<u8>>> = read.iter().map(|held| held.record.key.clone()).collect();
            let expected_keys: Vec<Option<Vec<u8>>> =
                written.iter().map(|record| record.key.clone()).collect();
            assert_eq!(
                keys, expected_keys,
                "case {case:?}: expected the keys of {topic}-{partition} to come back as produced"
            );
            let headers: Vec<BTreeMap<String, Vec<u8>>> = read
                .iter()
                .map(|held| held.record.headers.clone())
                .collect();
            let expected_headers: Vec<BTreeMap<String, Vec<u8>>> =
                written.iter().map(|record| record.headers.clone()).collect();
            assert_eq!(
                headers, expected_headers,
                "case {case:?}: expected the headers of {topic}-{partition} to come back as \
                 produced"
            );
        }
    }
}
