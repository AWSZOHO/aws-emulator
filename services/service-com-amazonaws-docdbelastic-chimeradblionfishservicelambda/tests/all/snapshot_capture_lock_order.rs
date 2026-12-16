// SPDX-License-Identifier: CC0-1.0

//! The ORDER a snapshot of an elastic cluster takes the cluster's locks in.
//!
//! RULE: every member of a cluster's storage sits behind a plain, non-reentrant lock, so a path
//! that holds more than one of them at a time takes them in the ONE order the whole crate takes
//! them in — the shard keys before the documents — and never the reverse; two paths taking the
//! same two locks in opposite orders can each end up waiting forever on the lock the other
//! holds. Taking a snapshot holds both at once, because what a snapshot carries is the documents
//! and the shard keys of one instant, so it is one of those paths.
//!
//! The rows span what the rule generalises over: what the cluster holds when its storage is
//! locked (nothing, documents, several sharded collections), and how many paths take the two
//! locks concurrently and in which role.
//!
//! Nothing here waits for a fixed time: a wait is a look-again loop over the condition itself,
//! bounded only so that a lock order that cannot make progress is reported rather than hanging.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ::bson::{doc, Bson, Document};

use ::service_com_amazonaws_docdbelastic_chimeradblionfishservicelambda::state::cluster_data_plane::{
    sharding, ClusterStorage, Volume,
};

/// The database the collections of this suite live in.
const DATABASE: &str = "shop";

/// The field every collection here is sharded on.
const SHARD_FIELD: &str = "tenant";

/// How long a look-again loop keeps looking before it reports that the condition never held.
/// Generous on purpose: it bounds nothing the fixed code waits for, it only turns a lock order
/// that can make no progress into a failed assertion instead of a hung test.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long a look-again loop pauses between two looks at the condition.
const LOOK_AGAIN: Duration = Duration::from_millis(5);

/// Look again until `condition` holds, and answer whether it ever did.
fn poll_until(mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + DEADLINE;
    loop {
        if condition() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// The `shardCollection` command a client sends for `namespace`, and the argument that command
/// carries, as the command layer hands them to [`sharding::shard_collection`].
fn shard_command(namespace: &str) -> (Document, Bson) {
    (
        doc! { "shardCollection": namespace, "key": { SHARD_FIELD: "hashed" } },
        Bson::String(namespace.to_string()),
    )
}

/// Shard one collection exactly as a `shardCollection` command does: the shard keys first, then
/// the documents, which is the order the command layer declares and holds.
///
/// Both the collection and its key come into being inside this ONE critical section, which is
/// what makes "every sharded namespace is a collection the volume holds" an invariant any path
/// holding both locks observes.
fn shard(storage: &ClusterStorage, case: &str, namespace: &str) {
    let (command, argument) = shard_command(namespace);
    let mut keys = storage.lock_shard_keys();
    let mut volume = storage.lock_documents();
    sharding::shard_collection(&mut volume, &mut keys, &command, &argument).unwrap_or_else(
        |refused| panic!("case {case}: expected {namespace} to be sharded, got {refused:?}"),
    );
}

/// Store one document in `collection`, as an ordinary write does.
fn store(storage: &ClusterStorage, case: &str, collection: &str, document: Document) {
    let outcome = storage
        .lock_documents()
        .insert(DATABASE, collection, vec![document], true)
        .unwrap_or_else(|fault| {
            panic!("case {case}: expected the write to {collection} to be taken, got {fault:?}")
        });
    assert_eq!(
        outcome.inserted, 1,
        "case {case}: expected the write to {collection} to store one document, got {outcome:?}"
    );
}

/// The name of the `index`th collection of a case.
fn collection_name(index: usize) -> String {
    format!("c{index}")
}

/// Storage holding `collections` sharded collections of `documents_each` documents each, as a
/// cluster that has been written to holds.
fn prepared(case: &str, collections: usize, documents_each: usize) -> ClusterStorage {
    let storage = ClusterStorage::default();
    for index in 0..collections {
        let collection = collection_name(index);
        shard(&storage, case, &format!("{DATABASE}.{collection}"));
        for entry in 0..documents_each {
            store(
                &storage,
                case,
                &collection,
                doc! { SHARD_FIELD: format!("tenant-{entry}"), "entry": i32::try_from(entry).unwrap_or_default() },
            );
        }
    }
    storage
}

/// How many collections `volume` holds in [`DATABASE`].
fn collections_held(volume: &Volume) -> usize {
    volume
        .database(DATABASE)
        .map_or(0, |database| database.collection_names().len())
}

/// RULE: a capture takes the shard keys BEFORE the documents. Pinned without a race: with the
/// documents lock held, a capture that takes the shard keys first can be seen holding the
/// shard-key lock while it waits for the documents, and one that takes the documents first holds
/// no shard-key lock at all — which is the acquisition order that lets a `shardCollection`
/// holding the shard keys and a capture holding the documents wait on each other forever.
#[test]
fn a_capture_takes_the_shard_keys_before_the_documents() {
    // The rows span what the cluster holds when the snapshot is taken.
    let rows: [(&str, usize, usize); 4] = [
        ("a cluster holding nothing", 0, 0),
        ("a cluster holding one empty sharded collection", 1, 0),
        ("a cluster holding one sharded collection of documents", 1, 3),
        ("a cluster holding several sharded collections", 4, 2),
    ];
    for (case, collections, documents_each) in rows {
        let storage = prepared(case, collections, documents_each);
        // The documents lock, held by this thread for as long as the probe needs it.
        let held_documents = storage.lock_documents();
        let taker = {
            let storage = storage.clone();
            std::thread::spawn(move || storage.capture())
        };
        // The capture is blocked on the documents lock this thread holds. It took the shard
        // keys FIRST exactly when it holds the shard-key lock while so blocked.
        let keys_taken_first = poll_until(|| storage.shard_keys.try_lock().is_err());
        assert!(
            keys_taken_first,
            "case {case}: expected the capture to hold the shard-key lock while it waits for \
             the documents lock, got a capture that took the documents lock first and so can \
             wait on a shardCollection holding the shard keys"
        );
        drop(held_documents);

        let captured = taker
            .join()
            .unwrap_or_else(|_| panic!("case {case}: the capture must complete"));
        assert_eq!(
            captured.shard_keys.len(),
            collections,
            "case {case}: expected the capture to carry {collections} sharded collections, got \
             {:?}",
            captured.shard_keys
        );
        assert_eq!(
            captured.documents.document_count(),
            collections * documents_each,
            "case {case}: expected the capture to carry {} documents, got {}",
            collections * documents_each,
            captured.documents.document_count()
        );
    }
}

/// One row of the concurrency table: how many paths take the two locks in each role.
struct Load {
    case: &'static str,
    /// Paths that shard a collection, each taking the shard keys and then the documents.
    writers: usize,
    /// Paths that take a snapshot of the cluster.
    takers: usize,
    /// How many times each of them does so.
    rounds: usize,
}

/// RULE: a capture and a `shardCollection` run concurrently both complete, whatever their
/// interleaving, and every capture carries a consistent cluster — the one acquisition order
/// makes a capture atomic, so no snapshot holds a sharded namespace whose collection is not in
/// the volume it captured.
#[test]
fn captures_and_shard_commands_run_concurrently_and_each_capture_is_consistent() {
    // The rows span how many paths contend, in which role, and how often.
    let rows = [
        Load {
            case: "one sharding client against one snapshot caller",
            writers: 1,
            takers: 1,
            rounds: 40,
        },
        Load {
            case: "several sharding clients against several snapshot callers",
            writers: 4,
            takers: 4,
            rounds: 15,
        },
        Load {
            case: "one sharding client against many snapshot callers",
            writers: 1,
            takers: 8,
            rounds: 10,
        },
    ];
    for Load {
        case,
        writers,
        takers,
        rounds,
    } in rows
    {
        let storage = prepared(case, 1, 2);
        let finished = Arc::new(AtomicUsize::new(0));
        // Every capture whose shard keys and documents disagree, as `(sharded namespaces,
        // collections held)` — none of which the one acquisition order admits.
        let inconsistent = Arc::new(std::sync::Mutex::new(Vec::<(usize, usize)>::new()));
        let mut threads = Vec::new();
        for writer in 0..writers {
            let storage = storage.clone();
            let finished = Arc::clone(&finished);
            threads.push(std::thread::spawn(move || {
                for round in 0..rounds {
                    shard(
                        &storage,
                        case,
                        &format!("{DATABASE}.w{writer}r{round}"),
                    );
                }
                finished.fetch_add(1, Ordering::SeqCst);
            }));
        }
        for _ in 0..takers {
            let storage = storage.clone();
            let finished = Arc::clone(&finished);
            let inconsistent = Arc::clone(&inconsistent);
            threads.push(std::thread::spawn(move || {
                for _ in 0..rounds {
                    let captured = storage.capture();
                    let held = collections_held(&captured.documents);
                    if captured.shard_keys.len() != held {
                        inconsistent
                            .lock()
                            .unwrap_or_else(::std::sync::PoisonError::into_inner)
                            .push((captured.shard_keys.len(), held));
                    }
                }
                finished.fetch_add(1, Ordering::SeqCst);
            }));
        }
        let all_finished = poll_until(|| finished.load(Ordering::SeqCst) == writers + takers);
        assert!(
            all_finished,
            "case {case}: expected all {} paths to complete, got {} of them — two of them are \
             waiting on the lock the other holds",
            writers + takers,
            finished.load(Ordering::SeqCst)
        );
        for thread in threads {
            thread
                .join()
                .unwrap_or_else(|_| panic!("case {case}: every path must complete"));
        }

        let seen = inconsistent
            .lock()
            .unwrap_or_else(::std::sync::PoisonError::into_inner)
            .clone();
        assert!(
            seen.is_empty(),
            "case {case}: every capture carries one instant of the cluster, so its sharded \
             namespaces are collections of the volume it captured, got (sharded, held) pairs \
             {seen:?}"
        );
        // And the cluster itself holds exactly what the sharding paths created, through the
        // same two locks. Each is read on its own: these locks are not reentrant, so nothing
        // takes one of them twice in one expression either.
        let expected = 1 + writers * rounds;
        let sharded = storage.lock_shard_keys().len();
        let held = collections_held(&storage.lock_documents());
        assert_eq!(
            sharded, expected,
            "case {case}: expected {expected} sharded collections after the concurrent run, got \
             {sharded}"
        );
        assert_eq!(
            held, expected,
            "case {case}: expected {expected} collections after the concurrent run, got {held}"
        );
    }
}
