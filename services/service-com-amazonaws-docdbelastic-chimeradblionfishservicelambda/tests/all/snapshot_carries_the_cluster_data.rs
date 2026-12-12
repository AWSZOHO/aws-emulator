// SPDX-License-Identifier: CC0-1.0

//! What a SNAPSHOT of an elastic cluster holds, and what a restore of one brings up.
//!
//! RULE: a snapshot of an elastic cluster is a record of that cluster's DATA as of the instant
//! it was taken, so `RestoreClusterFromSnapshot` — "Restores an elastic cluster from a
//! snapshot" (`smithy_query(query="doc", shape="RestoreClusterFromSnapshot")`) — brings up a
//! cluster whose endpoint serves the documents and sharded collections the source cluster held
//! then, independently of that cluster: writes made after the snapshot are not in it, writes to
//! either cluster afterwards are its own, and deleting the source cluster — which drops the
//! volume behind its endpoint — leaves the snapshot's data intact. A copy of a snapshot is a
//! copy of the same data.
//!
//! The rows span what the rule generalises over: which snapshot the restore names (the snapshot
//! itself, a copy of it, one whose source cluster has been deleted), the shard key the restored
//! collections are keyed on (a plain field, a field inside a document), the types the documents
//! carry, and how many documents and collections the snapshot holds.
//!
//! Every assertion goes over a real socket the core opened for the cluster, dialled at the
//! address the control plane published; nothing reaches into the service's state.

use ::bson::{doc, Bson, Document};
use ::serde_json::json;

use crate::cluster_mongo_data_plane::{
    first_batch, label, member, ok, write_errors, Emulator, Session, ADMIN_PASSWORD, ADMIN_USER,
    SCRAM_SHA_1,
};

/// The database the suite's collections live in.
const DATABASE: &str = "shop";

/// The code an entry of a sharded write that belongs to no shard is refused with: the shard key
/// the collection needs was not found in it. Source: the engine's own shard-key refusal, which
/// `cluster_mongo_data_plane` pins for a write to a collection sharded on this same wire.
const SHARD_KEY_NOT_FOUND: i32 = 61;

/// Which snapshot a restore names, which is what the first table spans.
#[derive(Clone, Copy, Debug)]
enum Restored {
    /// From the snapshot taken of the cluster.
    FromTheSnapshot,
    /// From a COPY of that snapshot.
    FromACopy,
    /// From the snapshot, after the source cluster has been deleted and the volume behind its
    /// endpoint dropped with it.
    AfterTheSourceWasDeleted,
}

/// One row of the restore table: the data one cluster is given, and which snapshot of it the
/// restore names.
struct Row {
    case: &'static str,
    /// What this row's cluster, snapshot and restored cluster are named after.
    stem: &'static str,
    collection: &'static str,
    /// The field the collection is sharded on.
    field: &'static str,
    documents: Vec<Document>,
    restored_from: Restored,
}

/// One cluster of the suite: its ARN and the address its endpoint answers at.
struct Cluster {
    arn: String,
    endpoint: String,
}

/// Create one cluster and answer what the create published for it.
async fn source_cluster(emulator: &Emulator, case: &str, name: &str) -> Cluster {
    let created = emulator
        .create_cluster(case, name, ADMIN_USER, ADMIN_PASSWORD)
        .await;
    Cluster {
        arn: member(case, &created, "clusterArn"),
        endpoint: member(case, &created, "clusterEndpoint"),
    }
}

/// A session on `endpoint` that has authenticated as the cluster's administrator.
async fn admitted(emulator: &Emulator, case: &str, endpoint: &str) -> Session {
    let mut session = Session::open(emulator, case, endpoint).await;
    let reply = session
        .authenticate(case, SCRAM_SHA_1, ADMIN_USER, ADMIN_PASSWORD)
        .await;
    assert_eq!(
        ok(&reply),
        1.0,
        "case {case}: the administrator must authenticate on {endpoint}, got {reply:?}"
    );
    session
}

/// Shard `DATABASE.collection` on `field`, as a client of an elastic cluster does.
async fn shard(session: &mut Session, case: &str, collection: &str, field: &str) {
    let namespace = format!("{DATABASE}.{collection}");
    let sharded = session
        .command(
            case,
            "admin",
            doc! { "shardCollection": namespace.clone(), "key": { field: "hashed" } },
        )
        .await;
    assert_eq!(
        ok(&sharded),
        1.0,
        "case {case}: expected {namespace} to be sharded on {field}, got {sharded:?}"
    );
}

/// Write `documents` into `collection` and assert every one of them was stored.
async fn store(session: &mut Session, case: &str, collection: &str, documents: &[Document]) {
    let reply = session
        .command(
            case,
            DATABASE,
            doc! { "insert": collection, "documents": documents.to_vec() },
        )
        .await;
    assert_eq!(
        reply.get_i32("n").ok(),
        Some(i32::try_from(documents.len()).expect("the write is small")),
        "case {case}: expected every document of the write to {collection} to be stored, got \
         {reply:?}"
    );
}

/// Every document `collection` holds, read back through the endpoint.
async fn held(session: &mut Session, case: &str, collection: &str) -> Vec<Document> {
    let found = session
        .command(case, DATABASE, doc! { "find": collection, "filter": {} })
        .await;
    assert_eq!(
        ok(&found),
        1.0,
        "case {case}: expected the read of {collection} to be answered, got {found:?}"
    );
    first_batch(case, &found)
}

/// That `held` carries exactly the documents `wanted` names, each by the fields it was written
/// with (the stored document also carries the `_id` the engine minted for it).
fn assert_holds(case: &str, collection: &str, held: &[Document], wanted: &[Document]) {
    assert_eq!(
        held.len(),
        wanted.len(),
        "case {case}: expected {} documents in {collection}, got {held:?}",
        wanted.len()
    );
    for document in wanted {
        assert!(
            held.iter().any(|read| document
                .iter()
                .all(|(name, value)| read.get(name) == Some(value))),
            "case {case}: expected {document:?} in {collection}, got {held:?}"
        );
    }
}

/// Take a snapshot of `cluster_arn` under `name` and answer its ARN.
async fn snapshot(emulator: &Emulator, case: &str, cluster_arn: &str, name: &str) -> String {
    let (status, body) = emulator
        .call(
            "POST",
            "/cluster-snapshot",
            Some(json!({ "clusterArn": cluster_arn, "snapshotName": name })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case}: expected CreateClusterSnapshot to answer 200, got {status} with {body}"
    );
    member(case, &body["snapshot"], "snapshotArn")
}

/// Copy the snapshot `snapshot_arn` under `name` and answer the copy's ARN.
async fn copy(emulator: &Emulator, case: &str, snapshot_arn: &str, name: &str) -> String {
    let (status, body) = emulator
        .call(
            "POST",
            &format!("/cluster-snapshot/{}/copy", label(snapshot_arn)),
            Some(json!({ "targetSnapshotName": name })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case}: expected CopyClusterSnapshot to answer 200, got {status} with {body}"
    );
    member(case, &body["snapshot"], "snapshotArn")
}

/// Restore the snapshot `snapshot_arn` under `name` and answer the cluster it minted.
async fn restore(emulator: &Emulator, case: &str, snapshot_arn: &str, name: &str) -> Cluster {
    let (status, body) = emulator
        .call(
            "POST",
            &format!("/cluster-snapshot/{}/restore", label(snapshot_arn)),
            Some(json!({ "clusterName": name })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case}: expected RestoreClusterFromSnapshot to answer 200, got {status} with {body}"
    );
    let restored = body["cluster"].clone();
    Cluster {
        arn: member(case, &restored, "clusterArn"),
        endpoint: member(case, &restored, "clusterEndpoint"),
    }
}

/// Delete the cluster `cluster_arn`, which closes its endpoint and drops its volume.
async fn delete_cluster(emulator: &Emulator, case: &str, cluster_arn: &str) {
    let (status, body) = emulator
        .call("DELETE", &format!("/cluster/{}", label(cluster_arn)), None)
        .await;
    assert_eq!(
        status, 200,
        "case {case}: expected DeleteCluster to answer 200, got {status} with {body}"
    );
}

/// RULE: a restore of a snapshot brings up a cluster whose endpoint serves the documents the
/// snapshot captured — whichever snapshot the restore names, and whether or not the cluster they
/// were written to still exists.
#[::tokio::test(flavor = "multi_thread")]
async fn a_restored_cluster_serves_the_documents_the_snapshot_captured() {
    let emulator = Emulator::new();
    // The rows span which snapshot the restore names, the form of the shard key, the types the
    // documents carry and how many of them one collection holds.
    let rows: Vec<Row> = vec![
        Row {
            case: "a text shard key, restored from the snapshot",
            stem: "datasrc",
            collection: "orders",
            field: "tenant",
            documents: vec![
                doc! { "tenant": "acme", "total": 12_i32 },
                doc! { "tenant": "globex", "total": 7_i32 },
            ],
            restored_from: Restored::FromTheSnapshot,
        },
        Row {
            case: "a numeric shard key, restored from a copy of the snapshot",
            stem: "readingsrc",
            collection: "readings",
            field: "sensor",
            documents: vec![
                doc! { "sensor": 1_i32, "celsius": 19.5_f64 },
                doc! { "sensor": 2_i32, "celsius": 21_i32 },
                doc! { "sensor": 3_i32, "celsius": 20_i64, "note": "warm" },
            ],
            restored_from: Restored::FromACopy,
        },
        Row {
            case: "a shard key inside a document, restored after the source cluster was deleted",
            stem: "eventsrc",
            collection: "events",
            field: "owner.tenant",
            documents: vec![
                doc! { "owner": { "tenant": "acme" }, "kind": "signup", "seen": true },
            ],
            restored_from: Restored::AfterTheSourceWasDeleted,
        },
    ];
    for row in rows {
        let Row {
            case,
            stem,
            collection,
            field,
            documents,
            restored_from,
        } = row;
        let source = source_cluster(&emulator, case, &format!("{stem}-cluster")).await;
        let mut writer = admitted(&emulator, case, &source.endpoint).await;
        shard(&mut writer, case, collection, field).await;
        store(&mut writer, case, collection, &documents).await;
        assert_holds(
            case,
            collection,
            &held(&mut writer, case, collection).await,
            &documents,
        );

        let taken = snapshot(&emulator, case, &source.arn, &format!("{stem}-snap")).await;
        let named = match restored_from {
            Restored::FromTheSnapshot => taken.clone(),
            Restored::FromACopy => copy(&emulator, case, &taken, &format!("{stem}-copy")).await,
            Restored::AfterTheSourceWasDeleted => {
                delete_cluster(&emulator, case, &source.arn).await;
                taken.clone()
            }
        };
        let restored = restore(&emulator, case, &named, &format!("{stem}-restored")).await;
        assert_ne!(
            restored.endpoint, source.endpoint,
            "case {case}: the restored cluster is a cluster of its own, so it answers at an \
             address of its own, got {}",
            restored.endpoint
        );

        // The documents the snapshot captured, read back through the RESTORED cluster's own
        // endpoint by a client that authenticated with the administrator the snapshot carried.
        let mut reader = admitted(&emulator, case, &restored.endpoint).await;
        assert_holds(
            case,
            collection,
            &held(&mut reader, case, collection).await,
            &documents,
        );
    }
}

/// RULE: what a snapshot holds is the data as of the instant it was taken, and the volume a
/// restore opens is the restored cluster's OWN — so writes made to the source cluster after the
/// snapshot are not in the restored cluster, and writes to the restored cluster are not in the
/// source.
#[::tokio::test(flavor = "multi_thread")]
async fn a_snapshot_holds_the_data_as_of_when_it_was_taken_and_each_volume_is_its_own() {
    let emulator = Emulator::new();
    let case = "a snapshot taken between two writes";
    let collection = "ledger";
    let source = source_cluster(&emulator, case, "pointintime-cluster").await;
    let mut writer = admitted(&emulator, case, &source.endpoint).await;
    shard(&mut writer, case, collection, "tenant").await;
    let before = doc! { "tenant": "acme", "entry": "before the snapshot" };
    store(&mut writer, case, collection, std::slice::from_ref(&before)).await;

    let taken = snapshot(&emulator, case, &source.arn, "pointintime-snap").await;

    // Written to the SOURCE after the snapshot was taken, so no snapshot of it holds this.
    let after = doc! { "tenant": "acme", "entry": "after the snapshot" };
    store(&mut writer, case, collection, std::slice::from_ref(&after)).await;

    let restored = restore(&emulator, case, &taken, "pointintime-restored").await;
    let mut reader = admitted(&emulator, case, &restored.endpoint).await;
    assert_holds(
        case,
        collection,
        &held(&mut reader, case, collection).await,
        std::slice::from_ref(&before),
    );

    // A write through the restored cluster's endpoint is the restored cluster's own: the source
    // still holds exactly what was written to it.
    let only_restored = doc! { "tenant": "globex", "entry": "written to the restored cluster" };
    store(
        &mut reader,
        case,
        collection,
        std::slice::from_ref(&only_restored),
    )
    .await;
    assert_holds(
        case,
        collection,
        &held(&mut reader, case, collection).await,
        &[before.clone(), only_restored],
    );
    assert_holds(
        case,
        collection,
        &held(&mut writer, case, collection).await,
        &[before, after],
    );
}

/// RULE: a snapshot captures which of the cluster's collections are sharded on which key, so the
/// restored cluster holds every write of those collections to the same key — a document carrying
/// no value at it belongs to no shard and is refused as that entry's write error, and one
/// carrying it is stored.
#[::tokio::test(flavor = "multi_thread")]
async fn a_restored_cluster_keeps_the_shard_keys_the_snapshot_captured() {
    let emulator = Emulator::new();
    let case = "the shard keys of a restored cluster";
    let sharded = "keyed";
    let unsharded = "carts";
    let source = source_cluster(&emulator, case, "shardkeys-cluster").await;
    let mut writer = admitted(&emulator, case, &source.endpoint).await;
    shard(&mut writer, case, sharded, "tenant").await;
    store(
        &mut writer,
        case,
        sharded,
        &[doc! { "tenant": "acme", "total": 1_i32 }],
    )
    .await;
    // A collection of the same cluster nobody sharded, whose writes are ordinary writes: the
    // restore must keep that difference too.
    store(&mut writer, case, unsharded, &[doc! { "total": 2_i32 }]).await;

    let taken = snapshot(&emulator, case, &source.arn, "shardkeys-snap").await;
    let restored = restore(&emulator, case, &taken, "shardkeys-restored").await;
    let mut reader = admitted(&emulator, case, &restored.endpoint).await;

    let refused = reader
        .command(
            case,
            DATABASE,
            doc! { "insert": sharded, "documents": [ doc! { "total": 3_i32 } ] },
        )
        .await;
    assert_eq!(
        refused.get_i32("n").ok(),
        Some(0),
        "case {case}: expected the document missing the shard key to be stored by nothing, got \
         {refused:?}"
    );
    assert_eq!(
        write_errors(&refused),
        vec![(0, SHARD_KEY_NOT_FOUND)],
        "case {case}: expected the restored cluster to judge the write against the key the \
         snapshot captured, got {refused:?}"
    );

    // The same collection takes a document that carries the key, and the collection nobody
    // sharded takes one that carries nothing of it.
    store(
        &mut reader,
        case,
        sharded,
        &[doc! { "tenant": "globex", "total": 4_i32 }],
    )
    .await;
    store(&mut reader, case, unsharded, &[doc! { "total": 5_i32 }]).await;
    assert_holds(
        case,
        sharded,
        &held(&mut reader, case, sharded).await,
        &[
            doc! { "tenant": "acme", "total": 1_i32 },
            doc! { "tenant": "globex", "total": 4_i32 },
        ],
    );
    assert_holds(
        case,
        unsharded,
        &held(&mut reader, case, unsharded).await,
        &[doc! { "total": 2_i32 }, doc! { "total": 5_i32 }],
    );
}

/// The shard key of a sharded collection cannot be re-declared: an elastic cluster's collection
/// is created sharded, so `shardCollection` on a namespace the RESTORED cluster already holds is
/// refused — which is itself evidence the restored cluster holds the collection the snapshot
/// captured rather than a namespace nothing has created yet.
#[::tokio::test(flavor = "multi_thread")]
async fn a_restored_cluster_already_holds_the_collections_the_snapshot_captured() {
    let emulator = Emulator::new();
    let case = "the collections of a restored cluster";
    let source = source_cluster(&emulator, case, "collections-cluster").await;
    let mut writer = admitted(&emulator, case, &source.endpoint).await;
    for collection in ["orders", "events"] {
        shard(&mut writer, case, collection, "tenant").await;
        store(
            &mut writer,
            case,
            collection,
            &[doc! { "tenant": "acme", "what": collection }],
        )
        .await;
    }
    let taken = snapshot(&emulator, case, &source.arn, "collections-snap").await;
    let restored = restore(&emulator, case, &taken, "collections-restored").await;
    let mut reader = admitted(&emulator, case, &restored.endpoint).await;

    let listed = reader
        .command(case, DATABASE, doc! { "listCollections": 1_i32 })
        .await;
    let names: Vec<String> = first_batch(case, &listed)
        .iter()
        .filter_map(|entry| entry.get_str("name").ok().map(str::to_string))
        .collect();
    for collection in ["orders", "events"] {
        assert!(
            names.contains(&collection.to_string()),
            "case {case}: expected the restored cluster to hold {collection}, got {names:?}"
        );
    }
    let again = reader
        .command(
            case,
            "admin",
            doc! {
                "shardCollection": format!("{DATABASE}.orders"),
                "key": { "tenant": "hashed" },
            },
        )
        .await;
    assert_eq!(
        ok(&again),
        0.0,
        "case {case}: expected a collection the restored cluster already holds to be refused a \
         second create, got {again:?}"
    );
    assert_eq!(
        again.get_i32("code").ok(),
        Some(48),
        "case {case}: expected the refusal to be the namespace-exists one, got {again:?}"
    );
    // Nothing in the restored cluster was disturbed by the refused create.
    assert_holds(
        case,
        "orders",
        &held(&mut reader, case, "orders").await,
        &[doc! { "tenant": "acme", "what": "orders" }],
    );
    // The documents of a volume are also readable as its databases: the restored cluster
    // publishes the database the snapshot captured.
    let databases = reader
        .command(case, "admin", doc! { "listDatabases": 1_i32 })
        .await;
    let held_databases: Vec<String> = databases
        .get_array("databases")
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| match entry {
                    Bson::Document(entry) => entry.get_str("name").ok().map(str::to_string),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    assert!(
        held_databases.contains(&DATABASE.to_string()),
        "case {case}: expected the restored cluster to publish {DATABASE}, got {held_databases:?}"
    );
}
