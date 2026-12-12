Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__secretsmanager.refarch-aur-reader-endpoint-exists-with-zero-reader-instances
Issue-Key: rds__secretsmanager.refarch-aur-reader-endpoint-exists-with-zero-reader-instances|run#14|AssertionError|assert reader_host.startswith(f"{name}.cluster-ro-"), (
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 3dec1337603c371f90822b327e29cd1f9526797f

# rds: an Aurora cluster's ReaderEndpoint is published as a bare host:port authority instead of a '<DBClusterIdentifier>.cluster-ro-…' cluster-owned DNS name

> _Note: this issue was identified against the code base at commit `3dec1337603c371f90822b327e29cd1f9526797f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusters

## Description
Cause 1 of 1: the DBCluster projection now publishes a ReaderEndpoint that is DISTINCT from the writer Endpoint (the earlier identical-address defect no longer trips), but the value it publishes is not an Aurora reader endpoint at all: it is a bare transport authority of the form <ip>:<port> — host and port concatenated into the hostname member — with no leading DBClusterIdentifier label and no 'cluster-ro-' infix. Failing check: rds__secretsmanager.refarch-aur-reader-endpoint-exists-with-zero-reader-instances.

AWS: Smithy (com.amazonaws.rds#AmazonRDSv19) DBCluster$ReaderEndpoint — "The reader endpoint for the DB cluster. The reader endpoint for a DB cluster load-balances connections across the Aurora Replicas that are available in a DB cluster..." — and DBCluster$Endpoint, "The connection endpoint for the primary instance of the DB cluster". Both members carry a DNS HOSTNAME ONLY; the transport port is a separate member, DBCluster$Port, and the zone is reported in DBCluster$HostedZoneId. AWS mints the two names from the cluster identifier: the writer as <DBClusterIdentifier>.cluster-<cluster token>.<region>.rds.amazonaws.com and the reader as <DBClusterIdentifier>.cluster-ro-<cluster token>.<region>.rds.amazonaws.com. The fixed parts of that template are the leading identifier label, the '.cluster-' / '.cluster-ro-' infix and the shared regional DNS suffix; the cluster token and region come from service state and the identifier from the request — no literal host, token, region or port from any one run is part of the requirement. Because both names are minted by the CLUSTER and not by any member instance, they are reported as soon as Status is 'available' even when DBClusterMembers is empty, and the two names share one DNS suffix, one HostedZoneId and one Port. No modeled error or non-2xx is involved: CreateDBCluster and DescribeDBClusters both answer 200, so the requirement is purely on the reported values.

Emulator: CreateDBCluster(Engine='aurora-postgresql', ServerlessV2ScalingConfiguration, zero instances) and DescribeDBClusters both answer 200, Status reaches 'available', and DBClusterMembers/ReadReplicaIdentifiers are correctly empty. DBCluster.ReaderEndpoint then comes back as a bare host:port authority (replay output: "the reader endpoint is derived from the cluster identifier with a 'cluster-ro-' infix; got '127.0.0.1:44797' for cluster 'sim2real-aur-5fa73d4cee7f'"). The loopback address, the ephemeral port and the generated cluster id in that message are this run's values and are NOT the defect; the defect is structural and twofold — (a) the member holds a transport authority with an embedded port rather than a hostname, and (b) the hostname is not derived from DBClusterIdentifier and carries no 'cluster-ro-' infix. The check's subsequent assertions on the writer's '.cluster-' infix, the shared DNS suffix, HostedZoneId and Port are never reached, so the writer member's form is unverified by this run.

Why: a client cannot use the value it is handed. Any client that splits host and port itself (every SDK/driver that takes a host plus DBCluster.Port) builds '127.0.0.1:44797:5432' and cannot connect, and any client that validates an Aurora estate by the documented '<id>.cluster-ro-' form — DNS-based failover tooling, connection-string generators, CloudFormation/CDK consumers of the ReaderEndpoint attribute, read/write-split routers — mis-classifies the cluster as having no reader endpoint. The writer/reader distinction also carries no cluster identity, so two clusters in one account are indistinguishable by their published endpoints.

Fix: the RDS DB-cluster endpoint planning and the cluster-record -> DBCluster projection. Endpoint and ReaderEndpoint must each be a hostname-only value derived from DBClusterIdentifier (a '.cluster-' writer name and a '.cluster-ro-' reader name under one shared regional suffix), with the transport port reported solely in DBCluster.Port and the zone in HostedZoneId, for every available cluster regardless of member count; the announced names must be ones the emulator actually answers on, so the previously closed unserved-host defect is not regressed by moving the port out of the hostname.

Related open issues, none of which carries this check's replay key (they are named only to avoid duplicate work, they do not cover it): 20261201T200921Z-rds-secretsmanager-rds-an-aurora-db-cluster-publishes-the-same.md (same check id, but keyed on the earlier 'Endpoint == ReaderEndpoint' assertion, which now passes — this failure is at the later 'cluster-ro-' derivation assertion), 20261208T190146Z-rds-dbcluster-envelopes-publish-the-emulator-listener-port.md and 20261209T113110Z-rds-dbcluster-and-dbinstance-envelopes-publish-emulator-endpoints-and.md (wire-corpus Port/host findings on other operations), 20261127T014232Z-rds-the-aurora-mysql-reader-endpoint-read-only.md (reader-endpoint data-plane routing).

Traces: rds__secretsmanager.refarch-aur-reader-endpoint-exists-with-zero-reader-instances (assertion at check line 61). Components: services/service-com-amazonaws-rds-amazonrdsv19/src/ops/create_db_cluster.rs (endpoint planning on create) and services/service-com-amazonaws-rds-amazonrdsv19/src/state.rs (DBCluster projection read by DescribeDBClusters).

## Evidence
Expected (AWS / Smithy DBCluster$ReaderEndpoint, DBCluster$Endpoint, DBCluster$Port, DBCluster$HostedZoneId): an 'available' Aurora PostgreSQL cluster created with zero instances reports DBClusterMembers=[] and ReadReplicaIdentifiers=[] and two distinct hostname-only endpoints — a reader host whose leading label is the DBClusterIdentifier followed by the '.cluster-ro-' infix, and a writer host with the '.cluster-' infix — sharing one DNS suffix, one HostedZoneId and the cluster's single Port, with the port carried ONLY in DBCluster.Port.

Actual: DescribeDBClusters answers 200 (no error code, no non-2xx anywhere in the scenario) with DBCluster.ReaderEndpoint set to a bare transport authority '<address>:<port>' — the port embedded in the hostname member, no DBClusterIdentifier label, no 'cluster-ro-' infix.
  - rds__secretsmanager.refarch-aur-reader-endpoint-exists-with-zero-reader-instances:
    AssertionError: the reader endpoint is derived from the cluster identifier with a 'cluster-ro-' infix; got '127.0.0.1:44797' for cluster 'sim2real-aur-5fa73d4cee7f'
    (check line 61; the preceding assertions DBClusterMembers == [], ReadReplicaIdentifiers == [] and ReaderEndpoint != Endpoint all passed, so the reader/writer values now differ)

Fixed text of that message vs per-run values: the requirement is the template '<DBClusterIdentifier>.cluster-ro-<token>.<region>.rds.amazonaws.com' — the identifier label, the '.cluster-ro-' infix and the shared regional suffix are fixed; '127.0.0.1', the port 44797 and the identifier 'sim2real-aur-5fa73d4cee7f' are this run's address, listener port and generated name and are not part of the requirement.

## Steps to Reproduce
1. Boot the emulator and point an rds client at it.
2. Pick the newest aurora-postgresql 16.x EngineVersion via DescribeDBEngineVersions, and create a DB subnet group over the run's private subnets.
3. CreateDBCluster(DBClusterIdentifier=<id>, Engine='aurora-postgresql', EngineVersion=<that version>, MasterUsername='dbadmin', MasterUserPassword=<legal>, ServerlessV2ScalingConfiguration={MinCapacity:0.5,MaxCapacity:1.0}, DBSubnetGroupName=<group>). Create NO DB instances.
4. Poll DescribeDBClusters(DBClusterIdentifier=<id>) until Status == 'available'; confirm DBClusterMembers == [] and ReadReplicaIdentifiers == [] (these hold today).
5. Read DBCluster.ReaderEndpoint: today it is a bare '<address>:<port>' authority. Expected: a hostname only, beginning '<id>.cluster-ro-', sharing its DNS suffix and HostedZoneId with DBCluster.Endpoint (which must begin '<id>.cluster-' and must not be the 'cluster-ro-' name), with the port reported only in DBCluster.Port.
6. Re-replay behavioral check rds__secretsmanager.refarch-aur-reader-endpoint-exists-with-zero-reader-instances.
