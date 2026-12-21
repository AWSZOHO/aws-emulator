Issue-Source: trace-sweep-divergence
Issue-Trace: rds-aurora-postgresql-17-7-cluster-without-instances
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-aurora-postgresql-17-7-cluster-without-instances
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeDBEngineVersions|2xx->2xx|$.DescribeDBEngineVersionsResponse.DescribeDBEngineVersionsResult.DBEngineVersions
Issue-Key: rds|CreateDBCluster|2xx->4xx|$.CreateDBClusterResponse
Issue-Key: rds|CreateDBCluster|2xx->4xx|status
Issue-Key: rds|DeleteDBCluster|2xx->4xx|$.DeleteDBClusterResponse
Issue-Key: rds|DeleteDBCluster|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# rds: aurora-postgresql 17.7 is absent from the engine-version catalog, so the cluster lifecycle cannot run

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBCluster

## Description
3 causes, all rooted in the same defect: the emulator's RDS engine-version catalog has no row for Engine=aurora-postgresql / EngineVersion=17.7, so the read that discovers the version returns nothing and every write that names the version is refused.

Cause 1 of 3: DescribeDBEngineVersions returns no row for aurora-postgresql 17.7.
AWS: recorded behavior only (the Smithy model declares DescribeDBEngineVersions -> DBEngineVersionMessage with no errors and no enumeration of versions). The recording shows a filtered DescribeDBEngineVersions for Engine=aurora-postgresql, EngineVersion=17.7 answering 200 with exactly one DBEngineVersion whose Engine is 'aurora-postgresql', EngineVersion '17.7', MajorEngineVersion '17', MinorEngineVersion '7', DBParameterGroupFamily 'aurora-postgresql17', DBEngineVersionDescription 'Aurora PostgreSQL (Compatible with PostgreSQL 17.7)' and SupportedEngineModes containing 'provisioned'. The engine/version/family/mode fields are the requirement; the exact description string is the published catalog's text for that engine-version pair.
Emulator: answers 200 but DescribeDBEngineVersionsResult.DBEngineVersions is empty (reported as type_mismatch, expected the DBEngineVersion member, got '').
Why: a client that discovers supported engine versions before provisioning concludes aurora-postgresql 17.7 does not exist in the region and never attempts the create, or picks a different version than the one it was configured for.
Fix: the DescribeDBEngineVersions handler's backing engine-version catalog data for the aurora-postgresql family.
Traces: rds-aurora-postgresql-17-7-cluster-without-instances#task#6.

Cause 2 of 3: CreateDBCluster refuses a cluster on aurora-postgresql 17.7.
AWS: Smithy: CreateDBCluster takes Engine (required) and EngineVersion (String, unconstrained) and returns CreateDBClusterResult{DBCluster}; none of its 25 modeled errors covers an unknown engine version, and the recording shows the call answering 200. The recorded CreateDBClusterResult.DBCluster carries the requested DBClusterIdentifier, Engine 'aurora-postgresql', EngineVersion '17.7', EngineMode 'provisioned', Status 'creating', an empty DBClusterMembers, DBClusterParameterGroup 'default.aurora-postgresql17', the requested DBSubnetGroup, StorageEncrypted 'false', Port '5432', the requested MasterUsername, a DBClusterArn of the form arn:aws:rds:<region>:<account>:cluster:<DBClusterIdentifier>, DeletionProtection 'false', BackupRetentionPeriod '1' and the requested TagList.
Emulator: answers 400 with no CreateDBClusterResponse envelope at all.
Why: the whole provisioning path for Aurora PostgreSQL 17.7 is unavailable — a client that is configured for a currently-shipping engine version cannot create a cluster, and sees a validation refusal for a request AWS accepts.
Fix: the CreateDBCluster handler's engine/engine-version admission check, which should admit any version present in the engine-version catalog once cause 1 is fixed.
Traces: rds-aurora-postgresql-17-7-cluster-without-instances#task#7.

Cause 3 of 3: DeleteDBCluster reports the cluster as not found.
AWS: Smithy: DeleteDBCluster returns DeleteDBClusterResult{DBCluster} and models DBClusterNotFoundFault (awsQueryError DBClusterNotFoundFault, 404) only for a cluster that does not exist. The recording shows 200 with the cluster envelope echoing the same identifier, Engine, EngineVersion, DBClusterParameterGroup, DBSubnetGroup, Port, MasterUsername, DBClusterArn and TagList as the create.
Emulator: answers 404 with no DeleteDBClusterResponse envelope, because the create in cause 2 never stored a cluster.
Why: teardown of the resource fails, so a client that creates and deletes in one run leaks state and reports a spurious not-found.
Fix: follows from cause 2 — the DeleteDBCluster handler and cluster state are correct once the create is admitted; re-replay this step to confirm.
Traces: rds-aurora-postgresql-17-7-cluster-without-instances#task#9.

## Evidence
Fixture rds-aurora-postgresql-17-7-cluster-without-instances.

task#6 DescribeDBEngineVersions — expected 200 with $.DescribeDBEngineVersionsResponse.DescribeDBEngineVersionsResult.DBEngineVersions = {'DBEngineVersion': {'Engine': 'aurora-postgresql', 'EngineVersion': '17.7', 'MajorEngineVersion': '17', 'MinorEngineVersion': '7', 'DBParameterGroupFamily': 'aurora-postgresql17', 'DBEngineVersionDescription': 'Aurora PostgreSQL (Compatible with PostgreSQL 17.7)', 'SupportedEngineModes': {'member': 'provisioned'}}}; got '' (empty).

task#7 CreateDBCluster — expected status 200 with $.CreateDBClusterResponse.CreateDBClusterResult.DBCluster (Engine 'aurora-postgresql', EngineVersion '17.7', EngineMode 'provisioned', Status 'creating', DBClusterParameterGroup 'default.aurora-postgresql17', Port '5432', BackupRetentionPeriod '1'); got status 400 and no CreateDBClusterResponse.

task#9 DeleteDBCluster — expected status 200 with $.DeleteDBClusterResponse.DeleteDBClusterResult.DBCluster; got status 404 and no DeleteDBClusterResponse.

## Steps to Reproduce
1. Replay fixture rds-aurora-postgresql-17-7-cluster-without-instances against the emulator.
2. Step task#6: DescribeDBEngineVersions filtered to Engine=aurora-postgresql, EngineVersion=17.7 — observe an empty DBEngineVersions list.
3. Step task#7: CreateDBCluster with Engine=aurora-postgresql, EngineVersion=17.7, EngineMode=provisioned — observe HTTP 400 instead of the 200 cluster envelope.
4. Step task#9: DeleteDBCluster on that identifier — observe HTTP 404 instead of 200.
