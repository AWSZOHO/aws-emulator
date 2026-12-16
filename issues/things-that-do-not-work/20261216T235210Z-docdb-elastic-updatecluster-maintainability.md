Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 689b336570c688e311ede05a6772d3f2d0fe0a33

# Resolve the addressed record once instead of building the same not-found refusal twice per handler

_Filed: 2026-12-16T23:52:10Z_
_Operation: UpdateCluster | Class: maintainability_

> _Note: this issue was identified against the code base at commit `689b336570c688e311ede05a6772d3f2d0fe0a33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Four handlers of this crate build the SAME "the resource this request addresses is absent" refusal twice, in two places in one handler body, while the store lock is held across both. The first copy is an existence pre-check (`contains_key`) whose only purpose is to order the not-found refusal ahead of the member value-domain checks; the second copy is the `else` arm of the `get_mut`/`get` that actually takes the record, a few lines later under the SAME guard — so the second copy can never fire, yet it restates the whole refusal (error variant, `state::not_found`, `ResourceKind`, the ARN member) by hand. Two hand-written copies of one refusal rule in one function can drift: a change to the resource kind, the error variant or the constructor in the reachable copy leaves the unreachable copy stating something else, and no test can catch it because that arm is dead while the lock is held.

The same shape appears in `UpdateCluster` (cluster), `CreateClusterSnapshot` (cluster), `CopyClusterSnapshot` (snapshot) and `RestoreClusterFromSnapshot` (snapshot, where the pre-check at the top takes a lock of its own and the helper `inherited_from_snapshot` repeats the refusal). The fix is to resolve the record ONCE — let the single lookup that takes the record be the one site that words the refusal, keeping the "resource first, member domains second" order it already has — which leaves every response byte and every existing test unchanged.

## Evidence

Both copies of the same refusal in ONE handler, under ONE guard:

`src/ops/update_cluster.rs:202-208` (the guard is taken here and is held to line 358):
```
        let mut guard = store.lock();
        if !guard.clusters.contains_key(&input.cluster_arn) {
            return Err(UpdateClusterErrorModeled::ResourceNotFoundException(
                state::not_found(state::ResourceKind::Cluster, &input.cluster_arn),
            )
            .into());
        }
```

`src/ops/update_cluster.rs:263-268` — same guard still held, so this arm is unreachable, and it words the identical refusal again:
```
        let Some(record) = guard.clusters.get_mut(&input.cluster_arn) else {
            return Err(UpdateClusterErrorModeled::ResourceNotFoundException(
                state::not_found(state::ResourceKind::Cluster, &input.cluster_arn),
            )
            .into());
        };
```

The same duplication in the siblings:
- `src/ops/create_cluster_snapshot.rs:169-174` (`if !guard.clusters.contains_key(&input.cluster_arn) { ... state::not_found(state::ResourceKind::Cluster, &input.cluster_arn) ... }`) and `src/ops/create_cluster_snapshot.rs:186-191` (`let Some(cluster) = guard.clusters.get_mut(&input.cluster_arn) else { ... state::not_found(state::ResourceKind::Cluster, &input.cluster_arn) ... }`), with `let mut guard = store.lock();` at line 164 held across both.
- `src/ops/copy_cluster_snapshot.rs:185-190` and `src/ops/copy_cluster_snapshot.rs:207-212`, both `state::not_found(state::ResourceKind::ClusterSnapshot, &input.snapshot_arn)`, with `let mut guard = store.lock();` at line 180.
- `src/ops/restore_cluster_from_snapshot.rs:181-188` (`if !store.lock().snapshots.contains_key(&input.snapshot_arn) { ... }`) and the helper it already owns, `src/ops/restore_cluster_from_snapshot.rs:401-411` in `inherited_from_snapshot`, which words the same snapshot not-found and whose own doc says it is "Asked in BOTH of this handler's critical sections ... One reader for both, so the two cannot disagree" (`src/ops/restore_cluster_from_snapshot.rs:392-396`) — the pre-check at 181 is a third copy outside that one reader.

Existing tests that pin these responses and must stay green unchanged: `tests/all/not_found_wording.rs` (rows for `UpdateCluster` at line 236, the snapshot copy at line 307 and the restore at line 317), `tests/all/error_resource_identity.rs`, `tests/all/missing_resource_precedes_member_value_domains.rs` ("the resource a request is ABOUT is resolved against state first", line 6), and `tests/all/restore_snapshot_delete_race.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/update_cluster.rs` and read lines 202-268: one `store.lock()` guard, two hand-written `UpdateClusterErrorModeled::ResourceNotFoundException(state::not_found(state::ResourceKind::Cluster, &input.cluster_arn))` sites.
2. Confirm the guard taken at line 202 is not dropped before line 358 (`drop(guard);`), so `guard.clusters.get_mut(&input.cluster_arn)` at line 263 cannot be `None` after `contains_key` succeeded at line 203 — the second refusal is dead code restating the first.
3. Repeat for `create_cluster_snapshot.rs` (lines 164/169/186), `copy_cluster_snapshot.rs` (lines 180/185/207) and `restore_cluster_from_snapshot.rs` (lines 181 and 401).
4. Resolve the record once per handler (let the lookup that takes the record word the refusal), then re-run `cargo test -p service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda` — `not_found_wording`, `error_resource_identity`, `missing_resource_precedes_member_value_domains` and `restore_snapshot_delete_race` must pass unchanged.
