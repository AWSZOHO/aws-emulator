Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.restore-from-cluster-snapshot-rebuilds-the-cluster-after-its-source-is-deleted
Issue-Shape-Id: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Key: redshift.restore-from-cluster-snapshot-rebuilds-the-cluster-after-its-source-is-deleted|run#28|AssertionError|assert got["Endpoint"]["Port"] == DB_PORT, (
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: c0386d625f40f04d286ba5ee312c889689880a89

# redshift: a cluster restored from a snapshot publishes the emulator's ephemeral listener port as Endpoint.Port instead of the port the restore inherits from the original cluster

> _Note: this issue was identified against the code base at commit `c0386d625f40f04d286ba5ee312c889689880a89`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RestoreFromClusterSnapshot

## Description
Cause 1 of 1: a cluster rebuilt by RestoreFromClusterSnapshot publishes, once it is available, a connection endpoint whose Port is the ephemeral TCP port the emulator bound for that cluster's own listener, instead of the port the restored cluster is configured on — which, when the restore request names no Port, is the port of the cluster the snapshot was taken from.

AWS: Smithy (com.amazonaws.redshift): RestoreFromClusterSnapshot -> RestoreFromClusterSnapshotResult{Cluster}; Cluster$Endpoint -> Endpoint{Address "The DNS address of the Cluster", Port "The port that the database engine is listening on", VpcEndpoints}. RestoreFromClusterSnapshotMessage$Port is documented as "The port number on which the cluster accepts connections. Default: The same port as the original cluster. Valid values: For clusters with DC2 nodes, must be within the range 1150-65535. For clusters with RG or RA3 nodes, must be within the ranges 5431-5455 or 8191-8215." CreateClusterMessage$Port carries the same domain with "Default: 5439". The port a restored cluster publishes is therefore a request/snapshot-derived CONFIGURATION value — the Port the restore asked for, or the original cluster's port when it asked for none — stable across runs and inside the documented RA3/RG ranges. It is never an allocation made by the service.

Emulator: a source cluster created with Port 5441 (an RA3 single-node cluster inside the 5431-5455 range), snapshotted, then restored into a new identifier with no Port on the restore request, reaches ClusterStatus 'available' and DescribeClusters reports the restored cluster's Endpoint.Port as the emulator's own listener port (36035 in this run) rather than the original cluster's 5441. The rest of the restore's inheritance (NodeType, NumberOfNodes, DBName, MasterUsername, ClusterSubnetGroupName, VpcId, PubliclyAccessible) is correct; only the port diverges. The emulator does this by construction: services/service-com-amazonaws-redshift-redshiftserviceversion20121201/src/state.rs documents the one endpoint rule as the connection endpoint "on a listener this emulator opens for the cluster's PostgreSQL wire", and src/ops/create_cluster.rs records that "the core owns the socket, the bind interface and the port its listener is bound on". The published value is therefore a per-run environment artifact on the restore path as well as on create.

Why: a client that restores a warehouse from a snapshot and reads the restored Cluster.Endpoint to rebuild its JDBC/ODBC/psql connection string, to re-create a security-group ingress rule, or to assert that the restore preserved the original cluster's port gets a value outside every documented Redshift port range that changes on every run and disagrees with the snapshot's source. Disaster-recovery automation that expects a restored cluster to be reachable on exactly the port the original served on is wrong against the emulator even though the control plane reports a healthy, correctly-shaped cluster.

Fix: the shared cluster-endpoint derivation in the Redshift crate's state (crate::state::cluster_endpoint / attach_cluster_endpoint and StoredCluster::publish_endpoint) as it is used by the RestoreFromClusterSnapshot handler and by the DescribeClusters projection of a restored cluster. The restore handler must carry the port forward — RestoreFromClusterSnapshot$Port when the request names one, otherwise the port recorded for the cluster the snapshot was taken from — and the published Endpoint.Port must be that configured port, independent of whichever port the emulator's listener was bound to. If the served listener must stay dialable, it has to be reached on (or mapped to) the published port rather than the published port being rewritten to the listener's.

Traces: redshift.restore-from-cluster-snapshot-rebuilds-the-cluster-after-its-source-is-deleted. Related but NOT covering this check: open issues 20261121T203056Z-cloudformation-iam-redshift-an-available-cluster-publishes-the.md (the CloudFormation/GetAtt view of the create path), 20261213T180106Z-redshift-cluster-write-paths-publish-the-emulator-s.md (ModifyCluster/ModifyClusterIamRoles/Pause/Resume/Reboot/Delete envelopes, wire fixtures only), 20261205T144504Z-redshift-read-paths-publish-emulator-synthesized-values-cluster.md (DescribeClusters), 20261128T090000Z-redshift-the-cluster-endpoint-publishes-a-port-the-core-does-not-bind.md and 20261129T095826Z-redshift-a-cluster-s-published-endpoint-address-port.md (dialability). None of them carries this check's replay key or the restore path's inheritance of the ORIGINAL cluster's port, which is the requirement asserted here.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator; service redshift 209/224 passed.

[mismatch] redshift.restore-from-cluster-snapshot-rebuilds-the-cluster-after-its-source-is-deleted
  File "check_redshift_restore_from_cluster_snapshot_rebuilds_the_cluster_after_its_source_is_deleted.py", line 219, in run
    assert got["Endpoint"]["Port"] == DB_PORT, (
  AssertionError: restored endpoint port 36035, expected the source port 5441

Expected (AWS): after CreateCluster(ClusterType='single-node', NodeType='ra3.large', Port=5441, ...), CreateClusterSnapshot, DeleteCluster of the source and RestoreFromClusterSnapshot with no Port, DescribeClusters(ClusterIdentifier=<restored>).Clusters[0].Endpoint.Port == 5441 — "the same port as the original cluster".
Actual (emulator): Endpoint.Port is the emulator's ephemeral listener port for that cluster (36035 in this run).

The literal 36035 is this run's listener port and the literal 5441 is the port this particular request configured; neither literal is itself the requirement. The requirement is the VALUE RULE: the restored cluster's published port is RestoreFromClusterSnapshot$Port when the request names one, and otherwise the port of the cluster the snapshot was taken from (5439 only when that cluster itself was created with no Port) — never a port the emulator allocated. Every other restored attribute the check compares (NodeType ra3.large, NumberOfNodes 1, DBName, MasterUsername, ClusterSubnetGroupName, VpcId, PubliclyAccessible false) matched, and the later assertions on the deleted source (ClusterNotFound 'Cluster <id> not found.') and on the surviving manual snapshot were never reached.

## Steps to Reproduce
1. Create a VPC with one subnet in an availability zone where ra3.large is orderable, and wrap it in a cluster subnet group (CreateClusterSubnetGroup).
2. CreateCluster(ClusterIdentifier=<source>, ClusterType='single-node', NodeType='ra3.large', MasterUsername/MasterUserPassword, DBName='ordersdb', Port=5441, ClusterSubnetGroupName=<group>, PubliclyAccessible=false); poll DescribeClusters until ClusterStatus == 'available' and note Endpoint.Port.
3. CreateClusterSnapshot(SnapshotIdentifier=<snap>, ClusterIdentifier=<source>); poll DescribeClusterSnapshots until Status == 'available'.
4. DeleteCluster(ClusterIdentifier=<source>, SkipFinalClusterSnapshot=true) so the restore stands on the snapshot alone.
5. RestoreFromClusterSnapshot(ClusterIdentifier=<restored>, SnapshotIdentifier=<snap>, ClusterSubnetGroupName=<group>, PubliclyAccessible=false) — note: NO Port on the request.
6. Poll DescribeClusters(ClusterIdentifier=<restored>) until ClusterStatus == 'available' and read Clusters[0].Endpoint.Port: it is the emulator's ephemeral listener port (e.g. 36035) instead of the original cluster's 5441.
7. Repeat with the restore naming Port explicitly (e.g. 8191): the published Endpoint.Port still does not echo the requested port. Restart the emulator and repeat step 6 — the reported port changes, confirming it is a per-run listener port rather than the cluster's configuration.
8. Re-replay redshift.restore-from-cluster-snapshot-rebuilds-the-cluster-after-its-source-is-deleted to confirm a fix.
