Issue-Source: trace-sweep-divergence
Issue-Trace: rds-aurora-postgresql-17-7-cluster-without-instances
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-aurora-postgresql-17-7-cluster-without-instances
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeDBClusters|2xx->4xx|$
Issue-Key: rds|DescribeDBClusters|2xx->4xx|$.DescribeDBClustersResponse
Issue-Key: rds|DescribeDBClusters|2xx->4xx|$.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster.Status
Issue-Key: rds|DescribeDBClusters|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 09823760f83cc2045bdf1ea16c3bd94d95705cd3

# rds: DescribeDBClusters returns 404 DBClusterNotFoundFault for an aurora-postgresql 17.7 cluster instead of the available cluster envelope

> _Note: this issue was identified against the code base at commit `09823760f83cc2045bdf1ea16c3bd94d95705cd3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBClusters

## Description
1 cause.

Cause 1 of 1: DescribeDBClusters on an aurora-postgresql 17.7 cluster answers 404 DBClusterNotFoundFault and never reaches Status 'available'.

AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19): DescribeDBClusters takes DescribeDBClustersMessage{DBClusterIdentifier, Filters, MaxRecords, Marker, IncludeShared} and returns DBClusterMessage{Marker, DBClusters}; its single modeled error is DBClusterNotFoundFault (errorKind client, httpError 404, awsQueryError code DBClusterNotFoundFault / httpResponseCode 404), which AWS raises ONLY when no cluster with the requested DBClusterIdentifier exists in the account and region. For a cluster that was just created, AWS answers 200 with DescribeDBClustersResult.DBClusters.DBCluster describing it, and that cluster transitions from Status 'creating' to Status 'available' within the poll window, so a describe-poll on an existing identifier converges on 'available' rather than ever returning the not-found fault. The recorded response carries the requested DBClusterIdentifier, Engine 'aurora-postgresql', EngineVersion '17.7', EngineMode 'provisioned', Status 'available', an empty DBClusterMembers, DBClusterParameterGroup 'default.aurora-postgresql17', the requested DBSubnetGroup, StorageEncrypted 'false', Port the engine's default (5432 for PostgreSQL), the requested MasterUsername, a DBClusterArn of the form arn:aws:rds:<region>:<account>:cluster:<DBClusterIdentifier>, DeletionProtection 'false', BackupRetentionPeriod '1' and the requested TagList. The identifier, engine, engine version, engine mode, parameter-group family, subnet group, master username, tags and the ARN template are the requirement; the particular identifier, account id, region and resource id in the recording are values from the request and the emulator's state, not part of the template.

Emulator: answers HTTP 404 with an ErrorResponse envelope whose Error.Type is 'Sender', Error.Code is 'DBClusterNotFoundFault' and Error.Message is 'DBCluster <DBClusterIdentifier> not found.' ('DBCluster ' and ' not found.' are the fixed text; the identifier is taken from the request). No DescribeDBClustersResponse envelope is produced at all, so the replay's poll for DBCluster.Status in ['available'] never observes a value and gives up after 19 attempts at the 180s cap.

Why: a client that provisions an Aurora PostgreSQL 17.7 cluster and then waits for it to become available (the standard create-then-wait pattern every SDK waiter and every IaC provider uses) is told the cluster it just asked for does not exist. It cannot distinguish that from a genuinely missing resource, so it aborts the whole provisioning flow, retries the create, or reports a spurious not-found to the caller — and it blocks on the 180s waiter before doing so.

Fix: RDS cluster state plus the DescribeDBClusters handler's lookup — the cluster never enters state because the engine-version admission check in CreateDBCluster rejects aurora-postgresql 17.7, so this step should be re-replayed once that admission is corrected; if a cluster IS stored and the describe still 404s, the defect is in the DescribeDBClusters identifier lookup and its creating->available status progression.

Related: open issue 20261216T232132Z-rds-aurora-postgresql-17-7-is-absent-from.md bundles the same fixture's task#6 (DescribeDBEngineVersions), task#7 (CreateDBCluster) and task#9 (DeleteDBCluster) under the missing aurora-postgresql 17.7 catalog row, but its replay pointer does NOT carry task#8, so this describe-poll step is not exercised by that issue's verification and is filed here.

Traces: rds-aurora-postgresql-17-7-cluster-without-instances#task#8.

## Evidence
Fixture rds-aurora-postgresql-17-7-cluster-without-instances, step task#8, operation DescribeDBClusters.

Expected: HTTP 200 with $.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster = {DBClusterIdentifier: <the created identifier>, Engine: 'aurora-postgresql', EngineVersion: '17.7', EngineMode: 'provisioned', Status: 'available', DBClusterMembers: '', DBClusterParameterGroup: 'default.aurora-postgresql17', DBSubnetGroup: <the created subnet group>, StorageEncrypted: 'false', Port: '5432', MasterUsername: 'clusteradmin', DBClusterArn: 'arn:aws:rds:<region>:<account>:cluster:<identifier>', DbClusterResourceId: <shaped-not-asserted>, DeletionProtection: 'false', BackupRetentionPeriod: '1', TagList: {Tag: {...}}}.

Actual: HTTP 404 and {'ErrorResponse': {'Error': {'Type': 'Sender', 'Code': 'DBClusterNotFoundFault', 'Message': 'DBCluster <identifier> not found.'}, 'RequestId': <per-run request id>}}. $.DescribeDBClustersResponse is missing entirely.

Replay detail, verbatim from the divergence (divergence_key service=rds|DescribeDBClusters|status=200->404|keys=$,$.DescribeDBClustersResponse,$.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster.Status,status):
- 'status: expected 200, got 404'
- '$: poll capped at 180s'
- '$.DescribeDBClustersResponse: missing'
- '$.DescribeDBClustersResponse.DescribeDBClustersResult.DBClusters.DBCluster.Status: poll: not in [\'available\'] after 19 attempt(s) (expected \'available\', got None)'

Smithy grounding: DescribeDBClusters -> DBClusterMessage; only modeled error DBClusterNotFoundFault, httpError 404, awsQueryError code DBClusterNotFoundFault — modeled for a non-existent identifier only, not for one the same fixture just created.

## Steps to Reproduce
1. Replay fixture rds-aurora-postgresql-17-7-cluster-without-instances against the emulator.
2. Step task#7 creates a DB cluster with Engine=aurora-postgresql, EngineVersion=17.7, EngineMode=provisioned.
3. Step task#8 polls DescribeDBClusters with DBClusterIdentifier set to that cluster, waiting for DBCluster.Status='available'.
4. Observe HTTP 404 with Error.Code 'DBClusterNotFoundFault' and message 'DBCluster <identifier> not found.' on every attempt, no DescribeDBClustersResponse envelope, and the waiter exhausting 19 attempts / the 180s cap instead of a 200 cluster envelope reporting Status 'available'.
