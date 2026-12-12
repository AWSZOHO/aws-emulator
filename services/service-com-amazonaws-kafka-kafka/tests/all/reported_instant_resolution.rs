// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every instant this service reports is rendered at.
//!
//! RULE: an instant this service reports travels as a UTC RFC 3339 date-time at MILLISECOND
//! resolution — a fractional-second group of exactly THREE digits, an instant that falls on
//! the second included, a finer one truncated to its milliseconds, and the `Z` designator —
//! whatever sub-second part the stored instant holds and whichever member reports it. The
//! format itself is the model's (`__timestampIso8601` carries
//! `@timestampFormat("date-time")`, which `tests/all/iso8601_timestamps.rs` pins); RFC 3339
//! leaves the fractional group's WIDTH to the writer, and this is the width this service
//! writes.
//!
//! The rows differ along what the rule generalises over: the sub-second part of the stored
//! instant (none at all, a single millisecond, a round fraction, a microsecond-resolution
//! instant, a nanosecond-resolution one, and the last nanosecond before the next second),
//! the second it falls on (the Unix epoch, midnight, another second of the day), which
//! resource family carries the instant (a configuration and its revisions, a cluster and
//! its broker nodes), which reader renders it (a create, a by-ARN reader in two shapes, and
//! each element of two listings), how deeply the member sits in the response (top level,
//! inside a structure, inside a list element) and whether the member is a modelled
//! timestamp or a `__string` one carrying an instant as text.
//!
//! Every row names its instant as whole epoch seconds plus nanoseconds and the text that
//! instant must be reported as, so no row depends on the host clock: the stored instants
//! are WRITTEN into the registry the handlers read, which is also why nothing here waits
//! for a span to pass.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::Value;

use crate::kafka_harness::{hold_until, ClusterRequest, Emulator, Owed, Reply};

/// One stored instant and the text every reader must report it as.
struct Row {
    /// What this row varies, named in every assertion it drives.
    case: &'static str,
    /// The instant, as whole seconds since the Unix epoch.
    seconds: u64,
    /// Its sub-second part, in nanoseconds.
    nanos: u32,
    /// The date-time text the rule requires for that instant.
    expected: &'static str,
}

impl Row {
    /// The stored instant this row names.
    fn instant(&self) -> SystemTime {
        UNIX_EPOCH + Duration::new(self.seconds, self.nanos)
    }
}

/// The table every reader below is driven over.
///
/// `1_704_067_200` is `2024-01-01T00:00:00Z` and `1_704_070_861` is that instant plus one
/// hour, one minute and one second; each row's expected text is that calendar instant with
/// the row's milliseconds.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an instant on the second",
            seconds: 1_704_067_200,
            nanos: 0,
            expected: "2024-01-01T00:00:00.000Z",
        },
        Row {
            case: "a single millisecond",
            seconds: 1_704_067_200,
            nanos: 1_000_000,
            expected: "2024-01-01T00:00:00.001Z",
        },
        Row {
            case: "a quarter of a second",
            seconds: 1_704_067_200,
            nanos: 250_000_000,
            expected: "2024-01-01T00:00:00.250Z",
        },
        Row {
            case: "a microsecond-resolution instant",
            seconds: 1_704_067_200,
            nanos: 995_020_000,
            expected: "2024-01-01T00:00:00.995Z",
        },
        Row {
            case: "a nanosecond-resolution instant whose milliseconds lead with a zero",
            seconds: 1_704_070_861,
            nanos: 11_069_123,
            expected: "2024-01-01T01:01:01.011Z",
        },
        Row {
            case: "the last nanosecond before the next second",
            seconds: 1_704_070_861,
            nanos: 999_999_999,
            expected: "2024-01-01T01:01:01.999Z",
        },
        Row {
            case: "the Unix epoch",
            seconds: 0,
            nanos: 0,
            expected: "1970-01-01T00:00:00.000Z",
        },
    ]
}

/// A reply that must have succeeded.
fn ok(case: &str, what: &str, reply: Reply) -> Value {
    assert_eq!(
        reply.status, 200,
        "case {case}: expected {what} to return 200, got {} {}",
        reply.status, reply.body
    );
    reply.body
}

/// The member at `pointer` as the date-time string it must be.
fn date_time_at(case: &str, what: &str, body: &Value, pointer: &str) -> String {
    let value = body.pointer(pointer).cloned().unwrap_or(Value::Null);
    value
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case}: expected a date-time string at {what}{pointer}, got {value}")
        })
        .to_string()
}

/// Assert `text` carries the millisecond LAYOUT the rule requires — a `.`, exactly three
/// digits and the UTC `Z` — and that it is still a date-time an RFC 3339 reader accepts.
///
/// For an instant the caller does not decide (one read off the host clock), where the
/// layout is all that can be asserted; a row whose instant is stored asserts the whole text.
fn assert_millisecond_layout(case: &str, what: &str, text: &str) {
    let fraction = text
        .strip_suffix('Z')
        .and_then(|stem| stem.rsplit_once('.').map(|(_, fraction)| fraction))
        .unwrap_or_else(|| {
            panic!(
                "case {case}: {what} must be a UTC date-time carrying a fractional second, got \
                 {text:?}"
            )
        });
    assert!(
        fraction.len() == 3 && fraction.chars().all(|digit| digit.is_ascii_digit()),
        "case {case}: {what} must carry exactly three fractional digits, got {text:?}"
    );
    assert!(
        DateTime::from_str(text, Format::DateTime).is_ok(),
        "case {case}: {what} must be an RFC 3339 date-time, got {text:?}"
    );
}

/// Write `instant` as the stored creation instant of the configuration `arn` names and of
/// every revision it holds, so what the readers below render is an instant this test
/// decided rather than one the host clock handed out.
fn store_configuration_instant(emulator: &Emulator, arn: &str, instant: SystemTime) {
    let state = service_com_amazonaws_kafka_kafka::state::service_state(&*emulator.engine)
        .expect("the kafka service state is mounted on the harness engine");
    let mut store = state.lock();
    let held = store
        .configurations
        .get_mut(arn)
        .unwrap_or_else(|| panic!("the registry holds the configuration {arn}"));
    held.creation_time = instant;
    for revision in &mut held.revisions {
        revision.creation_time = instant;
    }
}

/// The same for a cluster: its own creation instant and the instant each of its broker nodes
/// joined it, which is the `__string` member carrying an instant as text.
fn store_cluster_instant(emulator: &Emulator, arn: &str, instant: SystemTime) {
    let state = service_com_amazonaws_kafka_kafka::state::service_state(&*emulator.engine)
        .expect("the kafka service state is mounted on the harness engine");
    let mut store = state.lock();
    let held = store
        .clusters
        .get_mut(arn)
        .unwrap_or_else(|| panic!("the registry holds the cluster {arn}"));
    held.creation_time = instant;
    for broker in &mut held.brokers {
        broker.added_to_cluster_time = instant;
    }
}

/// RULE over the configuration family: every reader of a stored configuration renders its
/// creation instant, and its revisions', at millisecond resolution — top level, inside
/// `latestRevision`, and inside each element of both listings.
#[tokio::test(flavor = "current_thread")]
async fn every_configuration_reader_renders_an_instant_to_the_millisecond() {
    let emulator = Emulator::new();
    // The create's own answer carries an instant read off the HOST CLOCK, so what is
    // asserted of it is the layout the rule fixes rather than one text.
    let created = ok(
        "the created configuration",
        "CreateConfiguration",
        emulator
            .create_configuration(
                "instant-resolution",
                Some("the resolution a reported instant carries"),
                b"auto.create.topics.enable=true\n",
            )
            .await,
    );
    let arn = created
        .pointer("/arn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateConfiguration returned no arn: {created}"))
        .to_string();
    for pointer in ["/creationTime", "/latestRevision/creationTime"] {
        let text = date_time_at(
            "the created configuration",
            "CreateConfiguration",
            &created,
            pointer,
        );
        assert_millisecond_layout("the created configuration", pointer, &text);
    }

    for row in rows() {
        let case = row.case;
        store_configuration_instant(&emulator, &arn, row.instant());

        // The by-ARN reader: the configuration's own instant and its latest revision's.
        let described = ok(
            case,
            "DescribeConfiguration",
            emulator.describe_configuration(&arn).await,
        );
        for pointer in ["/creationTime", "/latestRevision/creationTime"] {
            let text = date_time_at(case, "DescribeConfiguration", &described, pointer);
            assert_millisecond_layout(case, pointer, &text);
            assert_eq!(
                text, row.expected,
                "case {case}: DescribeConfiguration{pointer} must report {:?}, got {text:?}",
                row.expected
            );
        }

        // Each element of the listing, which is where the recorded divergence showed.
        let listed = ok(
            case,
            "ListConfigurations",
            emulator.call("GET", "/v1/configurations", None).await,
        );
        let entries = listed
            .pointer("/configurations")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case}: ListConfigurations reported no list: {listed}"))
            .clone();
        let entry = entries
            .iter()
            .find(|entry| entry.pointer("/arn").and_then(Value::as_str) == Some(arn.as_str()))
            .unwrap_or_else(|| panic!("case {case}: {arn} is missing from the listing: {listed}"));
        for pointer in ["/creationTime", "/latestRevision/creationTime"] {
            let text = date_time_at(case, "ListConfigurations", entry, pointer);
            assert_millisecond_layout(case, pointer, &text);
            assert_eq!(
                text, row.expected,
                "case {case}: the listed configuration's {pointer} must report {:?}, got {text:?}",
                row.expected
            );
        }

        // The revision reader, and each element of the revision listing.
        let revision = ok(
            case,
            "DescribeConfigurationRevision",
            emulator.describe_configuration_revision(&arn, 1).await,
        );
        let text = date_time_at(case, "DescribeConfigurationRevision", &revision, "/creationTime");
        assert_millisecond_layout(case, "/creationTime", &text);
        assert_eq!(
            text, row.expected,
            "case {case}: DescribeConfigurationRevision must report {:?}, got {text:?}",
            row.expected
        );
        let revisions = ok(
            case,
            "ListConfigurationRevisions",
            emulator
                .call(
                    "GET",
                    &format!(
                        "/v1/configurations/{}/revisions",
                        crate::kafka_harness::pct(&arn)
                    ),
                    None,
                )
                .await,
        );
        let listed_revisions = revisions
            .pointer("/revisions")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("case {case}: ListConfigurationRevisions reported no list: {revisions}")
            })
            .clone();
        assert!(
            !listed_revisions.is_empty(),
            "case {case}: expected the revision listing to report a revision, got {revisions}"
        );
        for (position, listed_revision) in listed_revisions.iter().enumerate() {
            let text = date_time_at(
                case,
                "ListConfigurationRevisions",
                listed_revision,
                "/creationTime",
            );
            assert_millisecond_layout(case, "/creationTime", &text);
            assert_eq!(
                text, row.expected,
                "case {case}: revisions[{position}].creationTime must report {:?}, got {text:?}",
                row.expected
            );
        }
    }
}

/// RULE over another resource family, and over the member kind that carries an instant as
/// TEXT: a cluster's own creation instant — in both the v1 and the v2 shape, from the
/// reader and from the listing — and the `addedToClusterTime` of each of its broker nodes
/// are rendered at the same millisecond resolution.
#[tokio::test(flavor = "current_thread")]
async fn a_cluster_and_its_nodes_render_an_instant_to_the_millisecond() {
    let emulator = Emulator::new();
    let arn = emulator
        .create_ok(&ClusterRequest::named("instant-resolution"))
        .await;
    // The cluster's activation is an instant the service STORES, so it is made due rather
    // than waited for: the read that follows materialises `ACTIVE`, which is the state the
    // node listing reports nodes in.
    hold_until(&emulator, Owed::ClusterActivation(&arn), Duration::ZERO);
    ok(
        "the created cluster",
        "ListNodes",
        emulator
            .call(
                "GET",
                &format!(
                    "/v1/clusters/{}/nodes",
                    crate::kafka_harness::pct(&arn)
                ),
                None,
            )
            .await,
    );

    for row in rows() {
        let case = row.case;
        store_cluster_instant(&emulator, &arn, row.instant());

        let described = ok(case, "DescribeCluster", emulator.describe(&arn).await);
        let text = date_time_at(case, "DescribeCluster", &described, "/clusterInfo/creationTime");
        assert_millisecond_layout(case, "/clusterInfo/creationTime", &text);
        assert_eq!(
            text, row.expected,
            "case {case}: DescribeCluster must report {:?}, got {text:?}",
            row.expected
        );

        let described_v2 = ok(case, "DescribeClusterV2", emulator.describe_v2(&arn).await);
        let text_v2 = date_time_at(
            case,
            "DescribeClusterV2",
            &described_v2,
            "/clusterInfo/creationTime",
        );
        assert_eq!(
            text_v2, row.expected,
            "case {case}: the v2 shape must report {:?} too, got {text_v2:?}",
            row.expected
        );

        let listed = ok(case, "ListClusters", emulator.list("").await);
        let entries = listed
            .pointer("/clusterInfoList")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case}: ListClusters reported no list: {listed}"))
            .clone();
        for (position, entry) in entries.iter().enumerate() {
            let text = date_time_at(case, "ListClusters", entry, "/creationTime");
            assert_millisecond_layout(case, "/creationTime", &text);
            assert_eq!(
                text, row.expected,
                "case {case}: clusterInfoList[{position}].creationTime must report {:?}, got \
                 {text:?}",
                row.expected
            );
        }

        // `NodeInfo$AddedToClusterTime` is a `__string` member carrying an instant as text,
        // so it is rendered by the same rule the modelled timestamps are.
        let nodes = ok(
            case,
            "ListNodes",
            emulator
                .call(
                    "GET",
                    &format!(
                        "/v1/clusters/{}/nodes",
                        crate::kafka_harness::pct(&arn)
                    ),
                    None,
                )
                .await,
        );
        let listed_nodes = nodes
            .pointer("/nodeInfoList")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case}: ListNodes reported no nodes: {nodes}"))
            .clone();
        assert!(
            !listed_nodes.is_empty(),
            "case {case}: expected the node listing to report a node, got {nodes}"
        );
        for (position, node) in listed_nodes.iter().enumerate() {
            let text = date_time_at(case, "ListNodes", node, "/addedToClusterTime");
            assert_millisecond_layout(case, "/addedToClusterTime", &text);
            assert_eq!(
                text, row.expected,
                "case {case}: nodeInfoList[{position}].addedToClusterTime must report {:?}, got \
                 {text:?}",
                row.expected
            );
        }
    }
}
