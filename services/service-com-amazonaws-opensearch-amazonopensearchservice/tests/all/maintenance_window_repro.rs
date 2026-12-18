// SPDX-License-Identifier: CC0-1.0

//! The maintenance EXECUTION WINDOW of a recorded client, pinned end to end on the cluster
//! shape that client provisions: a domain with the smallest number of data nodes a node can
//! be taken out of, no dedicated masters and no warm tier, carrying an access policy that
//! names this account.
//!
//! RULE: an accepted maintenance action leaves its non-terminal statuses by the CLOCK — no
//! client-driven step moves it — and settles on the terminal status this service reports a
//! finished action with, which `ListDomainMaintenances` then reports for that same
//! `MaintenanceId` when narrowed by that very status. The sibling suites assert the rule over
//! the published `MaintenanceType` values and over the cluster shape that publishes a node of
//! every role ([`super::domain_maintenance`], [`super::maintenance_status_value_set`]); this
//! row is the shape a client that only wants a node restarted actually creates, so the walk
//! cannot depend on a domain carrying dedicated masters or a warm tier.
//!
//! The harness is this crate's own ([`super::domain_lifecycle`], [`super::domain_maintenance`],
//! [`super::domain_nodes`]); this suite adds no second copy of it.

use serde_json::json;
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    MAINTAINABLE_DATA_NODES, MAINTENANCE_STATUS_SUCCESS,
};

use super::domain_lifecycle::{settled_domain, string_member, Emulator, REGION};
use super::domain_maintenance::{list, polled_to_terminal, start, status};
use super::domain_nodes::describe_nodes;

/// The domain this suite drives.
const DOMAIN: &str = "maintained-window";

/// The access policy the recorded client creates the domain with: one `Allow` of every
/// action of this service on the domain, naming the account that owns it.
fn account_access_policy() -> String {
    let account = ::engine::emulator_account_id();
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{account}:root") },
            "Action": "es:*",
            "Resource": format!("arn:aws:es:{REGION}:{account}:domain/{DOMAIN}/*"),
        }],
    })
    .to_string()
}

/// RULE: a started action reaches the terminal status this service reports a finished action
/// with, on the reads alone, and the listing narrowed by that status carries the same action.
#[tokio::test]
async fn a_started_action_settles_inside_its_window_on_a_plain_data_node_cluster() {
    let emulator = Emulator::new();
    let created = emulator
        .create(json!({
            "DomainName": DOMAIN,
            "ClusterConfig": {
                "InstanceType": "t3.small.search",
                "InstanceCount": MAINTAINABLE_DATA_NODES,
            },
            "AccessPolicies": account_access_policy(),
        }))
        .await;
    assert_eq!(
        created.status, 200,
        "case CreateDomain({DOMAIN:?}): expected 200, got {} with {:?}",
        created.status, created.body
    );
    // The CONDITION a client waits for before it acts on a node of the domain.
    settled_domain(&emulator, DOMAIN).await;

    // The node the action runs on is one the domain's own census publishes.
    let census = describe_nodes(&emulator, DOMAIN).await;
    let node_id = census.body["DomainNodesStatusList"]
        .as_array()
        .and_then(|nodes| nodes.first().cloned())
        .map(|node| string_member(&node, "NodeId", "the first node of the census"))
        .unwrap_or_else(|| panic!("case DescribeDomainNodes: expected a census, got {:?}", census.body));

    let started = start(&emulator, DOMAIN, "RESTART_SEARCH_PROCESS", Some(&node_id)).await;
    assert_eq!(
        started.status, 200,
        "case StartDomainMaintenance(RESTART_SEARCH_PROCESS): expected 200, got {} with {:?}",
        started.status, started.body
    );
    let maintenance_id = string_member(&started.body, "MaintenanceId", "the accepted action");

    // NOTHING but the status read: the action finishes by the clock, and the statuses the
    // reads saw are ones this service reports.
    let seen = polled_to_terminal(&emulator, DOMAIN, &maintenance_id, "RESTART_SEARCH_PROCESS")
        .await;
    assert_eq!(
        seen.last().map(String::as_str),
        Some(MAINTENANCE_STATUS_SUCCESS),
        "case the polled walk: expected the terminal status this service reports a finished \
         action with, the reads saw {seen:?}"
    );

    // The status that walk ended on is the value a client narrows the listing by, and the
    // listing carries the same action under it.
    let read = status(&emulator, DOMAIN, &maintenance_id).await;
    let reported = string_member(&read.body, "Status", "the terminal read");
    let listed = list(&emulator, DOMAIN, &format!("?status={reported}")).await;
    assert_eq!(
        listed.status, 200,
        "case ListDomainMaintenances(status={reported}): expected 200, got {} with {:?}",
        listed.status, listed.body
    );
    let rows = listed.body["DomainMaintenances"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case ListDomainMaintenances(status={reported}): expected a list, got {:?}", listed.body)
        })
        .clone();
    let found = rows
        .iter()
        .find(|row| row["MaintenanceId"].as_str() == Some(maintenance_id.as_str()))
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case ListDomainMaintenances(status={reported}): expected the finished action to \
                 be listed under the status the read reports, got {rows:?}"
            )
        });
    assert_eq!(
        found["Status"].as_str(),
        Some(reported.as_str()),
        "case ListDomainMaintenances(status={reported}): the row carries the status asked for, \
         got {found:?}"
    );
    assert_eq!(
        found["NodeId"].as_str(),
        Some(node_id.as_str()),
        "case ListDomainMaintenances(status={reported}): the row names the node the request \
         named, got {found:?}"
    );
}
