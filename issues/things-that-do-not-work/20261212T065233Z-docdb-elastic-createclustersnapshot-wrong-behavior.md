Issue-Severity: HIGH
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 568c20b3459161a6427f359cc16123c33d4525ba

# ClusterStorage::capture takes the documents and shard-key locks in the reverse of the order the command layer declares, so a snapshot taken while a collection is being sharded deadlocks the whole service

_Filed: 2026-12-12T06:52:33Z_
_Operation: CreateClusterSnapshot | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `568c20b3459161a6427f359cc16123c33d4525ba`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`CreateClusterSnapshot` captures the cluster's data through `ClusterStorage::capture()`, which builds `CapturedData` from two mutex-guarded members in ONE struct expression: `documents: self.lock_documents().duplicate(), shard_keys: self.lock_shard_keys().clone()`. Both guards are temporaries of that single statement, so the DOCUMENTS guard is still held when `lock_shard_keys()` is acquired — the locks are taken documents -> shard_keys.

The data plane's command layer declares and uses the opposite order: its module header states the lock order as store -> shard keys -> documents and that "Nothing here takes them the other way round", and `shardCollection` holds exactly that nesting (`lock_shard_keys()` then `lock_documents()` in the same block).

Both are plain, non-reentrant `std::sync::Mutex` (`shard_keys: Arc<Mutex<sharding::ShardKeys>>`; `SharedVolume = Arc<Mutex<Volume>>`, taken through `lock_volume`). So the classic inversion is reachable: a `shardCollection` command holding `shard_keys` and waiting for `documents`, concurrently with a `CreateClusterSnapshot` holding `documents` and waiting for `shard_keys`, blocks both forever.

It is worse than one hung request: `capture()` is called with this service's control-plane store guard already held (`let mut guard = store.lock();` is taken at the top of the handler and is still alive when `plane.storage().capture()` runs), so the deadlocked handler never releases the service store lock and every subsequent request to any of the 19 operations of this service blocks on it. The fix is purely local to `capture()` — take one lock, release it, then take the other (as `ClusterStorage::holding` already does with two separate statements) — and changes no response and no existing test.

## Evidence

The inverted acquisition, services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state/cluster_data_plane.rs:187-192 (the documents guard is a temporary of the same statement, so it is still held while the shard-key lock is taken):
```
    pub fn capture(&self) -> SnapshotData {
        Arc::new(CapturedData {
            documents: self.lock_documents().duplicate(),
            shard_keys: self.lock_shard_keys().clone(),
        })
    }
```

The order the crate declares for itself, src/state/cluster_data_plane/commands.rs:31-32:
```
//! LOCK ORDER inside one command: the control-plane store first (the facts), then this
//! cluster's shard keys, then its documents. Nothing here takes them the other way round.
```
and the path that holds both in that order, src/state/cluster_data_plane/commands.rs:164-168:
```
        "shardCollection" => {
            let mut keys = socket.storage.lock_shard_keys();
            let mut volume = socket.storage.lock_documents();
            sharding::shard_collection(&mut volume, &mut keys, command, argument)
        }
```

Both are blocking, non-reentrant mutexes: src/state/cluster_data_plane.rs:105 `pub shard_keys: Arc<Mutex<sharding::ShardKeys>>` and services/service-com-amazonaws-docdb-amazonrdsv19/src/state/cluster_data_plane.rs:106 `pub type SharedVolume = Arc<Mutex<Volume>>`, locked at :119-121 `volume.lock().unwrap_or_else(PoisonError::into_inner)`.

The service store lock is held across the call, src/ops/create_cluster_snapshot.rs:164 `let mut guard = store.lock();` and :218-222:
```
        let data = guard
            .cluster_planes
            .get(&input.cluster_arn)
            .map(|plane| plane.storage().capture())
            .unwrap_or_default();
```

The sibling that does it safely (two separate statements, so neither guard outlives its own), src/state/cluster_data_plane.rs:155-162:
```
        if let Some(captured) = captured {
            *storage.lock_documents() = captured.documents.duplicate();
            *storage.lock_shard_keys() = captured.shard_keys.clone();
        }
```

Test coverage: no test in the crate exercises `capture()` concurrently with a data-plane command — `grep -n 'lock order|deadlock' ` over the crate matches only the commands.rs header, and the only other caller of `capture()` is the single-threaded unit test `jointly_held_snapshot_data_is_counted_once` in src/state.rs:2004-2016. So nothing pins the current order.

## Steps to Reproduce

1. Create an elastic cluster (`POST /cluster`) and read `cluster.clusterEndpoint` from the response.
2. Open a MongoDB session on that endpoint and authenticate as the cluster administrator.
3. From that session, send `shardCollection` repeatedly in a tight loop (each call takes the shard-key lock and then the documents lock inside one command).
4. Concurrently, from another client, call `CreateClusterSnapshot` on the same `clusterArn` repeatedly (each call takes the documents lock and then the shard-key lock inside `ClusterStorage::capture`).
5. Observe both the data-plane command and the snapshot request stop answering: the two threads each hold the lock the other waits for.
6. Send any further request to this service — `GetCluster`, `ListClusters`, `TagResource` — and observe it never answers either, because the deadlocked `CreateClusterSnapshot` handler still holds this service's store lock (`store.lock()` taken at create_cluster_snapshot.rs:164).
