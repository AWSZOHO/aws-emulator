Issue-Source: trace-sweep-divergence
Issue-Trace: rds-aurora-cluster-restore-from-cluster-snapshot
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-aurora-cluster-restore-from-cluster-snapshot rds-aurora-cluster-restore-to-latest-restorable-time rds-aurora-postgresql-cluster-stop-and-start rds-db-instance-read-replica-links-to-its-source
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|RestoreDBClusterFromSnapshot|2xx->2xx|$.RestoreDBClusterFromSnapshotResponse.RestoreDBClusterFromSnapshotResult.DBCluster.Port
Issue-Key: rds|RestoreDBClusterToPointInTime|2xx->2xx|$.RestoreDBClusterToPointInTimeResponse.RestoreDBClusterToPointInTimeResult.DBCluster.Port
Issue-Key: rds|StopDBCluster|2xx->2xx|$.StopDBClusterResponse.StopDBClusterResult.DBCluster.Port
Issue-Key: rds|StartDBCluster|2xx->2xx|$.StartDBClusterResponse.StartDBClusterResult.DBCluster.Port
Issue-Key: rds|DescribeDBClusters|2xx->2xx|$.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster.Port
Issue-Key: rds|DescribeDBInstances|2xx->2xx|$.DescribeDBInstancesResponse.DescribeDBInstancesResult.DBInstances.DBInstance.Endpoint.Port
Issue-Related: 20261118T181500Z-rds-the-published-endpoint-of-a-served-engine-is-the-core-listeners.md
Issue-Related: 20261208T190146Z-rds-dbcluster-envelopes-publish-the-emulator-listener-port.md
Issue-Related: 20261122T000359Z-rds-db-instance-envelopes-publish-the-emulator-s.md
Issue-Commit: 743365fd9a05cce2e2529c97267f49608954668a

# rds: a served engine's DBCluster.Port and DBInstance.Endpoint.Port publish the core listener's port instead of the port the engine is configured on

> _Note: this cause was identified against the code base at commit `743365fd9a05cce2e2529c97267f49608954668a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Provenance: this was causes 1-3, and the `Endpoint.Port` half of cause 7, of `20261209T113110Z-rds-dbcluster-and-dbinstance-envelopes-publish-emulator-endpoints-and.md`. The other causes of that issue (the two endpoint HOSTS, `AutomaticRestartTime` on a stopped cluster, and the read replica's `PendingModifiedValues`, option-group status and `Iops`) are fixed and that report now sits under `issues/things-that-now-work/`; this cause is unfixed and is re-filed here so it is not recorded as working. Its `Issue-Key`s moved with it, together with the `DescribeDBClusters`/`DescribeDBInstances` keys the same cause fails under._

## Operation
RestoreDBClusterFromSnapshot (and every other operation that serialises a `DBCluster` or a `DBInstance` of an engine whose wire this emulator serves)

## Description
AWS: `DBCluster$Port` is "the port that the database engine is listening on", which is the port the cluster was CONFIGURED on — `CreateDBClusterMessage$Port` is "the port number on which the instances in the DB cluster accept connections. … Default: RDS for MySQL and Aurora MySQL - 3306; RDS for PostgreSQL and Aurora PostgreSQL - 5432" — and `DBInstance$Endpoint$Port` is the same value for a DB instance. It is a function of the request and the engine, never of the server process; the recordings carry the engine defaults (3306 and 5432).

Emulator: a cluster or instance whose engine wire this emulator SERVES publishes the port of the listener the core opened for that engine instead (`DbClusterRecord::published_port` and `DbInstanceRecord::endpoint_published_port` in `services/service-com-amazonaws-rds-amazonrdsv19/src/state/clusters.rs` and `.../src/state/instances.rs`, both of which prefer `served_endpoint.port`). The endpoint HOSTS are already addresses this emulator answers on, so the whole remaining divergence is the port: the replay reports the four `DBCluster.Port` keys and the `DBInstance.Endpoint.Port` key above, with the endpoint members themselves passing.

Why: a client that asserts the engine's default port, or that keys a security-group rule or a connection string on it, sees a run-specific number; the published pair is dialable but is not the pair AWS publishes.

The ONE blocker, for whoever picks this up: for the published pair to be BOTH the modelled one and an address a client can open a session on, the resource's engine listener has to be bound ON the configured port. The core will not do that today. `Listeners::tcp_plaintext` (`vendor/server/src/listeners.rs:230`) takes only a protocol handler; the bind itself is `bind_ip_from_env()` with `bind_std` / `bind_tokio` (`vendor/server/src/listeners.rs:67` and `:88`), which take an EPHEMERAL port when the operator set no range and otherwise walk a range the operator chose — a service can request neither a port nor a loopback address of its own, so two Aurora PostgreSQL clusters of one account could not both answer on 5432 even under a range. Publishing 5432 beside the served host while the socket answers elsewhere would hand every client — this crate's data-plane suites and the behavioural corpus dial exactly `Endpoint` + `Port` — an address nothing answers on, which is worse than the number being wrong. So this cause is gated on a core change: a `ResourceListener` that accepts a REQUESTED port, or one loopback address per resource so each engine can hold its own well-known port. Once the core offers either, the work left in THIS crate is small and local: `published_port` / `endpoint_published_port` return the configured port, the listener is opened on it, and the endpoint suites that assert the listener's port today follow.

Traces: rds-aurora-cluster-restore-from-cluster-snapshot#task#5, rds-aurora-cluster-restore-to-latest-restorable-time#task#4, rds-aurora-postgresql-cluster-stop-and-start#task#5, #task#6, #task#8, rds-db-instance-read-replica-links-to-its-source#task#5.

## Evidence
rds-aurora-cluster-restore-from-cluster-snapshot#task#5 RestoreDBClusterFromSnapshot: DBCluster.Port expected the Aurora MySQL default (3306), got the emulator's ephemeral listener port.
rds-aurora-cluster-restore-to-latest-restorable-time#task#4 RestoreDBClusterToPointInTime: the same key.
rds-aurora-postgresql-cluster-stop-and-start#task#5 StopDBCluster and #task#8 StartDBCluster: the same key, expecting the Aurora PostgreSQL default (5432).
rds-aurora-postgresql-cluster-stop-and-start#task#6 DescribeDBClusters: the same key on the read-back.
rds-db-instance-read-replica-links-to-its-source#task#5 DescribeDBInstances: Endpoint.Port expected 3306, got the emulator's listener port.
The port numbers in any one run are per-run values; the requirement is that the published port be the one the request configured, or the engine family's documented default where the request named none.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Call `CreateDBCluster` for an `aurora-postgresql` cluster WITHOUT an explicit `Port`, then `StopDBCluster` and `StartDBCluster` on it, and `DescribeDBClusters` between them: every envelope must report `Port` 5432, and reports the port of the listener this emulator opened for the cluster's engine instead.
3. Call `CreateDBInstance` for a `mysql` instance and `DescribeDBInstances` on it: `Endpoint.Port` must be 3306, and is the listener's port.
4. Replay fixtures rds-aurora-cluster-restore-from-cluster-snapshot (task#5), rds-aurora-cluster-restore-to-latest-restorable-time (task#4), rds-aurora-postgresql-cluster-stop-and-start (task#5, task#6, task#8) and rds-db-instance-read-replica-links-to-its-source (task#5) and compare the `Port` members against the recorded responses.
