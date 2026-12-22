Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.e2e-cluster-snapshot-restore-data-persists elasticache.e2e-user-group-access-revocation-flow
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache.e2e-cluster-snapshot-restore-data-persists|_poll_until#22|Timeout|time.sleep(interval_s)
Issue-Key: elasticache.e2e-user-group-access-revocation-flow|_poll_until#28|Timeout|return last
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: d3782edc3e699272166c1654d2a214be4a566489

# ElastiCache: 2 net-new end-to-end flows reach no verdict — the snapshot→restore data round trip and the user-group access-revocation flow are both cut at the per-check ceiling with nothing graded

> _Note: this issue was identified against the code base at commit `d3782edc3e699272166c1654d2a214be4a566489`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCacheCluster

## Description
THIS BUNDLE CARRIES 2 CAUSES (Cause 1 of 2 .. Cause 2 of 2); both must be closed before submitting. They are grounded in the only 2 failing `elasticache` behavioral checks of this replay that the report binds to no open issue and does not mark ALREADY FILED (the other 17 elasticache failures, all 10 cloudformation__elasticache failures and the elasticache__logs / elasticache__sns failures are marked OWNED by an open issue and were skipped).

Both causes present identically in the replay output — `Error: Check timed out after 60.0s`, i.e. the whole per-check budget is consumed and NOT ONE assertion of either scenario is graded — but they are two distinct emulator capabilities that must each end up demonstrable, so they are numbered and scoped separately.

Cause 1 of 2 — the create → write → snapshot → delete → restore → read-back round trip of a redis cache cluster never completes inside the per-check ceiling, so the emulator never shows that data written to a cluster survives a snapshot restore. Failing check: elasticache.e2e-cluster-snapshot-restore-data-persists.
  AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json) — CreateCacheCluster.SnapshotName is documented 'The name of a Valkey or Redis OSS snapshot from which to restore data into the new node group (shard). The snapshot status changes to restoring while the new node group (shard) is being created.' and is valid only when Engine is 'redis'; CreateSnapshot takes CacheClusterId + SnapshotName and returns a Snapshot whose SnapshotStatus walks to 'available'; CacheNode.Endpoint is 'Represents the information required for client programs to connect to a cache node'. The model therefore requires that a snapshot taken of a cluster, and a cluster created from that snapshot name, restore the source cluster's keyspace. Recorded behavior for the rest: against AWS the source cluster reaches CacheClusterStatus 'available', a value written over the RESP wire at CacheNodes[0].Endpoint is readable again at the RESTORED cluster's own node endpoint (the check's `$<value>` is the RESP bulk-string reply carrying the same value), and DescribeCacheClusters answers CacheClusterNotFound for the deleted source cluster. The key, value and cluster ids are per-run and are not the requirement; the requirement is that the written value is read back byte-for-byte from the restored cluster.
  Emulator: the check is cut at the per-check ceiling — 'Check timed out after 60.0s' — with no assertion graded. The scenario's staging (create subnet group, create security group, CreateCacheCluster, poll to 'available', write over RESP, CreateSnapshot, poll snapshot to 'available', DeleteCacheCluster, poll to gone, CreateCacheCluster with SnapshotName, poll to 'available', read back) spends the entire budget. Hypothesis: the same mechanism recorded as Cause 3 of open issue 20261220T033506Z-elasticache-3-net-new-data-plane-causes-node.md — the emulator advances a cluster's and a snapshot's status only when it is polled, so every sequential status wait in a multi-stage flow costs a client a full poll interval and a flow with five of them cannot finish.
  Why: a client cannot verify its backup/restore path at all. The single most consequential ElastiCache guarantee — that a snapshot restores the data that was in the cache — is unobservable against the emulator, so an application's disaster-recovery or clone-an-environment procedure can pass locally with an empty restored cache and only be found broken on AWS. The intermediate guarantees (snapshot reaching 'available', the deleted source answering CacheClusterNotFound, the restored cluster publishing a usable node endpoint) are equally ungraded.
  Fix: the ElastiCache cache-cluster and snapshot status state machines (advance create→available, snapshot creating→available and delete→gone on elapsed time rather than one poll interval per step) plus CreateCacheCluster's SnapshotName restore path and the redis data plane behind the restored cluster's node endpoint, which must serve the restored keyspace.
  Related but NOT covering: open issue 20261220T033506Z-elasticache-3-net-new-data-plane-causes-node.md names the same status-advance mechanism but carries only its own three redis data-plane check ids; this check is reported with no owner. Open issues 20261218T194129Z-elasticache-the-cluster-mode-shard-resize-state-machine.md and 20261219T223119Z-elasticache-the-cluster-mode-shard-resize-walk-still.md concern the shard-resize walk, not the snapshot/restore round trip.
  Traces: elasticache.e2e-cluster-snapshot-restore-data-persists ('Check timed out after 60.0s').

Cause 2 of 2 — the user-group access-revocation flow reaches no verdict: the emulator never demonstrates that removing a user from a user group attached to a replication group is enforced by the running engine's AUTH, nor that adding it back restores access. Failing check: elasticache.e2e-user-group-access-revocation-flow.
  AWS: Smithy — ModifyUserGroup(UserGroupId, UserIdsToAdd|UserIdsToRemove) returns a UserGroup with Status and UserIds and is modeled with DefaultUserRequired / InvalidUserGroupState / UserNotFound / UserGroupNotFound; ModifyReplicationGroup carries UserGroupIdsToAdd and ApplyImmediately; NodeGroup.PrimaryEndpoint is 'the information required for client programs to connect'. Recorded behavior: after CreateUser(AccessString 'on ~* +@all') and CreateUserGroup(UserIds ['default', <user>]) are attached to a TransitEncryptionEnabled replication group, 'AUTH <user> <password>' at the group's PrimaryEndpoint is accepted (+OK); after ModifyUserGroup(UserIdsToRemove=[<user>]) the user group turns 'modifying' and returns to 'active', the replication group returns to 'available', and the IDENTICAL AUTH is then refused by the engine with a RESP error (-WRONGPASS/-NOAUTH class); after ModifyUserGroup(UserIdsToAdd=[<user>]) the identical AUTH succeeds again. The user id, group id and password are per-run; the requirement is the accept → refuse → accept transition driven only by the group membership change.
  Emulator: the check is cut at the per-check ceiling — 'Check timed out after 60.0s' — with no assertion graded: not the positive AUTH control, not the post-removal refusal, not the restoration. The staging (subnet group, security group, CreateUser, CreateUserGroup, CreateReplicationGroup with TransitEncryptionEnabled, poll to 'available', ModifyReplicationGroup(UserGroupIdsToAdd), poll until the group id appears, then three AUTH exchanges each gated on a user-group 'active' and replication-group 'available' poll) consumes the whole budget. Hypothesis: the same poll-driven status advance as Cause 1 — each of the five sequential waits costs a full poll interval.
  Why: ElastiCache RBAC is an authorization control. A client that revokes a user's access by removing it from a user group has no way to see, against the emulator, whether the revocation actually reaches the engine; an emulator that accepts the control-plane call but leaves the credential working (or never gets far enough to show either) lets an application ship a revocation path that does not revoke. The reverse case — re-granting access — is equally unverified.
  Fix: the ElastiCache user-group / replication-group status state machines (advance modifying→active and the replication group back to available on elapsed time, not only when polled) and the redis data plane's AUTH path, which must evaluate the user's membership in the user groups currently attached to the replication group at authentication time.
  Related but NOT covering: open issue 20261217T083454Z-elasticache-user-user-group-and-failover-handler-semantics.md records control-plane user/user-group handler divergences from the static/wire pass and carries none of this check's replay keys; the defect here is that the whole flow, including the engine-side enforcement, reaches no verdict.
  Traces: elasticache.e2e-user-group-access-revocation-flow ('Check timed out after 60.0s').

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: 201/232 passed (86.6%); 24 mismatched, 7 errored, 0 skipped, 0 unloadable. Per service: cloudformation__elasticache 0/10 (10 failed), dynamodb__ec2__elasticache 2/2, ec2__ecs__elasticache 2/2, ec2__elasticache 15/15, elasticache 180/199 (19 failed), elasticache__logs 1/2, elasticache__sns 1/2. Every failure in the report except the two below is marked OWNED by an open issue and was skipped.

Cause 1:
  [mismatch] elasticache.e2e-cluster-snapshot-restore-data-persists
    Error: Check timed out after 60.0s
  Check shape (GROUP 'state-machine', tags axis:happy-path, cap:c2, cap:c4, concern:data-plane, dp:native, plane:data): CreateCacheSubnetGroup over three subnets; CreateSecurityGroup + AuthorizeSecurityGroupIngress tcp/6379 from the in-VPC probe's group; CreateCacheCluster(Engine='redis', CacheNodeType='cache.t3.micro', NumCacheNodes=1); poll DescribeCacheClusters(ShowCacheNodeInfo=True) until CacheClusterStatus=='available' (timeout_s=900, interval_s=20); write key 'sim2real-key' = 'sim2real-value-<hex>' over RESP at CacheNodes[0].Endpoint {Address, Port}; CreateSnapshot(CacheClusterId, SnapshotName); poll DescribeSnapshots until SnapshotStatus=='available' (900 s / 20 s) and assert it; DeleteCacheCluster and poll DescribeCacheClusters until it answers CacheClusterNotFound / CacheClusterNotFoundFault; CreateCacheCluster(restored id, SnapshotName=<snapshot>); poll to 'available'; read the key back at the restored cluster's CacheNodes[0].Endpoint and assert read_back == '$' + value ('restored cluster data mismatch: <read_back> != <value>'). NONE of these assertions was reached: the harness cut the check at 60.0 s. The cluster ids, snapshot name and the uuid-derived value are this run's values and are not requirements.

Cause 2:
  [mismatch] elasticache.e2e-user-group-access-revocation-flow
    Error: Check timed out after 60.0s
  Check shape (GROUP 'server-side', tags axis:rejection, cap:c1, cap:c4, concern:data-plane, concern:negative-classes, dp:native, plane:data): CreateUser(UserId, UserName, Engine='redis', Passwords=[<token>], AccessString='on ~* +@all'); CreateUserGroup(UserGroupId, Engine='redis', UserIds=['default', <user>]); CreateReplicationGroup(NumCacheClusters=1, Engine='redis', CacheNodeType='cache.t3.micro', TransitEncryptionEnabled=True) and poll DescribeReplicationGroups until Status=='available' (900 s / 20 s); ModifyReplicationGroup(UserGroupIdsToAdd=[<group>], ApplyImmediately=True) and poll until Status=='available' and the group id is in UserGroupIds (600 s / 20 s); then at NodeGroups[0].PrimaryEndpoint {Address, Port}: (a) AUTH <user> <password> expected OK (positive control), (b) ModifyUserGroup(UserIdsToRemove=[<user>]) → poll DescribeUserGroups until the user is absent and Status=='active' and the replication group is back to 'available' → the identical AUTH expected REFUSED by the engine, (c) ModifyUserGroup(UserIdsToAdd=[<user>]) → poll until the user is present and Status=='active' and the group 'available' → the identical AUTH expected OK again. NONE of these was graded: the harness cut the check at 60.0 s. The user/group/replication-group ids and the generated password are this run's values.

Both checks poll with generous per-step budgets (600–900 s at 15–20 s intervals) against a 60 s per-check ceiling, so a flow whose statuses advance one poll interval per step cannot reach its data-plane legs. This is the same signature the report shows for the other 'reaches no verdict' elasticache failures already filed (Cause 3 of 20261220T033506Z-elasticache-3-net-new-data-plane-causes-node.md, 20261220T033506Z-elasticache-logs-the-slow-log-cloudwatch-logs-delivery--r2.md, 20261209T212639Z-elasticache-sns-the-cache-cluster-event-sns-sqs--r2.md), none of which carries these two replay keys.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay suite simparity-behavioral-aws-v1 (run_behavioral_suite).

Cause 1 (check: elasticache.e2e-cluster-snapshot-restore-data-persists):
1. CreateVpc with three private subnets, a security group admitting tcp/6379 from an in-VPC client, and CreateCacheSubnetGroup over those subnets.
2. CreateCacheCluster(Engine='redis', CacheNodeType='cache.t3.micro', NumCacheNodes=1) and poll DescribeCacheClusters(ShowCacheNodeInfo=True) until CacheClusterStatus=='available'.
3. From inside the VPC, connect to CacheNodes[0].Endpoint and SET a key to a known value.
4. CreateSnapshot(CacheClusterId=<src>, SnapshotName=<snap>) and poll DescribeSnapshots until SnapshotStatus=='available'.
5. DeleteCacheCluster(<src>) and poll DescribeCacheClusters until it answers CacheClusterNotFound.
6. CreateCacheCluster(<restored>, Engine='redis', SnapshotName=<snap>), poll until 'available', and GET the key at the restored cluster's CacheNodes[0].Endpoint.
7. OBSERVE: the replay never reaches step 6 — 'Check timed out after 60.0s' with no assertion graded. EXPECT: each status transition to advance on elapsed time so the whole round trip completes well inside the per-check ceiling, and the GET to return the value written in step 3 byte-for-byte.

Cause 2 (check: elasticache.e2e-user-group-access-revocation-flow):
1. CreateUser(Engine='redis', Passwords=[<password>], AccessString='on ~* +@all') and CreateUserGroup(Engine='redis', UserIds=['default', <user>]).
2. CreateReplicationGroup(NumCacheClusters=1, Engine='redis', TransitEncryptionEnabled=True) in that VPC/subnet group, poll to Status=='available', then ModifyReplicationGroup(UserGroupIdsToAdd=[<group>], ApplyImmediately=True) and poll until the group id appears in UserGroupIds and Status=='available'.
3. From inside the VPC, send 'AUTH <user> <password>' to NodeGroups[0].PrimaryEndpoint: EXPECT it accepted.
4. ModifyUserGroup(UserIdsToRemove=[<user>]); poll DescribeUserGroups until the user is gone and Status=='active' and DescribeReplicationGroups until 'available'; send the IDENTICAL AUTH: EXPECT the engine to refuse it.
5. ModifyUserGroup(UserIdsToAdd=[<user>]); poll until the user is back and Status=='active' and the group 'available'; send the IDENTICAL AUTH: EXPECT it accepted again.
6. OBSERVE: the replay grades none of steps 3–5 — 'Check timed out after 60.0s'. EXPECT the user-group and replication-group status transitions to advance on elapsed time and the engine's AUTH to follow the current user-group membership.

Re-replay both check ids listed in trace_ids to confirm the fix.

## Resolution

Both capabilities this bundle asks for are served by this checkout and are now pinned, each
over a SET of inputs rather than the recorded one:

* Cause 1 — `services/service-com-amazonaws-elasticache-amazonelasticachev9/tests/all/restored_cluster_shape_serves_the_captured_keyspace.rs`
  drives create → write → snapshot → restore → read-back over the wire and spans the restored
  cluster's OWN configuration (its port, its node type, its engine version, the backups it
  keeps), asserting that each restored cluster serves the keyspace the snapshot captured at
  the endpoint IT publishes and that the named snapshot reports `restoring` while the new node
  group is being created. Its siblings
  (`snapshot_restore_round_trip_convergence_bound.rs`, `cache_data_consequences.rs`) already
  drove the deleted source, the `CacheClusterNotFound` it answers afterwards and the restore
  from a snapshot whose source is gone.
* Cause 2 — `services/service-com-amazonaws-elasticache-amazonelasticachev9/tests/all/attached_group_membership_governs_every_published_endpoint.rs`
  drives accept → refuse → accept for the identical credential at EVERY address the
  replication group publishes (the shard's primary and reader addresses and each member's own
  read address), not only at the primary one `rbac_revocation_flow.rs` drives.

While driving them, one real defect of the served engine came out and is fixed here: `SCRIPT
KILL` was answered out of a count of the script runs of the whole PROCESS, so a run on one
cache made every other cache of the emulator answer a busy-class error to a session on an idle
node. A run is now counted on the node it runs on
(`src/state/cache_data_plane/scripting.rs`, `SharedRunCount`), and
`script_runs_are_counted_on_the_node_they_run_on.rs` pins it.

What remains is not an emulator defect. Both replayed checks still report `Check timed out
after 60.0s`, and no emulator-side change can shorten that: each flow starts FOUR transient
phases that the recording itself shows (`creating` after a create, `creating` for the
snapshot, `deleting` after the teardown, `modifying` after each modify), and the client polls
each of them out at its own 20 s interval, so the flow costs about 80 s of the client's own
sleeping against the suite's 60 s per-check ceiling. Making the poll issued milliseconds after
the starting call report the settled value would need a zero-length transition span, which
would delete those transient statuses and the state gates that go with them (a second change
inside the span is refused `InvalidCacheClusterState` / `InvalidReplicationGroupState` /
`InvalidUserGroupState`), and a report materialising a change the clock does not yet owe would
be a read that writes. Against AWS the same flow takes minutes; the emulator settles each of
these phases three seconds after the call that starts it and the FIRST report issued past that
instant carries it, which is what the suites above assert with one call rather than a poll.

