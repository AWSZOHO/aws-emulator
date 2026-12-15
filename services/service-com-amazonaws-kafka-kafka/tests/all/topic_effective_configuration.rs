// SPDX-License-Identifier: CC0-1.0

//! What a reader of one TOPIC is answered about that topic's configuration, driven
//! end to end over the same `MultiServiceRouter` the emulator serves from, through
//! the shared harness in `tests/all/kafka_harness.rs`.
//!
//! RULE under test: a topic always RUNS with a full topic-level configuration, so
//! `DescribeTopic` answers its EFFECTIVE configuration — every topic-level key at
//! the broker's default, with the entries the topic's own `Configs` set applied on
//! top — rendered as one compact, key-sorted JSON object and Base64-encoded. A
//! client reading a topic back can therefore tell a default from a value the topic
//! sets, and two reads of one topic encode byte for byte alike.
//!
//! The rows differ along what the rule generalises over: whether the topic set any
//! entries at all, how many it set, which FORM its `Configs` carried them in (the
//! JSON object an API client sends and the `name=value` lines a Kafka configuration
//! file is written in), whether an entry overrides a published default or names a
//! key no default table holds, and whether the entries arrived with the create or
//! with a later `UpdateTopic`.
//!
//! The defaults asserted against are the published ones written out in the harness
//! ([`crate::kafka_harness::PUBLISHED_TOPIC_CONFIG_DEFAULTS`]), not the service's
//! own table, and they include entries the reported defect never cited.

use serde_json::{json, Value};
use service_com_amazonaws_kafka_kafka::state::TOPIC_ACTIVATION_DELAY;

use crate::kafka_harness::{
    assert_effective_topic_configs, pct, reported_topic_configs, sleep_past_activation,
    ClusterRequest, Emulator, Reply,
};

/// Sleep past the span after which a `CREATING` topic is `ACTIVE`, which is the
/// state a change to it is accepted from.
fn sleep_past_topic_activation() {
    std::thread::sleep(TOPIC_ACTIVATION_DELAY + std::time::Duration::from_millis(250));
}

/// The cluster every row's topics live on: a provisioned cluster with enough
/// brokers for the replication factor below, settled before any topic call.
async fn active_cluster(emulator: &Emulator, name: &str) -> String {
    let arn = emulator.create_ok(&ClusterRequest::named(name)).await;
    sleep_past_activation();
    arn
}

/// A topic `Configs` as the wire carries it: "Topic configurations encoded as a
/// Base64 string" (`CreateTopic$Configs`), so the row writes the configuration it
/// submits as text and this encodes it.
fn encoded(configuration: &str) -> String {
    ::aws_smithy_types::base64::encode(configuration)
}

/// `CreateTopic`: `POST /v1/clusters/{ClusterArn}/topics`.
async fn create_topic(
    emulator: &Emulator,
    cluster_arn: &str,
    name: &str,
    configs: Option<&str>,
) -> Reply {
    let mut body = json!({
        "topicName": name,
        "partitionCount": 2,
        "replicationFactor": 2,
    });
    if let Some(configs) = configs {
        body["configs"] = json!(encoded(configs));
    }
    emulator
        .call(
            "POST",
            &format!("/v1/clusters/{}/topics", pct(cluster_arn)),
            Some(body),
        )
        .await
}

/// `DescribeTopic`: `GET /v1/clusters/{ClusterArn}/topics/{TopicName}`.
async fn describe_topic(emulator: &Emulator, cluster_arn: &str, name: &str) -> Reply {
    emulator
        .call(
            "GET",
            &format!("/v1/clusters/{}/topics/{}", pct(cluster_arn), pct(name)),
            None,
        )
        .await
}

/// `UpdateTopic`: `PUT /v1/clusters/{ClusterArn}/topics/{TopicName}`.
async fn update_topic(emulator: &Emulator, cluster_arn: &str, name: &str, configs: &str) -> Reply {
    emulator
        .call(
            "PUT",
            &format!("/v1/clusters/{}/topics/{}", pct(cluster_arn), pct(name)),
            Some(json!({ "configs": encoded(configs) })),
        )
        .await
}

/// One row: the configuration the create submits, and the entries it SETS — which
/// the reader must report over the published defaults.
#[derive(Debug)]
struct ConfigRow {
    case: &'static str,
    topic: &'static str,
    /// The configuration the create carries, `None` for a create that omits the
    /// member.
    submitted: Option<&'static str>,
    /// `name=value` for each entry that configuration sets.
    overrides: &'static [(&'static str, &'static str)],
}

/// RULE: `DescribeTopic` answers the topic's effective configuration, whatever the
/// create submitted.
#[tokio::test]
async fn describe_topic_answers_the_effective_configuration() {
    let emulator = Emulator::new();
    let cluster = active_cluster(&emulator, "effective-configs").await;

    let rows: &[ConfigRow] = &[
        ConfigRow {
            case: "a topic that sets nothing",
            topic: "sets-nothing",
            submitted: None,
            overrides: &[],
        },
        ConfigRow {
            case: "a topic whose configuration is empty",
            topic: "sets-nothing-twice",
            submitted: Some(""),
            overrides: &[],
        },
        ConfigRow {
            case: "one entry, as the JSON object an API client sends",
            topic: "one-entry",
            submitted: Some(r#"{"retention.ms":"7200000"}"#),
            overrides: &[("retention.ms", "7200000")],
        },
        ConfigRow {
            case: "two entries, one of them a non-default cleanup policy",
            topic: "two-entries",
            submitted: Some(r#"{"cleanup.policy":"compact","max.message.bytes":"2097152"}"#),
            overrides: &[
                ("cleanup.policy", "compact"),
                ("max.message.bytes", "2097152"),
            ],
        },
        ConfigRow {
            case: "two entries, as the lines of a Kafka configuration file",
            topic: "properties-form",
            submitted: Some("retention.ms=60000\nsegment.ms=120000\n"),
            overrides: &[("retention.ms", "60000"), ("segment.ms", "120000")],
        },
        ConfigRow {
            case: "an entry no default table names",
            topic: "unknown-key",
            submitted: Some(r#"{"my.own.setting":"7"}"#),
            overrides: &[("my.own.setting", "7")],
        },
    ];

    let mut reported_default_keys: Option<Vec<String>> = None;
    for row in rows {
        let created = create_topic(&emulator, &cluster, row.topic, row.submitted).await;
        assert_eq!(
            created.status, 200,
            "case {}: expected CreateTopic to return 200, got {} {}",
            row.case, created.status, created.body
        );
        let described = describe_topic(&emulator, &cluster, row.topic).await;
        assert_eq!(
            described.status, 200,
            "case {}: expected DescribeTopic to return 200, got {} {}",
            row.case, described.status, described.body
        );
        let reported =
            assert_effective_topic_configs(described.at("/configs"), row.case, row.overrides);

        // Every row is answered the SAME keys apart from the entries it set: what a
        // reader gets is the topic's whole configuration, not the request's.
        let named_by_the_row = |name: &String| {
            row.overrides
                .iter()
                .any(|(set, _)| set == &name.as_str())
        };
        let defaults: Vec<String> = reported
            .keys()
            .filter(|name| !named_by_the_row(name))
            .cloned()
            .collect();
        match reported_default_keys.as_ref() {
            None => reported_default_keys = Some(defaults),
            Some(first) => {
                let expected: Vec<String> = first
                    .iter()
                    .filter(|name| !named_by_the_row(name))
                    .cloned()
                    .collect();
                assert_eq!(
                    defaults, expected,
                    "case {}: every topic must be answered the same configuration keys apart from \
                     the entries it sets, got {defaults:?}",
                    row.case
                );
            }
        }

        // Read twice: the same topic encodes to the same string, which is what a
        // client comparing two reads depends on.
        let again = describe_topic(&emulator, &cluster, row.topic).await;
        assert_eq!(
            again.at("/configs"),
            described.at("/configs"),
            "case {}: two reads of one topic must report the same configuration blob",
            row.case
        );
    }

    // That key set is the published topic-level configuration, so it carries far
    // more than the entries any of these rows set.
    let defaults = reported_default_keys.unwrap_or_default();
    assert!(
        defaults.len() > 20,
        "expected a topic's effective configuration to carry the published topic-level keys, got \
         {} of them: {defaults:?}",
        defaults.len()
    );
}

/// RULE: the entries a later `UpdateTopic` sets are the ones the reader reports over
/// the same defaults — the configuration a reader is answered follows the topic's
/// own, whenever it was set.
#[tokio::test]
async fn an_updated_topic_reports_the_entries_it_now_sets() {
    let emulator = Emulator::new();
    let cluster = active_cluster(&emulator, "updated-configs").await;
    let case = "retention set by the create, then replaced by an update";
    let topic = "updated";

    let created = create_topic(
        &emulator,
        &cluster,
        topic,
        Some(r#"{"retention.ms":"7200000"}"#),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {case}: expected CreateTopic to return 200, got {} {}",
        created.status, created.body
    );
    let described = describe_topic(&emulator, &cluster, topic).await;
    let before = assert_effective_topic_configs(
        described.at("/configs"),
        case,
        &[("retention.ms", "7200000")],
    );

    // A change is accepted from the state the clock owes the topic.
    sleep_past_topic_activation();
    let updated = update_topic(&emulator, &cluster, topic, r#"{"retention.ms":"3600000"}"#).await;
    assert_eq!(
        updated.status, 200,
        "case {case}: expected UpdateTopic to return 200, got {} {}",
        updated.status, updated.body
    );
    let after = describe_topic(&emulator, &cluster, topic).await;
    let reported =
        assert_effective_topic_configs(after.at("/configs"), case, &[("retention.ms", "3600000")]);

    // Only the entry the update set moved: every other key is answered exactly as
    // before.
    let before_rest: Vec<(&String, &String)> = before
        .iter()
        .filter(|(name, _)| name.as_str() != "retention.ms")
        .collect();
    let after_rest: Vec<(&String, &String)> = reported
        .iter()
        .filter(|(name, _)| name.as_str() != "retention.ms")
        .collect();
    assert_eq!(
        after_rest, before_rest,
        "case {case}: an update of one entry must leave every other entry as it was"
    );
}

/// RULE: the blob is Base64 of a compact, key-sorted JSON object — asserted on the
/// bytes themselves, since a client that compares two reads, or diffs a declared
/// configuration against the reported one, depends on the rendering.
#[tokio::test]
async fn the_reported_configuration_is_compact_and_sorted() {
    let emulator = Emulator::new();
    let cluster = active_cluster(&emulator, "compact-configs").await;
    let case = "a configuration submitted with spaces and in no particular order";
    let topic = "rendering";

    let created = create_topic(
        &emulator,
        &cluster,
        topic,
        // Entries out of order, with a space after each colon, which is how a client
        // may well send them.
        Some(r#"{"segment.ms": "120000", "retention.ms": "60000"}"#),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {case}: expected CreateTopic to return 200, got {} {}",
        created.status, created.body
    );

    let described = describe_topic(&emulator, &cluster, topic).await;
    let reported = described
        .at("/configs")
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected DescribeTopic to report a configs string, got {}",
                described.body
            )
        })
        .to_string();
    let decoded = ::aws_smithy_types::base64::decode(&reported)
        .unwrap_or_else(|error| panic!("case {case}: configs is not base64: {error}"));
    let text = String::from_utf8(decoded)
        .unwrap_or_else(|error| panic!("case {case}: configs is not UTF-8: {error}"));
    assert!(
        !text.contains(": ") && !text.contains(", "),
        "case {case}: expected a compactly rendered object, got {text:?}"
    );
    let entries = reported_topic_configs(&Value::String(reported), case);
    let mut sorted: Vec<&String> = entries.keys().collect();
    sorted.sort();
    assert_eq!(
        entries.keys().collect::<Vec<&String>>(),
        sorted,
        "case {case}: expected the entries sorted by key, got {text:?}"
    );
    assert_eq!(
        entries.get("retention.ms").map(String::as_str),
        Some("60000"),
        "case {case}: expected the entry the topic set, got {:?}",
        entries.get("retention.ms")
    );
}
