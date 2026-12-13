// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH instance types a REQUEST may name, on every member that
//! names one.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees rather than what a handler returns. The harness comes from
//! [`super::domain_lifecycle`] and the limit read from the suite that owns that operation
//! ([`super::instance_type_limits`]); this suite adds no second copy of either.
//!
//! The rule under test: the set an instance-type member is held to is the catalog the
//! service PUBLISHES. The `OpenSearchPartitionInstanceType` value set this model carries is
//! an older snapshot of that same catalog — it declares neither the families the service
//! has published since nor their sizes — so it bounds neither what a catalog read reports
//! nor what a request may carry: a member naming a type the catalog publishes is served
//! wherever that member appears, and a value the catalog publishes no entry for is refused
//! with the catalog as the set it states.
//!
//! What the sibling suites hold: [`super::published_instance_type_value_set`] the
//! MEMBERSHIP of the stated set, [`super::exploratory_order`] its ORDER,
//! [`super::published_catalog_keying`] what the two catalog READS report, and
//! [`super::node_role_scope`] which ROLE each tier's type has to be published for. This one
//! holds the admission itself: that the catalog and the request boundary are one set.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::published_instance_types;
use service_common::validation_message::hashed_enum_order;

use super::constraint_refusal_messages::{clause, message, report, value_set};
use super::domain_lifecycle::{
    error_code, settled_domain, Answer, Emulator, RECORDED_NOT_FOUND_STATUS,
};
use super::instance_type_limits::describe_limits;

/// A release that offers every family named below, so a case is about the instance type it
/// carries rather than about the release it names.
const OFFERED_VERSION: &str = "OpenSearch_2.19";

/// Instance types the service's catalog publishes that the modelled snapshot does NOT
/// declare, spanning what the rule generalises over: the instance CLASS (general-purpose,
/// memory-optimized, OpenSearch-optimized), the hardware GENERATION (Graviton3, Graviton4,
/// the second OpenSearch-optimized one) and the SIZE a family is named in (its smallest and
/// its largest).
///
/// Source: the instance types the service's own catalog publishes
/// (`crate::state::published_instance_types`, which `ListInstanceTypeDetails` serves), each
/// read back off the answers below rather than assumed.
const BEYOND_THE_SNAPSHOT: [&str; 5] = [
    "m7g.medium.search",
    "m7g.16xlarge.search",
    "r7g.2xlarge.search",
    "m8g.4xlarge.search",
    "or2.large.search",
];

/// A type the snapshot DOES declare, carried beside the rows above as the control: the one
/// set admits both, so no case rests on a type being outside the snapshot.
const WITHIN_THE_SNAPSHOT: &str = "m5.large.search";

/// Values the catalog publishes no entry for, spanning what a value outside it looks like:
/// a family that does not exist, a size a family the catalog publishes is not offered in,
/// and a value that is not an instance type at all.
const OUTSIDE_THE_CATALOG: [&str; 3] = [
    "t9.nonexistent.search",
    "m7g.128xlarge.search",
    "not-an-instance-type",
];

/// The bracketed value set every refusal below states: the catalog the service publishes,
/// in the order this front door states an enumerated type's values.
fn published_value_set() -> String {
    value_set(&hashed_enum_order(&published_instance_types()))
}

/// The member of a reported `ClusterConfig` a row reads its type back from, as the JSON
/// path to it — a numeric step naming a list position.
fn at<'a>(reported: &'a Value, path: &[&str]) -> &'a Value {
    let mut here = reported;
    for step in path {
        here = match step.parse::<usize>() {
            Ok(index) => &here[index],
            Err(_) => &here[*step],
        };
    }
    here
}

/// `CreateDomain`: `POST /2021-01-01/opensearch/domain`, with `cluster` as its
/// `ClusterConfig` on the release every row names.
async fn create(emulator: &Emulator, name: &str, cluster: Value) -> Answer {
    emulator
        .create(json!({
            "DomainName": name,
            "EngineVersion": OFFERED_VERSION,
            "ClusterConfig": cluster,
        }))
        .await
}

/// A cluster configuration naming `instance_type` as its DATA nodes' type.
fn data_nodes(instance_type: &str) -> Value {
    json!({ "InstanceType": instance_type, "InstanceCount": 2 })
}

/// A cluster configuration naming `instance_type` as its DEDICATED MASTER type.
fn dedicated_masters(instance_type: &str) -> Value {
    json!({
        "InstanceType": WITHIN_THE_SNAPSHOT,
        "InstanceCount": 2,
        "DedicatedMasterEnabled": true,
        "DedicatedMasterType": instance_type,
        "DedicatedMasterCount": 3,
    })
}

/// A cluster configuration naming `instance_type` as the type of a coordinator NODE OPTION.
fn node_option(instance_type: &str) -> Value {
    json!({
        "InstanceType": WITHIN_THE_SNAPSHOT,
        "InstanceCount": 2,
        "NodeOptions": [{
            "NodeType": "coordinator",
            "NodeConfig": { "Enabled": true, "Type": instance_type, "Count": 2 },
        }],
    })
}

/// RULE: a create naming a type the catalog publishes is SERVED, whatever member of the
/// cluster configuration named it, and the provisioned domain runs the type it was asked
/// for — read back through the operation that reports a domain.
#[tokio::test]
async fn a_published_type_may_be_named_by_every_member_of_a_cluster_configuration() {
    let emulator = Emulator::new();

    // (case, the cluster configuration, the member the type is read back from). The rows
    // span the members that name an instance type and the types each of them admits: the
    // data nodes take every row of the table, while the dedicated masters and a coordinator
    // node option take the families published for those roles.
    let mut rows: Vec<(String, Value, Vec<&str>)> = Vec::new();
    for instance_type in BEYOND_THE_SNAPSHOT.iter().chain([&WITHIN_THE_SNAPSHOT]) {
        rows.push((
            format!("{instance_type} as the data nodes"),
            data_nodes(instance_type),
            vec!["InstanceType"],
        ));
    }
    for instance_type in ["m7g.large.search", "r7g.2xlarge.search", "m8g.4xlarge.search"] {
        rows.push((
            format!("{instance_type} as the dedicated masters"),
            dedicated_masters(instance_type),
            vec!["DedicatedMasterType"],
        ));
        rows.push((
            format!("{instance_type} as a coordinator node option"),
            node_option(instance_type),
            vec!["NodeOptions", "0", "NodeConfig", "Type"],
        ));
    }

    for (index, (case, cluster, member)) in rows.into_iter().enumerate() {
        let name = format!("admitted-type-{index}");
        let expected = at(&cluster, &member).clone();
        let created = create(&emulator, &name, cluster).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the create to be served, got {} {:?}",
            created.status, created.body
        );

        // Read back through the operation that reports a domain, once the provisioning the
        // clock owes has fallen due.
        let status = settled_domain(&emulator, &name).await;
        let reported = at(&status["ClusterConfig"], &member).clone();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the domain to run the type the create named, got {:?}",
            status["ClusterConfig"]
        );
    }
}

/// RULE: the same set holds on the member a limits read RESOLVES an instance type by — a
/// URI label on another operation — so a type the catalog publishes has limits published
/// for it.
#[tokio::test]
async fn a_published_type_may_be_named_by_the_limit_reads_label() {
    let emulator = Emulator::new();

    for instance_type in BEYOND_THE_SNAPSHOT.iter().chain([&WITHIN_THE_SNAPSHOT]) {
        let answer = describe_limits(&emulator, OFFERED_VERSION, instance_type, "").await;
        assert_eq!(
            answer.status, 200,
            "case {instance_type:?}: expected the limits read to be served, got {} {:?}",
            answer.status, answer.body
        );
        let limits = answer.body["LimitsByRole"]["data"]["InstanceLimits"].clone();
        assert!(
            !limits.is_null(),
            "case {instance_type:?}: expected the data role's limits, got {:?}",
            answer.body
        );
    }
}

/// RULE: the same set holds on an UPDATE, which names a cluster configuration too: a change
/// to a type the catalog publishes is served and the domain then runs it.
#[tokio::test]
async fn a_published_type_may_be_named_by_an_update() {
    let emulator = Emulator::new();

    let name = "admitted-type-update";
    let created = create(&emulator, name, data_nodes(WITHIN_THE_SNAPSHOT)).await;
    assert_eq!(
        created.status, 200,
        "case the create the update changes: expected it to be served, got {} {:?}",
        created.status, created.body
    );
    settled_domain(&emulator, name).await;

    for instance_type in ["m7g.large.search", "r7g.2xlarge.search"] {
        let answer = emulator
            .update_config(name, json!({ "ClusterConfig": data_nodes(instance_type) }))
            .await;
        assert_eq!(
            answer.status, 200,
            "case {instance_type:?}: expected the update to be served, got {} {:?}",
            answer.status, answer.body
        );
        let status = settled_domain(&emulator, name).await;
        assert_eq!(
            status["ClusterConfig"]["InstanceType"].as_str(),
            Some(instance_type),
            "case {instance_type:?}: expected the domain to run the type the update named, \
             got {:?}",
            status["ClusterConfig"]
        );
    }
}

/// RULE: a value the catalog publishes no entry for is refused with `400
/// ValidationException`, stating the published catalog as the set the member admits at the
/// member path the value was carried at — and the create it was sent on leaves no domain
/// behind.
#[tokio::test]
async fn a_value_the_catalog_publishes_none_of_is_refused_with_the_published_set() {
    let emulator = Emulator::new();
    let admitted = published_value_set();

    for (index, value) in OUTSIDE_THE_CATALOG.into_iter().enumerate() {
        // (case, the cluster configuration, the member path the clause is stated at).
        let rows: Vec<(String, Value, String)> = vec![
            (
                format!("{value} as the data nodes"),
                data_nodes(value),
                "clusterConfig.instanceType".to_owned(),
            ),
            (
                format!("{value} as the dedicated masters"),
                dedicated_masters(value),
                "clusterConfig.dedicatedMasterType".to_owned(),
            ),
            (
                format!("{value} as a coordinator node option"),
                node_option(value),
                "clusterConfig.nodeOptions.1.member.nodeConfig.type".to_owned(),
            ),
        ];

        for (offset, (case, cluster, path)) in rows.into_iter().enumerate() {
            let name = format!("refused-type-{index}-{offset}");
            let answer = create(&emulator, &name, cluster).await;
            assert_eq!(
                answer.status, 400,
                "case {case:?}: expected HTTP 400, got {} with {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                error_code(&answer),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {:?}",
                answer.body
            );
            let stated = message(&answer, &case);
            let expected = report(&[clause(value, &path, &admitted)]);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the published catalog as the value set, got \
                 {stated:?}"
            );

            // A refused create leaves nothing behind: the domain it named does not exist.
            let read = emulator.describe(&name).await;
            assert_eq!(
                read.status, RECORDED_NOT_FOUND_STATUS,
                "case {case:?}: expected the refused create to leave no domain, got {} {:?}",
                read.status, read.body
            );
        }

        // ... and on the member another operation resolves an instance type by, where the
        // clause names the label itself.
        let answer = describe_limits(&emulator, OFFERED_VERSION, value, "").await;
        let case = format!("{value} on the limits read's label");
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            answer.status, answer.body
        );
        let stated = message(&answer, &case);
        let expected = report(&[clause(value, "instanceType", &admitted)]);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the published catalog as the value set, got {stated:?}"
        );
    }
}

/// RULE: the set a refusal states is the one the service ACCEPTS, so every type it names is
/// a type the catalog publishes and every type the catalog publishes is named — the two
/// surfaces are one set, which is what keeps a caller from being offered a value the next
/// request is refused for.
#[tokio::test]
async fn the_stated_set_is_the_catalog_a_request_may_name_from() {
    let emulator = Emulator::new();

    let answer = describe_limits(&emulator, OFFERED_VERSION, "t9.nonexistent.search", "").await;
    let stated = message(&answer, "a nonexistent family");
    let listed: Vec<&str> = stated
        .rsplit_once("enum value set: [")
        .and_then(|(_, tail)| tail.strip_suffix(']'))
        .unwrap_or_else(|| panic!("expected a bracketed value set, got {stated:?}"))
        .split(", ")
        .collect();

    let published = published_instance_types();
    for instance_type in &published {
        assert!(
            listed.contains(instance_type),
            "case {instance_type:?}: a type the catalog publishes must be stated as \
             accepted, got {} values",
            listed.len()
        );
    }
    assert_eq!(
        listed.len(),
        published.len(),
        "the stated set must be the published catalog, got {} values against the catalog's \
         {}",
        listed.len(),
        published.len()
    );
}
