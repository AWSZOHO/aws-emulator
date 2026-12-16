Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.e2e-cluster-snapshot-restore-data-persists elasticache.e2e-user-group-access-revocation-flow
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache.e2e-cluster-snapshot-restore-data-persists|_poll_until#22|Timeout|time.sleep(interval_s)
Issue-Key: elasticache.e2e-user-group-access-revocation-flow|_poll_until#28|Timeout|return last
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 7a22b5e4f7ed15881a9c14c4f6b81eed8c57401f

# Two multi-step ElastiCache lifecycle flows still reach no verdict: each of their sequential status waits costs a client a whole poll interval, so the walk outlives the suite's per-check ceiling

> _Split out of `issues/things-that-now-work/20261212T191622Z-elasticache-4-net-new-causes-node-readendpoint-address.md` (its cause 4 of 4), whose cause 1 (the node and role endpoints a placed replication group publishes) and cause 3 (StopMigration's refusal wording) are fixed. This report carries the two replay keys that do NOT pass, re-filed here so they are not recorded as working. A later fixer starts from here rather than from scratch, and the two hypotheses the original filing offered are already ruled out below._

## Operation
CreateCacheCluster / CreateSnapshot / DeleteCacheCluster / CreateCacheCluster(SnapshotName=…), and
CreateUser / CreateUserGroup / ModifyUserGroup with the cache data plane

## Description
ONE cause, over two checks. Both are cut at the 60 s per-check ceiling with not one of their own
assertions graded: `Check timed out after 60.0s`, reported with no frame of their own.

AWS: recorded behavior only. Against AWS both scenarios complete — a redis cache cluster is created
and reaches `available`, a value written over RESP to `CacheNodes[0].Endpoint` is captured by
`CreateSnapshot` which reaches `SnapshotStatus='available'`, the source cluster is deleted and stops
being described, `CreateCacheCluster(SnapshotName=…)` restores a new cluster that reaches
`available`, and a `GET` of the key through the restored cluster's endpoint returns the same value;
and in the second, a user in a user group attached to a replication group authenticates over Redis,
is refused `AUTH` once removed from the group, and authenticates again once added back. The
requirement is not any particular duration — it is that each status transition a client polls for is
reached and observable, so a client driving the documented sequence converges.

Emulator: the sequences DO converge, and every leg of them is already implemented and pinned by a
test in the owning crate (all paths below are under
`services/service-com-amazonaws-elasticache-amazonelasticachev9/`):

* a change the clock owes a record is materialised by the FIRST call that reads that record past its
  due instant — `tests/all/first_read_sees_the_settled_state.rs`,
  `tests/all/report_converges_without_a_poll_interval.rs`, and
  `tests/all/snapshot_restore_round_trip_convergence_bound.rs`, which drives exactly the recorded
  create -> write -> snapshot -> delete -> restore -> read flow and bounds EVERY stage of it at one
  read past its due instant, the restored `GET` included;
* the endpoint a cluster publishes accepts RESP from the moment the create answers, before the
  cluster reports `available` — `tests/all/published_cache_endpoint_is_dialable.rs`,
  `tests/all/single_node_cluster_usable_end_to_end.rs`;
* the RBAC flow of the second check — `AUTH` accepted, refused once the user is withdrawn from the
  group, accepted again once it is restored, all on the published primary endpoint —
  `tests/all/rbac_revocation_flow.rs`.

So both hypotheses the original filing offered ("the owed transitions are materialised late" and
"the advertised endpoint is not connectable at the moment the control plane reports available") are
false against this checkout.

What is left is the arithmetic of the walk, and it is the thing a fixer has to decide. Each check
polls FOUR sequential status transitions on 15-20 s intervals
(`_poll_until(..., timeout_s=900, interval_s=20)`), and this emulator holds a resource in its
transient phase for the span the project fixes for one (`crate::state::CLUSTER_TRANSITION`, 3 s, and
its siblings): the call that starts a stage answers `creating` / `deleting` / `creating` and the
first read a client makes straight after it therefore still sees that transient status, exactly as
the transient-window suites pin (`tests/all/transient_lifecycle_windows.rs`,
`tests/all/transient_phase_outlasts_the_next_call.rs`,
`tests/all/delete_inside_the_creating_window.rs`). Every stage then costs the CHECK a full poll
interval rather than the 3 s the emulator takes, so four stages come to roughly 80 s against the
60 s ceiling.

Closing it therefore needs one of these, and none of them is available to a service crate on its
own:

* a transient phase of zero length, i.e. reporting `available` for a resource the very same call
  reported as `creating` — which contradicts the rule those three suites pin and would take away the
  state errors a client acting straight after a create must still see;
* a span shorter than the 3 s the project fixes, which changes nothing: the cost is the check's poll
  interval, not the span;
* the two checks re-recorded with a ceiling that fits a four-stage walk polled at 15-20 s.

A fixer taking this on should state which of the three it is doing and why. What must NOT happen is
a status that jumps to its settled value to beat a clock: that is the "reads that write" / transient
window defect several open issues of this service already track.

## Evidence
Replay of suite simparity-behavioral-aws-v1:
[mismatch] elasticache.e2e-cluster-snapshot-restore-data-persists: 'Check timed out after 60.0s'.
  The scenario is: CreateCacheSubnetGroup; CreateCacheCluster(Engine='redis',
  CacheNodeType='cache.t3.micro', NumCacheNodes=1); _poll_until(CacheClusterStatus=='available',
  timeout_s=900, interval_s=20); SET <key> <value> over RESP from inside the VPC; CreateSnapshot;
  _poll_until(SnapshotStatus=='available'); DeleteCacheCluster; _poll_until(describe -> None);
  CreateCacheCluster(SnapshotName=<snap>); _poll_until available; GET <key> through the restored
  endpoint must return the written value.
[mismatch] elasticache.e2e-user-group-access-revocation-flow: 'Check timed out after 60.0s'. The
  scenario is: CreateUser/CreateUserGroup, attach to a replication group, AUTH over RESP, remove the
  user from the group (AUTH must then be refused), add it back (the identical AUTH must succeed).

Neither check grades any assertion of the behavior it measures; both are killed by the per-check
ceiling. No status, error code or message is involved — the flows produce no verdict at all.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the two check ids above; observe
   `Check timed out after 60.0s` for each, with no frame of the check's own.
2. Drive the same two sequences in process and observe that each one completes and that every stage
   settles for the FIRST read past its due instant: `cargo test -p
   service-com-amazonaws-elasticache-amazonelasticachev9 --test all
   snapshot_restore_round_trip_convergence_bound` and `… rbac_revocation_flow`.
3. TIME the walk as the checks drive it: a client that reads immediately after each create, delete
   and snapshot call sees the transient status (the span is deliberately non-zero), then waits its
   own poll interval — four stages at 15-20 s each.
4. Decide, and state, which of the three resolutions above the fix takes; then re-replay both check
   ids and confirm each grades its own assertions instead of timing out.
