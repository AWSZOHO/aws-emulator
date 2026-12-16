Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.replication-group-node-and-reader-endpoints-resolve-to-node-addresses elasticache.replication-group-primary-endpoint-follows-the-promoted-replica elasticache.deleted-replication-group-endpoints-stop-resolving-rejected elasticache.elasticache-revoked-security-group-ingress-blocked-from-cache-data-plane elasticache.stop-migration-on-idle-serverless-cache-rejected elasticache.e2e-cluster-snapshot-restore-data-persists elasticache.e2e-user-group-access-revocation-flow
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache.replication-group-node-and-reader-endpoints-resolve-to-node-addresses|_only_address#8|AssertionError|assert res["rcode"] == 0, f"{what} {name} answered rcode {res['rcode']!r}, expected 0"
Issue-Key: elasticache.replication-group-primary-endpoint-follows-the-promoted-replica|_only_address#8|AssertionError|assert res["rcode"] == 0, f"{what} {name} answered rcode {res['rcode']!r}, expected 0"
Issue-Key: elasticache.deleted-replication-group-endpoints-stop-resolving-rejected|_only_address#6|AssertionError|assert res["rcode"] == 0, f"{what} {name} answered rcode {res['rcode']!r}, expected 0"
Issue-Key: elasticache.elasticache-revoked-security-group-ingress-blocked-from-cache-data-plane|run#43|AssertionError|assert dropped.get("stage") == "connect", (
Issue-Key: elasticache.stop-migration-on-idle-serverless-cache-rejected|run#11|AssertionError|assert refused == (
Issue-Key: elasticache.e2e-cluster-snapshot-restore-data-persists|_poll_until#22|Timeout|time.sleep(interval_s)
Issue-Key: elasticache.e2e-user-group-access-revocation-flow|_poll_until#28|Timeout|return last
Issue-Finder-Service: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Trace-Services: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Commit: 7a22b5e4f7ed15881a9c14c4f6b81eed8c57401f

# ElastiCache: 4 net-new causes — node ReadEndpoint.Address is a bare loopback IP literal the VPC resolver answers rcode 2 for, a revoked security-group rule is enforced by resetting an established connection, StopMigration's not-under-migration message is the model's doc sentence, and the snapshot-restore and user-group revocation flows reach no verdict

> _Note: this issue was identified against the code base at commit `7a22b5e4f7ed15881a9c14c4f6b81eed8c57401f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolved for cause 1 of 4 (the node and role endpoints a replication group placed in a VPC publishes, three checks) and cause 3 of 4 (StopMigration's refusal wording). Causes 2 and 4 are NOT fixed and are re-filed with their own replay keys and trace ids, so they are not recorded as working:_
> * _`issues/things-that-do-not-work/20261212T191622Z-elasticache-a-revoked-ingress-rule-is-enforced-after-the-connection-is-established.md` (cause 2 of 4), blocked on the core: `vendor/server/src/listeners.rs` hands a handler an already-accepted connection and exposes no pre-establishment admission hook._
> * _`issues/things-that-do-not-work/20261212T191622Z-elasticache-two-lifecycle-flows-reach-no-verdict-inside-the-per-check-ceiling.md` (cause 4 of 4), where the behaviour the cause asks for is implemented and pinned and what remains is the walk's four poll intervals against the 60 s per-check ceiling._

## Operation
DescribeReplicationGroups

## Description
FOUR net-new root causes, grounded in the seven failing `elasticache` behavioral checks of this replay that the report binds to no open issue and does not mark ALREADY FILED. THIS BUNDLE CARRIES 4 CAUSES (Cause 1 of 4 .. Cause 4 of 4); all four must be closed before submitting.

Replay context: 190/220 passed (86.4%); 24 mismatched, 6 errored, 0 skipped, 0 unloadable. Of the 30 failures, 22 are marked OWNED by an open issue and 1 is marked ALREADY FILED (the PrepareMigration scaffold stub, services/service-com-amazonaws-elasticache-amazonelasticachev9/src/ops/prepare_migration.rs); the seven below are the only survivors, all listed under the report heading `### elasticache`.

Adjacent OPEN issue that describes the same four causes but which the report does NOT bind to any of these seven check ids (so it carries none of their replay keys and does not cover them): 20261212T172107Z-elasticache-4-net-new-causes-node-readendpoints-are.md. This filing restates them with the current replay's evidence and the check ids in `trace_ids`; a fixer closing both should treat them as one body of work. No call is REFUSED in causes 1, 2 or 4, so none of them is a REOPENS-of-a-refusal case.

=== Cause 1 of 4 — every NodeGroupMembers[].ReadEndpoint.Address of a cluster-mode-disabled replication group is published as a bare IPv4 loopback LITERAL instead of a DNS hostname, and the published value does not resolve from inside the group's own VPC: the VPC resolver answers rcode 2 (SERVFAIL).
Failing checks: elasticache.replication-group-node-and-reader-endpoints-resolve-to-node-addresses, elasticache.replication-group-primary-endpoint-follows-the-promoted-replica, elasticache.deleted-replication-group-endpoints-stop-resolving-rejected.

AWS: Smithy (services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json): member `Endpoint$Address` is documented as 'The DNS hostname of the cache node.'; `NodeGroupMember$ReadEndpoint` is 'The information required for client programs to connect to a node for read operations'; `NodeGroupMember$CurrentRole`/`PreferredAvailabilityZone` name the node's role and zone. The model therefore states the published Address IS a DNS hostname. Recorded behavior for the rest: once DescribeReplicationGroups reports Status='available' with one NodeGroup whose members each carry CurrentRole, PreferredAvailabilityZone and a ReadEndpoint, an A query for each member's ReadEndpoint.Address, sent from inside that VPC to the VPC resolver, is answered rcode 0 with exactly ONE A record; that address lies inside the CIDR of the subnet of the member's PreferredAvailabilityZone, the members' addresses are distinct, the NodeGroup ReaderEndpoint answers only node addresses of the group, and after DeleteReplicationGroup the primary and node names answer NXDOMAIN (rcode 3) with no addresses. The requirement is the SHAPE of that answer — a hostname the serving environment's own resolver answers, one A record per node, in that node's zone subnet, distinct per node — never a particular hostname or address, which are per-environment.

Emulator: the host read straight out of the response is an IP literal, and the A query for it is answered rcode 2. Replay detail, identical in all three checks through the shared `_only_address` helper (`assert res["rcode"] == 0, f"{what} {name} answered rcode {res['rcode']!r}, expected 0"`): 'AssertionError: node endpoint 127.0.177.213 answered rcode 2, expected 0' and 'node endpoint 127.0.130.255 answered rcode 2, expected 0'. Because the value is a loopback literal it also lies outside every subnet CIDR of the group's VPC, so the downstream requirements (one address in the node's zone subnet, reader endpoint answering only node addresses, the primary endpoint following a promoted replica) cannot hold either, and the deleted-group check never reaches its real assertion (that the names STOP resolving with NXDOMAIN) because they never resolved. These are 200 bodies: no status or error code is involved.

Why: a client that provisions a replication group and reads NodeGroupMembers[].ReadEndpoint.Address to open a read connection to one specific node — the only documented way to address a single replica — is handed a name its resolver refuses to answer, and if it uses the literal verbatim it is pointed at its own loopback rather than the cache node. Reader-endpoint read spreading, per-node read routing, failover verification and teardown verification are all impossible against the emulator.

Fix: the elasticache crate's replication-group endpoint synthesis — the NodeGroup/NodeGroupMember projection in the service's state plus whatever registers cache names with the emulator's VPC resolver. It must publish a per-node DNS hostname the emulator's own resolver answers with exactly one A record for that node's in-subnet address, and must stop answering for it once the group is deleted.

Traces: elasticache.replication-group-node-and-reader-endpoints-resolve-to-node-addresses (check file line 421 -> helper line 208; suite report line 8904), elasticache.replication-group-primary-endpoint-follows-the-promoted-replica (line 425 -> 208; report line 9367), elasticache.deleted-replication-group-endpoints-stop-resolving-rejected (line 416 -> 208; report line 3181). Code to look at: services/service-com-amazonaws-elasticache-amazonelasticachev9/src/state/cache_data_plane.rs (per-node address minting) and src/ops/describe_replication_groups.rs (the projection that fills ReadEndpoint/PrimaryEndpoint/ReaderEndpoint). Adjacent OPEN issues that do NOT carry these check ids: 20261211T114129Z-elasticache-describereplicationgroups-publishes-node-endpoints-on-an-unserved.md (a wire finding about `*.cache.localhost` hosts) and 20261130T013826Z-elasticache-cluster-mode-replication-group-is-one-backend.md (cluster-mode shards sharing one backend).

=== Cause 2 of 4 — after the only security-group rule admitting tcp/6379 to a cache cluster is revoked, the cache endpoint still ACCEPTS the TCP connection and then resets it, instead of the connection attempt failing before it is established.
Failing check: elasticache.elasticache-revoked-security-group-ingress-blocked-from-cache-data-plane.

AWS: recorded behavior only (no Smithy shape governs packet filtering). RevokeSecurityGroupIngress answers Return=true with no UnknownIpPermissions, DescribeSecurityGroups no longer reports the permission, and from then on a TCP connection attempt from a source the withdrawn rule used to admit never completes: the SYN is dropped at the network layer, so the client fails in connect() and NO byte is ever exchanged. The recorded follow-on legs are that nothing the blocked attempt tried to write exists (GET answers the null bulk `$-1`, EXISTS answers 0) and that re-authorizing the rule restores both connectivity and the pre-revoke keyspace.

Emulator: the attempt does fail, but at the wrong layer. Replay detail: 'AssertionError: [runner-outside-vpc] the blocked attempt failed at stage \'io\', expected \'connect\'. ... Full probe result: {\'ok\': False, \'stage\': \'io\', \'errno\': 104, \'error\': \'ConnectionResetError: [Errno 104] Connection reset by peer\', \'src_ip\': \'127.0.0.1\', \'tls_mode\': None, \'replies\': [], \'stopped_at\': 0}'. The handshake completes on the cache endpoint and the peer then resets the established connection with zero replies — the signature of an application-level kill, not of a withdrawn ingress rule. Everything before this leg passes (the authorized RESP traffic, the revoke returning Return=true, the permission gone from DescribeSecurityGroups).

Why: a client cannot distinguish a security-group misconfiguration from an engine crash or a mid-flight failover. Runbooks and code keyed on the AWS signal (connect timeouts => check the security group; resets => check the node/engine) diagnose the wrong fault, and retry logic that treats ECONNRESET as a transient server-side blip retries forever against a network that will never admit it.

Fix: the elasticache data-plane listener and the emulator's security-group enforcement path for it — the decision must be taken BEFORE the connection is established (drop or refuse the connect) for a source no ingress rule admits, instead of accepting and then resetting.

Traces: elasticache.elasticache-revoked-security-group-ingress-blocked-from-cache-data-plane (check file line 1647; suite report line 6205). Code to look at: services/service-com-amazonaws-elasticache-amazonelasticachev9/src/state/cache_data_plane.rs (the listener/accept path). The errno and the 127.0.0.1 source are environment values; the requirement is the LAYER at which the refusal happens.

=== Cause 3 of 4 — StopMigration on an available serverless cache that no migration targets is refused with the right status and code but with the MODEL's doc sentence as the message instead of AWS's message text.
Failing check: elasticache.stop-migration-on-idle-serverless-cache-rejected.

AWS: Smithy: StopMigration input {ServerlessCacheName required}, errors InvalidParameterValueException (400), InvalidServerlessCacheStateFault (400), ServerlessCacheNotFoundFault (404), ServerlessCacheNotUnderMigrationFault (client, httpError 400, awsQueryError code `ServerlessCacheNotUnderMigrationFault`). Recorded behavior for the message of that error class: HTTP 400, code `ServerlessCacheNotUnderMigrationFault`, message exactly `Serverless cache not under migration.` — that sentence is entirely FIXED text, with no value from the request or the store in it. (For contrast, the check's later leg wants, on a deleted cache, code `ServerlessCacheNotFoundFault` with `Serverless cache with name <name> not found.`, where `Serverless cache with name ` and ` not found.` are fixed text and `<name>` is the ServerlessCacheName as the request spelled it; the emulator already words that one correctly but the check never reaches it.)

Emulator: refused 400 with the correct code `ServerlessCacheNotUnderMigrationFault` but the message `The serverless cache is not currently under migration.` — the Smithy error shape's DOC sentence, not AWS's message. Replay detail: 'AssertionError: StopMigration on an idle cache answered (\'ServerlessCacheNotUnderMigrationFault\', \'The serverless cache is not currently under migration.\')'. The message comes from the constant `crate::state::SERVERLESS_NOT_UNDER_MIGRATION_MESSAGE`, which the handler's own comment describes as 'worded as the model states that error class' — that is the defect: the model's documentation of an error class is not the message AWS returns for it.

Why: callers and tests that match on the message text of a documented refusal (log scrapers, error-classification tables, client test assertions, anything surfacing the message to an operator) see text no AWS account ever produces, and the rest of the check's flow — the cache staying available and modifiable after a refused stop, and the not-found refusal after deletion — is never exercised.

Fix: StopMigration's refusal path and the shared message constant it uses — services/service-com-amazonaws-elasticache-amazonelasticachev9/src/ops/stop_migration.rs lines 195-206 (the ServerlessCacheNotUnderMigrationFault branch) and the `SERVERLESS_NOT_UNDER_MIGRATION_MESSAGE` constant in src/state.rs; every other user of that constant must carry AWS's wording too.

Traces: elasticache.stop-migration-on-idle-serverless-cache-rejected (check file line 109; suite report line 9996). Adjacent OPEN issues that do NOT carry this check id: 20261210T002839Z-elasticache-error-messages-diverge-from-aws-wording-on.md and 20261209T195053Z-elasticache-7-net-new-causes-name-engine-validation.md (other operations' refusal messages).

=== Cause 4 of 4 — two multi-step ElastiCache lifecycle scenarios reach no verdict at all: both are cut at the 60 s per-check ceiling with not one of their own assertions graded.
Failing checks: elasticache.e2e-cluster-snapshot-restore-data-persists, elasticache.e2e-user-group-access-revocation-flow.

AWS: recorded behavior only. Against AWS both scenarios complete: a redis cache cluster is created and reaches `available`, a value written over RESP to CacheNodes[0].Endpoint is captured by CreateSnapshot which reaches SnapshotStatus='available', the source cluster is deleted and stops being described, CreateCacheCluster(SnapshotName=...) restores a new cluster that reaches `available`, and a GET of the key through the restored cluster's endpoint returns the same value; and in the second, a user in a user group attached to a replication group authenticates over Redis, is refused AUTH once removed from the group, and authenticates again once added back. The requirement is not any particular duration — it is that each status transition a client polls for is reached and observable, so a client driving the documented sequence converges.

Emulator: both checks report, with no frame of their own, 'Check timed out after 60.0s'; neither grades a single assertion of the behavior it exists to measure (no snapshot comparison, no restored-value read, no AUTH refusal). Both scenarios are sequential status waits polled on 15-20 s intervals (`_poll_until(..., timeout_s=900, interval_s=20)` in the snapshot check) plus in-VPC data-plane legs, so each transition the emulator does not have ready for the client's FIRST read costs a full poll interval. Hypothesis (neither the model nor the recording states it): the owed transitions are materialised late (settled only on a later read or after a wall-clock span) or the advertised endpoint is not connectable at the moment the control plane reports `available`, so the walk never gets past its first few waits.

Why: every snapshot/restore and every RBAC revocation workflow is ungradable against the emulator — a client that follows AWS's documented create -> write -> snapshot -> delete -> restore -> read sequence, or attach -> revoke -> re-auth sequence, never converges inside a bounded run, and a CI suite built on these flows hangs rather than failing with a diagnosis.

Fix: the elasticache crate's cache-cluster / snapshot / user-group state transitions and the data-plane bring-up they gate — a transition that has fallen due must be visible to the FIRST read that follows it, and an `available` cluster's advertised endpoint must already accept RESP, so the whole sequence settles well inside a bounded replay.

Traces: elasticache.e2e-cluster-snapshot-restore-data-persists (suite report line 3644, detail 'Check timed out after 60.0s'), elasticache.e2e-user-group-access-revocation-flow (suite report line 4158, same detail).

## Evidence
Replay of suite simparity-behavioral-aws-v1 against this checkout: Total 190/220 passed (86.4%); Mismatched 24 | Errored 6 | Skipped 0 | Unloadable 0.
Per-service pass rates from the report: cloudformation__elasticache 0/10 (0%), dynamodb__ec2__elasticache 2/2 ✓, ec2__ecs__elasticache 1/2, ec2__elasticache 15/15 ✓, elasticache 170/187 (91%, 17 failed), elasticache__logs 1/2, elasticache__sns 1/2.
22 of the 30 failures are marked OWNED by an open issue and 1 is marked ALREADY FILED (PrepareMigration scaffold stub); the seven below are the only survivors and all sit under `### elasticache`.

--- Cause 1 of 4 (three checks; identical assertion in the shared `_only_address` helper, which asserts rcode 0 for the host taken verbatim from NodeGroupMembers[].ReadEndpoint.Address) ---
[mismatch] elasticache.replication-group-node-and-reader-endpoints-resolve-to-node-addresses:
  File "check_elasticache_replication_group_node_and_reader_endpoints_resolve_to_node_addresses.py", line 421, in run
    addr = _only_address(res, m["host"], "node endpoint")
  File "...", line 208, in _only_address
    assert res["rcode"] == 0, f"{what} {name} answered rcode {res['rcode']!r}, expected 0"
  AssertionError: node endpoint 127.0.177.213 answered rcode 2, expected 0
[mismatch] elasticache.replication-group-primary-endpoint-follows-the-promoted-replica:
  line 425 -> 208, same assertion on a node ReadEndpoint host.
[mismatch] elasticache.deleted-replication-group-endpoints-stop-resolving-rejected:
  line 416 -> 208: AssertionError: node endpoint 127.0.130.255 answered rcode 2, expected 0
Stage reached before the failure in all three (passing): a VPC with private subnets in distinct AZs, CreateCacheSubnetGroup over them, CreateReplicationGroup (redis, 1-3 cache clusters, automatic failover where applicable) reaching Status='available' with every NodeGroupMember carrying CurrentRole, PreferredAvailabilityZone and a ReadEndpoint; then one A query per member host, relayed from a VPC-attached Lambda to the VPC resolver over TCP/53.
Expected: rcode 0 with exactly one A record, inside the CIDR of that member's AZ subnet, distinct per member, for a DNS hostname (`Endpoint$Address` = 'The DNS hostname of the cache node.' per smithy_query on services/service-com-amazonaws-elasticache-amazonelasticachev9/smithy-model/com-amazonaws-elasticache-amazonelasticachev9.json). Observed: the response value is an IPv4 loopback literal and the resolver answers rcode 2 for it. The literals 127.0.177.213 / 127.0.130.255 and the generated group ids are per-run values and are NOT the requirement.

--- Cause 2 of 4 (one check) ---
[mismatch] elasticache.elasticache-revoked-security-group-ingress-blocked-from-cache-data-plane:
  File "run.py", line 461, in <lambda> -> check file line 1647, in run
    assert dropped.get("stage") == "connect", (
  AssertionError: [runner-outside-vpc] the blocked attempt failed at stage 'io', expected 'connect'. A withdrawn security-group rule drops the packet, so the TCP connection must be what fails: 'resolve' would mean the endpoint's DNS name stopped resolving and 'io' would mean the connection was established and then broke — different findings, neither of them this one. Full probe result: {'ok': False, 'stage': 'io', 'errno': 104, 'error': 'ConnectionResetError: [Errno 104] Connection reset by peer', 'src_ip': '127.0.0.1', 'src_ip_error': None, 'tls_mode': None, 'tls_error': None, 'replies': [], 'stopped_at': 0}
Expected: the connection attempt fails at the connect stage with no bytes exchanged. Observed: the handshake completes and the peer resets the established connection (errno 104, zero replies, stopped_at 0).

--- Cause 3 of 4 (one check) ---
[mismatch] elasticache.stop-migration-on-idle-serverless-cache-rejected:
  File "check_elasticache_stop_migration_on_idle_serverless_cache_rejected.py", line 109, in run
    assert refused == (
  AssertionError: StopMigration on an idle cache answered ('ServerlessCacheNotUnderMigrationFault', 'The serverless cache is not currently under migration.')
The check asserts the pair ('ServerlessCacheNotUnderMigrationFault', 'Serverless cache not under migration.') after CreateServerlessCache(Engine='valkey', SubnetIds=<private subnets>) reaches Status='available' with no Migration member. Status (400) and error code are correct; only the message diverges: AWS's fixed text is `Serverless cache not under migration.`, the emulator answers the Smithy error shape's doc sentence `The serverless cache is not currently under migration.`
Emulator code evidence: services/service-com-amazonaws-elasticache-amazonelasticachev9/src/ops/stop_migration.rs:195-206 returns ServerlessCacheNotUnderMigrationFault with message `crate::state::SERVERLESS_NOT_UNDER_MIGRATION_MESSAGE`; the same file's :181-191 not-found branch already words `Serverless cache with name {} not found.` correctly.
Model evidence (smithy_query): StopMigration errors = InvalidParameterValueException(400), InvalidServerlessCacheStateFault(400), ServerlessCacheNotFoundFault(404), ServerlessCacheNotUnderMigrationFault(client, httpError 400, awsQueryError code ServerlessCacheNotUnderMigrationFault).

--- Cause 4 of 4 (two checks) ---
[mismatch] elasticache.e2e-cluster-snapshot-restore-data-persists: 'Check timed out after 60.0s' (suite report line 3644). The scenario is: CreateCacheSubnetGroup; CreateCacheCluster(Engine='redis', CacheNodeType='cache.t3.micro', NumCacheNodes=1); _poll_until(CacheClusterStatus=='available', timeout_s=900, interval_s=20); SET <key> <value> over RESP from inside the VPC; CreateSnapshot; _poll_until(SnapshotStatus=='available'); DeleteCacheCluster; _poll_until(describe -> None); CreateCacheCluster(SnapshotName=<snap>); _poll_until available; GET <key> through the restored endpoint must return the written value.
[mismatch] elasticache.e2e-user-group-access-revocation-flow: 'Check timed out after 60.0s' (suite report line 4158). The scenario is: CreateUser/CreateUserGroup, attach to a replication group, AUTH over RESP, remove the user from the group (AUTH must then be refused), add it back (the identical AUTH must succeed).
Neither check grades any assertion of the behavior it measures; both are killed by the per-check ceiling. No status, error code or message is involved — the flows produce no verdict at all.

## Steps to Reproduce
0. Clone the repo, build and boot the emulator from this checkout, then replay suite simparity-behavioral-aws-v1 (190/220 at the time of filing).

Cause 1 of 4 (checks elasticache.replication-group-node-and-reader-endpoints-resolve-to-node-addresses, elasticache.replication-group-primary-endpoint-follows-the-promoted-replica, elasticache.deleted-replication-group-endpoints-stop-resolving-rejected):
1. Create a VPC with private subnets in distinct AZs; CreateCacheSubnetGroup over them.
2. CreateReplicationGroup(ReplicationGroupId=<id>, Engine='redis', CacheNodeType='cache.t3.micro', NumCacheClusters=3, AutomaticFailoverEnabled=true, MultiAZEnabled=true, CacheSubnetGroupName=<sng>); poll DescribeReplicationGroups until Status='available' and each NodeGroups[0].NodeGroupMembers[] carries CurrentRole, PreferredAvailabilityZone and ReadEndpoint.
3. Read each member's ReadEndpoint.Address. OBSERVE an IPv4 loopback literal (e.g. 127.0.177.213). EXPECT a DNS hostname, as `Endpoint$Address` is modelled.
4. From a Lambda attached to that VPC, send an A query for each of those values to the VPC resolver (VPC CIDR base + 2) over TCP/53. OBSERVE rcode 2. EXPECT rcode 0 with exactly ONE A record, inside the CIDR of that member's AZ subnet, and distinct per member.
5. Then the downstream legs must hold: the NodeGroup ReaderEndpoint answers only addresses of the group's nodes; after a promotion each node keeps its own address and the primary endpoint answers the promoted node's address; after DeleteReplicationGroup the primary and node names answer NXDOMAIN (rcode 3) with no addresses.
6. Re-replay the three check ids above.

Cause 2 of 4 (check elasticache.elasticache-revoked-security-group-ingress-blocked-from-cache-data-plane):
7. Create a VPC, a client security group and a cache security group whose ONLY ingress rule admits tcp/6379 from the client group; CreateCacheCluster(Engine='redis', NumCacheNodes=1) in that VPC; confirm RESP PING/SET/GET to CacheNodes[0].Endpoint succeed from the client group.
8. RevokeSecurityGroupIngress for that single permission (Return=true, no UnknownIpPermissions) and confirm DescribeSecurityGroups no longer reports it.
9. Retry a RESP PING to the same endpoint from the same source. EXPECT the attempt to fail while CONNECTING, with no byte exchanged. OBSERVE the handshake completing and the peer resetting the established connection (ConnectionResetError, errno 104, zero replies).
10. Then the follow-on legs must hold: nothing the blocked attempt wrote exists (GET -> $-1, EXISTS -> 0), and re-authorizing the rule restores both connectivity and the pre-revoke keyspace. Re-replay the check id.

Cause 3 of 4 (check elasticache.stop-migration-on-idle-serverless-cache-rejected):
11. CreateServerlessCache(ServerlessCacheName=<name>, Engine='valkey', Description=<text>, SubnetIds=<two or more private subnets>); poll DescribeServerlessCaches until Status='available' and confirm no Migration member is reported.
12. Call StopMigration(ServerlessCacheName=<name>). EXPECT HTTP 400, error code `ServerlessCacheNotUnderMigrationFault`, message exactly `Serverless cache not under migration.` (all fixed text, no request or state value in it). OBSERVE the message `The serverless cache is not currently under migration.` with the correct code.
13. Confirm the refused stop leaves the cache 'available' with no Migration and still modifiable (ModifyServerlessCache(Description=...) reads back), then DeleteServerlessCache and wait until it is gone: StopMigration must then answer `ServerlessCacheNotFoundFault` with `Serverless cache with name <name> not found.` — `Serverless cache with name ` / ` not found.` fixed, `<name>` as the request spelled it.
14. Re-replay the check id.

Cause 4 of 4 (checks elasticache.e2e-cluster-snapshot-restore-data-persists, elasticache.e2e-user-group-access-revocation-flow):
15. CreateCacheSubnetGroup over the run's subnets; CreateCacheCluster(Engine='redis', CacheNodeType='cache.t3.micro', NumCacheNodes=1, SecurityGroupIds=[<sg admitting 6379 from an in-VPC probe>]); poll DescribeCacheClusters until 'available' and TIME the walk — each owed transition must be visible to the FIRST read after it falls due, not only after a further poll interval.
16. SET a key over RESP to CacheNodes[0].Endpoint from inside the VPC (the endpoint must accept RESP as soon as the cluster reports 'available'); CreateSnapshot and poll until SnapshotStatus='available'; DeleteCacheCluster and poll until the id is no longer described; CreateCacheCluster(SnapshotName=<snap>) and poll until 'available'; GET the key through the restored cluster's endpoint and EXPECT the originally written value.
17. Repeat for the RBAC flow: create a user and a user group, attach it to a replication group, AUTH as that user over RESP, remove the user from the group and EXPECT the data plane to refuse the identical AUTH, then add it back and EXPECT it to succeed again.
18. Both sequences must complete inside a bounded run (the suite's per-check ceiling is 60 s) and grade their own assertions instead of timing out. Re-replay both check ids.
