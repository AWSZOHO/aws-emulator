// SPDX-License-Identifier: CC0-1.0

//! The LIFECYCLE STATUS a published Apache Kafka version carries, and what every
//! other answer about that version does with it — driven end to end over the same
//! `MultiServiceRouter` the emulator serves from (the shared
//! [`crate::kafka_harness`]).
//!
//! RULE under test: the service publishes each Apache Kafka version it knows about
//! EXACTLY ONCE, under the one lifecycle status it honours for that version, and
//! every answer derived from the catalog follows that status:
//!
//! * a version published as offered (`ACTIVE`) is one a NEW cluster of some broker
//!   category may be built on, and one an upgrade may LAND on, so the published
//!   upgrade table names it as a target of the versions below it on its line;
//! * a version published as deprecated (`DEPRECATED`) is built on by no new
//!   cluster and named as the target of no published row, while the table goes on
//!   publishing the path OFF it, because that path is how a cluster still running
//!   it is moved forward.
//!
//! So the catalog a client reads and the gates the next call is admitted on cannot
//! contradict each other: a client that picks a version out of the listing is never
//! refused for it, and one that plans an upgrade off the published table is never
//! offered software the service has stopped installing.
//!
//! The rows differ along what the rule generalises over: the lifecycle status, the
//! FORM of the version string (a three-component release, a four-component one, the
//! `.tiered` storage line, the `.x` patch name and the `.kraft` metadata-mode
//! lines), where the version sits on its line (the oldest release, the middle, the
//! newest) and which broker category is offered it. The derived half is then
//! asserted EXHAUSTIVELY over every version the listing publishes, which is the
//! whole input space of the rule, and every expectation is read off the WIRE — the
//! listing, the published table and the refusals' own valid-value lists — so no
//! half is asserted against the helper that computes it.

use std::collections::BTreeMap;

use crate::kafka_harness::{
    poll_until_active, v2_provisioned_body, Emulator, Reply, kafka_version_line,
    kafka_version_release, KRAFT_LINE,
};

/// The `KafkaVersionStatus` values the model declares.
const ACTIVE: &str = "ACTIVE";
/// See [`ACTIVE`].
const DEPRECATED: &str = "DEPRECATED";

/// A broker instance type of each category, so the offering of both is read.
const STANDARD_INSTANCE_TYPE: &str = "kafka.m5.large";
/// See [`STANDARD_INSTANCE_TYPE`].
const EXPRESS_INSTANCE_TYPE: &str = "express.m7g.large";

/// The `(version, status)` rows `ListKafkaVersions` publishes, in published order.
async fn published_rows(emulator: &Emulator) -> Vec<(String, String)> {
    let reply = emulator.call("GET", "/v1/kafka-versions", None).await;
    assert_eq!(
        reply.status, 200,
        "the version listing must succeed, got {} {}",
        reply.status, reply.body
    );
    reply
        .at("/kafkaVersions")
        .as_array()
        .unwrap_or_else(|| panic!("expected a kafkaVersions list, got {}", reply.body))
        .iter()
        .map(|entry| {
            (
                entry["version"]
                    .as_str()
                    .unwrap_or_else(|| panic!("a row without a version: {entry}"))
                    .to_string(),
                entry["status"]
                    .as_str()
                    .unwrap_or_else(|| panic!("a row without a status: {entry}"))
                    .to_string(),
            )
        })
        .collect()
}

/// The `(sourceVersion, targetVersions)` rows the published upgrade table carries.
async fn published_table(emulator: &Emulator) -> Vec<(String, Vec<String>)> {
    let reply = emulator
        .call("GET", "/v1/compatible-kafka-versions", None)
        .await;
    assert_eq!(
        reply.status, 200,
        "the published upgrade table must succeed, got {} {}",
        reply.status, reply.body
    );
    reply
        .at("/compatibleKafkaVersions")
        .as_array()
        .unwrap_or_else(|| panic!("expected a compatibleKafkaVersions list, got {}", reply.body))
        .iter()
        .map(|entry| {
            let source = entry["sourceVersion"]
                .as_str()
                .unwrap_or_else(|| panic!("a row without a sourceVersion: {entry}"))
                .to_string();
            let targets = entry["targetVersions"]
                .as_array()
                .unwrap_or_else(|| panic!("a row without targetVersions: {entry}"))
                .iter()
                .map(|value| {
                    value
                        .as_str()
                        .unwrap_or_else(|| panic!("a non-string target version: {entry}"))
                        .to_string()
                })
                .collect();
            (source, targets)
        })
        .collect()
}

/// The versions a create of `instance_type`'s broker category names as valid, read
/// off the wire from the refusal of a version no catalog row publishes.
async fn offered_for_a_new_cluster(emulator: &Emulator, instance_type: &str) -> Vec<String> {
    let probe = emulator
        .create_cluster_v2(v2_provisioned_body(
            &format!("offering-probe-{}", instance_type.replace('.', "-")),
            "0.0.1-does-not-exist",
            instance_type,
        ))
        .await;
    assert_eq!(
        (probe.status, probe.error_code()),
        (400, "BadRequestException"),
        "case {instance_type}: expected a refusal to read the offering from, got {} {}",
        probe.status,
        probe.body
    );
    advertised(probe.error_message(), instance_type)
}

/// The versions a refusal advertises as valid, in the order it names them.
fn advertised(message: &str, case: &str) -> Vec<String> {
    let (_, tail) = message.split_once("Valid values: [").unwrap_or_else(|| {
        panic!("case {case}: the refusal must carry a valid-value list, got {message:?}")
    });
    tail.strip_suffix(']')
        .unwrap_or_else(|| panic!("case {case}: the list must be closed, got {message:?}"))
        .split(", ")
        .map(str::to_string)
        .collect()
}

/// RULE: each version is published once, under the status the service honours, and
/// the versions published as offered are exactly the ones SOME broker category is
/// offered for a new cluster.
#[tokio::test]
async fn each_version_is_published_once_under_the_status_the_service_honours() {
    let emulator = Emulator::new();
    let rows = published_rows(&emulator).await;

    // Hand-written from the catalog Amazon MSK publishes (the Developer Guide's
    // "Supported Apache Kafka versions" list and the rows the service itself
    // publishes), spanning both statuses and every FORM of version string the
    // catalog uses, and naming versions on both sides of the line the service has
    // most recently stopped offering.
    let expected: &[(&str, &str)] = &[
        ("1.1.1", DEPRECATED),
        ("2.4.1.1", DEPRECATED),
        ("2.8.2.tiered", DEPRECATED),
        ("3.5.1", DEPRECATED),
        ("3.6.0", DEPRECATED),
        ("3.6.0.1", DEPRECATED),
        ("3.7.x", DEPRECATED),
        ("3.7.x.kraft", DEPRECATED),
        ("3.8.x", ACTIVE),
        ("3.8.x.kraft", ACTIVE),
        ("3.9.x", ACTIVE),
        ("3.9.x.kraft", ACTIVE),
        ("4.0.x.kraft", ACTIVE),
        ("4.1.x.kraft", ACTIVE),
        ("4.2.x.kraft", ACTIVE),
    ];
    for (version, status) in expected {
        let published: Vec<&str> = rows
            .iter()
            .filter(|(name, _)| name == version)
            .map(|(_, published)| published.as_str())
            .collect();
        assert_eq!(
            published,
            vec![*status],
            "case version={version:?}: expected one {status:?} row, got {published:?}"
        );
    }

    // A version string the catalog publishes no row for is published by none,
    // whatever spelling it is asked for under.
    for absent in ["3.8.link", "3.9.link", "3.8.x.tiered", "2.8.2", "9.9.9", ""] {
        assert!(
            !rows.iter().any(|(name, _)| name == absent),
            "case version={absent:?}: must not be published, got {rows:?}"
        );
    }

    // Exhaustively: no version is published twice, and both statuses really occur,
    // so the fold a client computes over the page loses nothing.
    let mut per_version: BTreeMap<&String, usize> = BTreeMap::new();
    for (version, _) in &rows {
        *per_version.entry(version).or_default() += 1;
    }
    assert!(
        per_version.values().all(|published| *published == 1),
        "every version must be published once, got {per_version:?}"
    );
    for status in [ACTIVE, DEPRECATED] {
        assert!(
            rows.iter().any(|(_, published)| published == status),
            "case status={status:?}: the catalog must publish a row under it, got {rows:?}"
        );
    }

    // And the offered half is exactly what a create is admitted on: the versions
    // published `ACTIVE` are the union of the two broker categories' offerings,
    // read from each category's own refusal, so a client picking a version out of
    // the listing is never refused for it and no refusal names a version the
    // listing publishes as deprecated.
    let standard = offered_for_a_new_cluster(&emulator, STANDARD_INSTANCE_TYPE).await;
    let express = offered_for_a_new_cluster(&emulator, EXPRESS_INSTANCE_TYPE).await;
    let offered_somewhere: Vec<&String> = rows
        .iter()
        .filter(|(_, status)| status == ACTIVE)
        .map(|(version, _)| version)
        .collect();
    for version in &offered_somewhere {
        assert!(
            standard.contains(version) || express.contains(version),
            "case version={version:?}: a version published as offered must be one some broker \
             category may build a new cluster on, got {standard:?} and {express:?}"
        );
    }
    for version in standard.iter().chain(express.iter()) {
        assert!(
            offered_somewhere.contains(&version),
            "case version={version:?}: a create may only be offered a version the catalog \
             publishes as offered, got {rows:?}"
        );
    }
}

/// RULE: deprecating a version narrows what an upgrade may LAND on and never what
/// it may start FROM — asserted exhaustively over every version the listing
/// publishes, against the table the same service publishes.
#[tokio::test]
async fn a_deprecated_version_is_no_target_and_still_a_source() {
    let emulator = Emulator::new();
    let rows = published_rows(&emulator).await;
    let table = published_table(&emulator).await;

    let status_of = |version: &str| -> Option<String> {
        rows.iter()
            .find(|(name, _)| name == version)
            .map(|(_, status)| status.clone())
    };
    let is_target = |version: &str| -> bool {
        table
            .iter()
            .any(|(_, targets)| targets.iter().any(|target| target == version))
    };

    // Exhaustive over the published catalog: the status decides whether a version
    // is a landing place, and never whether a path off it is published.
    let mut deprecated_sources = 0usize;
    for (version, status) in &rows {
        if status == DEPRECATED {
            assert!(
                !is_target(version),
                "case version={version:?}: a deprecated version must be no source's upgrade \
                 target, got the table {table:?}"
            );
            deprecated_sources += usize::from(
                table
                    .iter()
                    .any(|(source, targets)| source == version && !targets.is_empty()),
            );
            continue;
        }
        // An offered version with an older offered version on its own line is one
        // that line's cluster can be moved onto, so the table names it.
        let has_an_older_offered_version = rows.iter().any(|(other, other_status)| {
            other_status == ACTIVE
                && kafka_version_line(other) == kafka_version_line(version)
                && kafka_version_release(other) < kafka_version_release(version)
        });
        assert!(
            is_target(version) || !has_an_older_offered_version,
            "case version={version:?}: an offered version with an older offered version on its \
             own line must be a published target, got the table {table:?}"
        );
    }
    assert!(
        deprecated_sources > 0,
        "the table must publish the upgrade path off a deprecated version, got {table:?}"
    );

    // Named rows, so a drift says which version drifted: the KRaft crossing, a
    // deprecated ZooKeeper-mode release and the deprecated `.kraft` line below the
    // offered ones.
    for (case, version, expected_status, expected_target) in [
        ("the-final-offered-zookeeper-release", "3.9.x", ACTIVE, true),
        ("a-deprecated-zookeeper-release", "3.6.0", DEPRECATED, false),
        ("a-deprecated-kraft-line", "3.7.x.kraft", DEPRECATED, false),
        ("the-newest-kraft-line", "4.2.x.kraft", ACTIVE, true),
    ] {
        assert_eq!(
            status_of(version).as_deref(),
            Some(expected_status),
            "case {case}: expected {version:?} published {expected_status:?}, got {:?}",
            status_of(version)
        );
        assert_eq!(
            is_target(version),
            expected_target,
            "case {case}: expected {version:?} to be a published target={expected_target}, got \
             the table {table:?}"
        );
        assert!(
            table.iter().any(|(source, _)| source == version),
            "case {case}: the table must publish a row off {version:?}, got {table:?}"
        );
    }

    // Every KRaft target sits on the KRaft line: the one crossing aside, which the
    // ZooKeeper-mode rows carry, a target is on its source's own line.
    for (source, targets) in &table {
        for target in targets {
            assert!(
                kafka_version_line(target) == kafka_version_line(source)
                    || (kafka_version_line(source).is_empty()
                        && kafka_version_line(target) == KRAFT_LINE
                        && kafka_version_release(target) == kafka_version_release(source)),
                "case source={source:?}: target {target:?} is on another build line, got \
                 {targets:?}"
            );
        }
    }
}

/// RULE, end to end: a create naming a version the catalog publishes as offered is
/// accepted and the cluster reports that version back, while one naming a version
/// it publishes as deprecated is refused in the service's own sentence and mints
/// nothing.
#[tokio::test]
async fn the_create_gate_follows_the_published_status() {
    let emulator = Emulator::new();
    let rows = published_rows(&emulator).await;
    let standard = offered_for_a_new_cluster(&emulator, STANDARD_INSTANCE_TYPE).await;

    let offered = standard
        .first()
        .unwrap_or_else(|| panic!("the refusal must name the offering, got {standard:?}"))
        .clone();
    let deprecated = rows
        .iter()
        .find(|(_, status)| status == DEPRECATED)
        .map(|(version, _)| version.clone())
        .unwrap_or_else(|| panic!("the catalog must publish a deprecated version, got {rows:?}"));

    let accepted = emulator
        .create_cluster_v2(v2_provisioned_body(
            "status-offered",
            &offered,
            STANDARD_INSTANCE_TYPE,
        ))
        .await;
    assert_eq!(
        accepted.status, 200,
        "case {offered:?}: an offered version must build a cluster, got {} {}",
        accepted.status, accepted.body
    );
    let arn = accepted
        .at("/clusterArn")
        .as_str()
        .unwrap_or_else(|| panic!("the create minted no clusterArn: {}", accepted.body))
        .to_string();
    poll_until_active(&emulator, &arn, "status-offered").await;
    // Round trip: the cluster runs the version it was asked for, as this service's
    // own reader reports it.
    let described = emulator.describe_v2(&arn).await;
    assert_eq!(
        described
            .at("/clusterInfo/provisioned/currentBrokerSoftwareInfo/kafkaVersion")
            .as_str(),
        Some(offered.as_str()),
        "case {offered:?}: the cluster must report the version it was built on, got {}",
        described.body
    );

    let refused: Reply = emulator
        .create_cluster_v2(v2_provisioned_body(
            "status-deprecated",
            &deprecated,
            STANDARD_INSTANCE_TYPE,
        ))
        .await;
    assert_eq!(
        (refused.status, refused.error_code()),
        (400, "BadRequestException"),
        "case {deprecated:?}: a deprecated version must be refused, got {} {}",
        refused.status,
        refused.body
    );
    assert_eq!(
        refused.at("/invalidParameter").as_str(),
        Some("kafkaVersion"),
        "case {deprecated:?}: the refusal must name the member at fault, got {}",
        refused.body
    );
    let listed = advertised(refused.error_message(), &deprecated);
    assert_eq!(
        listed, standard,
        "case {deprecated:?}: the refusal must advertise the category's offering, got {listed:?}"
    );
    assert!(
        !emulator
            .list_v2("")
            .await
            .at("/clusterInfoList")
            .as_array()
            .is_some_and(|clusters| clusters
                .iter()
                .any(|entry| entry["clusterName"].as_str() == Some("status-deprecated"))),
        "case {deprecated:?}: a refused create must mint no cluster"
    );
}
