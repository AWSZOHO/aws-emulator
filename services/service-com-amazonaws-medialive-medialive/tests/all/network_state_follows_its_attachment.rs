// SPDX-License-Identifier: CC0-1.0

//! What a MediaLive Anywhere network's ATTACHMENT governs — and what it does not
//! — end to end over the restJson1 wire.
//!
//! The rule under test has two halves:
//!
//! 1. A network's `State` does NOT follow what is attached to it. Nothing is
//!    provisioned for a network, so a created or just-changed one is SETTLED the
//!    moment the call returns and reads `IDLE` — the state a caller waits for
//!    before deleting one — whether or not a cluster maps one of its interfaces
//!    onto it (recorded behaviour).
//! 2. What a cluster's mapping DOES govern is `DeleteNetwork`: a network whose
//!    id a cluster's `NetworkSettings.InterfaceMappings` carries is refused 409
//!    `ConflictException` with the fixed sentence of that refusal class and left
//!    exactly as it was; one nothing maps is deleted. The network's own
//!    `AssociatedClusterIds` reports no cluster either way (recorded
//!    behaviour), so the refusal is the one signal that the network is held.
//!
//! The rows differ along what the rule generalises over: how many clusters map the
//! network under test (none, one, two), whether a cluster maps it through two
//! interfaces, whether the cluster maps another network instead, whether the
//! network was just created or just updated, and whether the clusters are
//! remapped away afterwards — which is what RELEASES a network a cluster held.
//!
//! The network and cluster helpers are the ones [`crate::networks`] already owns,
//! so every id here is an id the store really minted.

use serde_json::{json, Value};
use service_com_amazonaws_medialive_medialive::state::NETWORK_IN_USE_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use crate::channel_lifecycle::wait_for_the_clock;
use crate::networks::{
    cluster_body, created, created_cluster, describe, id_of, list_member, ClusterSpec, NETWORKS,
};
use crate::wire::{call, error_code, error_message, medialive};

/// The cluster collection URI, for the remap half of the rule
/// (`smithy_query(query="operation", operation="UpdateCluster")`:
/// `PUT /prod/clusters/{ClusterId}`).
const CLUSTERS: &str = "/prod/clusters";

/// The one state a network of this store is in until a delete is accepted for it
/// (`smithy_query(query="shape", shape="NetworkState")`: CREATING |
/// CREATE_FAILED | ACTIVE | DELETING | IDLE | IN_USE | UPDATING | DELETE_FAILED |
/// DELETED).
const IDLE: &str = "IDLE";

/// One cluster of a row: a cluster whose `NetworkSettings.InterfaceMappings`
/// carries one entry naming the single network the spec is handed.
///
/// The spec is handed the ids of exactly the networks it maps, so one shape of
/// cluster body serves every row ([`cluster_body`] is the create suite's own).
const ONE_INTERFACE: ClusterSpec = ClusterSpec {
    settings: true,
    mappings: &[0],
    default_route: None,
};

/// A cluster mapping two of its interfaces onto the one network it is handed.
const TWO_INTERFACES: ClusterSpec = ClusterSpec {
    settings: true,
    mappings: &[0, 0],
    default_route: None,
};

/// One row: which networks each cluster maps, and whether the row then remaps
/// every cluster onto the bystander network.
struct Row {
    case: &'static str,
    /// One entry per cluster: `true` maps the network under test, `false` maps
    /// the bystander network.
    clusters: &'static [bool],
    /// Whether each cluster maps the network it is handed TWICE, so a network a
    /// cluster holds through two interfaces is still held by one cluster.
    twice: bool,
    /// Whether the row changes the network's settings before reading it, so the
    /// rule covers a just-changed network as well as a just-created one.
    update_first: bool,
    /// Whether the row then remaps every cluster onto the bystander network and
    /// asserts the network under test is released.
    remap_away: bool,
}

/// `DescribeNetwork`, asserted to have answered.
async fn read(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let (status, body) = describe(router, id).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeNetwork to answer 200, got {status}: {body}"
    );
    body
}

/// `UpdateCluster`, remapping `cluster`'s single interface onto `network_id`.
async fn remap(router: &MultiServiceRouter, case: &str, cluster: &str, network_id: &str) {
    let (status, body) = call(
        router,
        "PUT",
        &format!("{CLUSTERS}/{cluster}"),
        Some(json!({
            "networkSettings": {
                "interfaceMappings": [
                    { "logicalInterfaceName": "eth0", "networkId": network_id },
                ],
            },
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected UpdateCluster to answer 202, got {status}: {body}"
    );
}

/// `DeleteNetwork` on `id`.
async fn delete(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    call(router, "DELETE", &format!("{NETWORKS}/{id}"), None).await
}

/// Assert the network `id` reads `IDLE` with `holders` cluster(s) mapping it,
/// reports no associated cluster, and that `DeleteNetwork` is refused exactly
/// while a cluster does map it.
async fn assert_idle_and_delete(
    router: &MultiServiceRouter,
    case: &str,
    step: &str,
    id: &str,
    attached: &[String],
) {
    let before = read(router, case, id).await;
    assert_eq!(
        before["state"],
        json!(IDLE),
        "case {case:?}/{step}: expected the network to read {IDLE} with {} cluster(s) holding \
         it, got {:?}",
        attached.len(),
        before["state"]
    );
    assert_eq!(
        list_member(&before, "associatedClusterIds"),
        json!([]),
        "case {case:?}/{step}: expected no associated cluster to be reported, got {:?}",
        before["associatedClusterIds"]
    );

    let (status, answered) = delete(router, id).await;
    if !attached.is_empty() {
        assert_eq!(
            status, 409,
            "case {case:?}/{step}: expected a held network's delete to be refused, \
             got {status}: {answered}"
        );
        assert_eq!(
            error_code(status, &answered),
            "ConflictException",
            "case {case:?}/{step}: expected ConflictException, got {answered}"
        );
        assert_eq!(
            error_message(&answered),
            NETWORK_IN_USE_MESSAGE,
            "case {case:?}/{step}: expected the fixed in-use wording, got {:?}",
            error_message(&answered)
        );
        // The refusal wrote nothing: the network is exactly what it was, still
        // readable in the state it was in.
        assert_eq!(
            read(router, case, id).await,
            before,
            "case {case:?}/{step}: expected the refused delete to leave the network alone"
        );
        return;
    }

    assert_eq!(
        status, 202,
        "case {case:?}/{step}: expected an unheld network's delete to be accepted, \
         got {status}: {answered}"
    );
    assert_eq!(
        answered["state"],
        json!("DELETED"),
        "case {case:?}/{step}: expected the delete to report the terminal DELETED, got {:?}",
        answered["state"]
    );
}

/// Rule: a network reads `IDLE` and reports no associated cluster whatever maps
/// it, and its delete is refused with the fixed in-use sentence exactly while a
/// cluster maps it.
#[tokio::test]
async fn a_networks_delete_follows_the_clusters_mapping_it_while_its_state_reads_idle() {
    let table = [
        Row {
            case: "no cluster at all",
            clusters: &[],
            twice: false,
            update_first: false,
            remap_away: false,
        },
        Row {
            case: "one cluster on the network",
            clusters: &[true],
            twice: false,
            update_first: false,
            remap_away: false,
        },
        Row {
            case: "two clusters on the network",
            clusters: &[true, true],
            twice: false,
            update_first: false,
            remap_away: false,
        },
        Row {
            case: "one cluster mapping it through two interfaces",
            clusters: &[true],
            twice: true,
            update_first: false,
            remap_away: false,
        },
        Row {
            case: "a cluster on the bystander network only",
            clusters: &[false],
            twice: false,
            update_first: false,
            remap_away: false,
        },
        Row {
            case: "a held network whose settings were just changed",
            clusters: &[true],
            twice: false,
            update_first: true,
            remap_away: false,
        },
        Row {
            case: "an unheld network whose settings were just changed",
            clusters: &[],
            twice: false,
            update_first: true,
            remap_away: false,
        },
        Row {
            case: "the only cluster remapped away",
            clusters: &[true],
            twice: false,
            update_first: false,
            remap_away: true,
        },
        Row {
            case: "both clusters remapped away",
            clusters: &[true, true],
            twice: false,
            update_first: false,
            remap_away: true,
        },
    ];

    for Row {
        case,
        clusters,
        twice,
        update_first,
        remap_away,
    } in table
    {
        let router = medialive();

        // Two networks: the one under test and a bystander for a cluster to map
        // instead of — or to be remapped onto.
        let subject = id_of(
            case,
            &created(&router, case, json!({ "name": "subject" })).await,
        );
        let bystander = id_of(
            case,
            &created(&router, case, json!({ "name": "bystander" })).await,
        );

        let spec = if twice { TWO_INTERFACES } else { ONE_INTERFACE };
        let mut cluster_ids: Vec<String> = Vec::new();
        let mut holding: Vec<String> = Vec::new();
        for (index, on_subject) in clusters.iter().enumerate() {
            let mapped = if *on_subject {
                subject.clone()
            } else {
                bystander.clone()
            };
            let body = cluster_body(format!("cluster-{index}"), &spec, &[mapped]);
            let cluster = created_cluster(&router, case, body).await;
            if *on_subject {
                holding.push(cluster.clone());
            }
            cluster_ids.push(cluster);
        }

        if update_first {
            let (status, updated) = call(
                &router,
                "PUT",
                &format!("{NETWORKS}/{subject}"),
                Some(json!({ "ipPools": [{ "cidr": "192.0.2.64/26" }] })),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected UpdateNetwork to answer 200, got {status}: {updated}"
            );
            // The update's own answer reports the same state the reader does:
            // one stored record, not one per operation.
            assert_eq!(
                updated["state"],
                json!(IDLE),
                "case {case:?}: expected the update to report {IDLE}, got {:?}",
                updated["state"]
            );
        }

        assert_idle_and_delete(&router, case, "as created", &subject, &holding).await;

        if !remap_away {
            continue;
        }

        // Remapping every cluster onto the bystander RELEASES the network under
        // test: nothing is attached to it any more, so its delete is accepted —
        // while the bystander is now the held one.
        for cluster in &cluster_ids {
            remap(&router, case, cluster, &bystander).await;
        }
        wait_for_the_clock();

        assert_idle_and_delete(&router, case, "once remapped", &subject, &[]).await;
        let held = read(&router, case, &bystander).await;
        assert_eq!(
            list_member(&held, "associatedClusterIds"),
            json!([]),
            "case {case:?}: expected the bystander to report no associated cluster either, got \
             {:?}",
            held["associatedClusterIds"]
        );
        assert!(
            !cluster_ids.is_empty(),
            "case {case:?}: a remapping row maps at least one cluster"
        );
        let (status, refused) = delete(&router, &bystander).await;
        assert_eq!(
            status, 409,
            "case {case:?}: expected the network the clusters were remapped onto to refuse its \
             delete, got {status}: {refused}"
        );
        assert_eq!(
            error_message(&refused),
            NETWORK_IN_USE_MESSAGE,
            "case {case:?}: expected the fixed in-use wording, got {:?}",
            error_message(&refused)
        );
    }
}
