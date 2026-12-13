// SPDX-License-Identifier: CC0-1.0

//! The namespace context value is the CLUSTER's: two clusters of one account
//! answer two different identifiers, each the one its own control-plane record
//! publishes.
//!
//! The rule itself — a niladic Amazon Redshift context value naming the
//! warehouse's namespace resolves to the identifier the control plane publishes
//! for the namespace holding that warehouse's data, on every front end of its
//! database — and the spellings a client may write it with are owned by
//! [`crate::cluster_namespace_context_function`]. What this suite adds is the
//! axis that one leaves out: the value is read from the warehouse the statement
//! was submitted against, so it moves with the cluster rather than being a
//! constant of the emulator.

use serde_json::{json, Value};

use crate::cluster_lifecycle::Emulator;
use crate::snapshot_data::{create_cluster, query};

/// The initial database both clusters below are created with.
const DATABASE: &str = "devdb";

/// The namespace identifier of the cluster `identifier`, as the control plane
/// publishes it: the token its `ClusterNamespaceArn` ends with ("the namespace
/// Amazon Resource Name (ARN) of the cluster", `smithy_query(query="doc",
/// shape="Cluster", member="ClusterNamespaceArn")`).
async fn published_namespace(emulator: &Emulator, case: &str, identifier: &str) -> String {
    let described = emulator
        .call("DescribeClusters", &[("ClusterIdentifier", identifier)])
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: DescribeClusters {identifier} expected 200, got {} with body {}",
        described.status, described.body
    );
    let arn = described.text("ClusterNamespaceArn").unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected {identifier} to publish a namespace ARN, got body {}",
            described.body
        )
    });
    let identifier = arn.rsplit(':').next().unwrap_or_default().to_string();
    assert!(
        !identifier.is_empty() && arn.ends_with(&format!(":namespace:{identifier}")),
        "case {case:?}: expected the published ARN {arn:?} to name a namespace"
    );
    identifier
}

/// The `Records` `sql` answers on `cluster`'s own database. The Data API
/// harness is [`crate::snapshot_data`]'s, which owns it.
async fn answered(emulator: &Emulator, case: &str, cluster: &str, sql: &str) -> Value {
    query(emulator, case, cluster, DATABASE, sql).await
}

#[tokio::test]
async fn each_cluster_answers_the_namespace_its_own_record_publishes() {
    let case = "two clusters of one account";
    let emulator = Emulator::with_data_api();
    let mut seen: Vec<String> = Vec::new();
    for identifier in ["namespace-of-one", "namespace-of-two"] {
        create_cluster(&emulator, case, identifier, DATABASE).await;
        let namespace = published_namespace(&emulator, case, identifier).await;
        let records = answered(&emulator, case, identifier, "SELECT current_namespace").await;
        assert_eq!(
            records,
            json!([[{"stringValue": namespace.clone()}]]),
            "case {case:?}: expected {identifier} to answer its own namespace {namespace:?}, \
             got {records}"
        );
        seen.push(namespace);
    }
    assert!(
        seen[0] != seen[1],
        "case {case:?}: expected two clusters to hold two namespaces, got {seen:?}"
    );
}
