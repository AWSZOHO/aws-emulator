Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-source-regions
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-source-regions rds-db-parameter-group-lifecycle-and-engine-defaults
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[*].Endpoint
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="af-south-1"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="ap-east-1"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="ap-east-2"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="ap-northeast-3"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="ap-south-2"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="ap-southeast-3"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="ap-southeast-4"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="ap-southeast-5"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="ap-southeast-6"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="ap-southeast-7"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="ca-west-1"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="eu-central-2"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="eu-north-1"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="eu-south-1"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="eu-south-2"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="eu-west-2"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="eu-west-3"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="il-central-1"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="me-central-1"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="me-south-1"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="mx-central-1"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="sa-east-1"].SupportsDBInstanceAutomatedBackupsReplication
Issue-Key: rds|DescribeSourceRegions|2xx->2xx|$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="us-west-2"]
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Marker
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*].AllowedValues
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*].ApplyType
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*].DataType
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*].Description
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*].IsModifiable
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*].MinimumEngineVersion
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*].ParameterName
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*].ParameterValue
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*].Source
Issue-Key: rds|DescribeEngineDefaultClusterParameters|2xx->2xx|$.DescribeEngineDefaultClusterParametersResponse.DescribeEngineDefaultClusterParametersResult.EngineDefaults.Parameters.Parameter[*].SupportedEngineModes.member
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: dc94b8595decb8a231ac2217b2bd4f0cb2d1d914

# rds: DescribeSourceRegions and DescribeEngineDefaultClusterParameters serve emulator-authored catalog rows

> _Note: this issue was identified against the code base at commit `dc94b8595decb8a231ac2217b2bd4f0cb2d1d914`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSourceRegions

## Description
Two net-new causes on one service (rds). Both are read-only catalog read paths where the emulator derives the rows it serves instead of serving the catalog AWS publishes, so what a client reads is not the service's data. The replay reports stub_path empty and owned_by empty for BOTH replay keys, so no existing issue carries them. Related open issues describe the SAME family of fault for OTHER operations/keys and do NOT cover these: 20261212T191206Z-rds-read-only-catalog-surfaces-serve-emulator-authored.md (DescribeDBMajorEngineVersions, DescribeOrderableDBInstanceOptions, DescribeServerlessV2PlatformVersions, DescribeOptionGroupOptions, DescribeDBParameters, DescribeEngineDefaultParameters) and 20261214T003459Z-rds-reserved-db-instance-offering-and-parameter-catalogs.md (DescribeReservedDBInstancesOfferings, DescribeEngineDefaultParameters marker). Neither names DescribeSourceRegions or DescribeEngineDefaultClusterParameters.

Cause 1 of 2: DescribeSourceRegions reports every source region as supporting automated-backup replication, and one row's Endpoint is not the region's published endpoint.
AWS: Smithy: DescribeSourceRegions returns SourceRegions, each SourceRegion{RegionName, Endpoint 'The endpoint for the source Amazon Web Services Region endpoint', Status, SupportsDBInstanceAutomatedBackupsReplication 'Indicates whether the source Amazon Web Services Region supports replicating automated backups to the current Amazon Web Services Region'}. Which regions support cross-Region automated-backup replication INTO the caller's region is per-region, published data (recorded behavior only for the exact set): the recording reports SupportsDBInstanceAutomatedBackupsReplication false for af-south-1, ap-east-1, ap-east-2, ap-northeast-3, ap-south-2, ap-southeast-3, ap-southeast-4, ap-southeast-5, ap-southeast-6, ap-southeast-7, ca-west-1, eu-central-2, eu-north-1, eu-south-1, eu-south-2, eu-west-2, eu-west-3, il-central-1, me-central-1, me-south-1, mx-central-1, sa-east-1 and us-west-2, i.e. for most of the roster, and true only for the regions that really replicate into the caller's region. The Endpoint member is likewise per-region published data, not a value derived from where the emulator is listening.
Emulator: answers 200 but reports SupportsDBInstanceAutomatedBackupsReplication 'true' on EVERY SourceRegion row — the value is a constant, not a per-region fact — and the row at list position 30 additionally diverges on Endpoint, so the endpoint string it publishes for that region is not the one the recording carries.
Why: a client that enumerates source regions to decide where it may call StartDBInstanceAutomatedBackupsReplication from is told every region qualifies; it then issues a replication request from a region AWS refuses, and has no way to pre-filter candidates. A client that reads SourceRegion.Endpoint to address the source region talks to the wrong host.
Fix: the DescribeSourceRegions handler's region catalog — carry SupportsDBInstanceAutomatedBackupsReplication and Endpoint as per-region catalog facts looked up for each row, instead of emitting a constant flag and a derived endpoint.
Traces: rds-catalog-describe-source-regions#task#1.

Cause 2 of 2: DescribeEngineDefaultClusterParameters answers with the DB-INSTANCE parameter defaults instead of the cluster-level defaults for the requested family, and pages from the wrong marker.
AWS: Smithy: DescribeEngineDefaultClusterParameters takes a required DBParameterGroupFamily and returns EngineDefaults{DBParameterGroupFamily, Marker 'An optional pagination token provided by a previous EngineDefaults request...', Parameters}, each Parameter{ParameterName, ParameterValue, Description, Source, ApplyType, DataType, AllowedValues, IsModifiable, MinimumEngineVersion, SupportedEngineModes}. The operation is @paginated with outputToken EngineDefaults.Marker and items EngineDefaults.Parameters. This operation returns the CLUSTER-level engine defaults for the family: for the recorded aurora-mysql5.7 read the first parameter is aurora_binlog_read_buffer_size — DataType integer, ApplyType dynamic, AllowedValues '8192-536870912', IsModifiable true, MinimumEngineVersion '5.7.mysql_aurora.2.04.5', Description 'Read buffer size used by master dump thread when the switch aurora_binlog_use_large_read_buffer is ON.' — and the page's Marker names where the next page of CLUSTER parameters resumes (this run's value is the base64 token 'YXdzX2RlZmF1bHRfc2FnZW1ha2VyX3JvbGU='; the requirement is that the marker name the next cluster-parameter row, not that literal string).
Emulator: answers 200 but serves the DB-instance parameter defaults for the family: its Parameter[0] is allow-suspicious-udfs — DataType boolean, ApplyType static, AllowedValues '0,1', IsModifiable false, no MinimumEngineVersion member at all, Description 'Controls whether user-defined functions that have only an xxx symbol for the main function can be loaded' — which is an instance-level mysql parameter that belongs to DescribeEngineDefaultParameters, not to the cluster defaults. The Marker it emits names a row from that wrong set ('YXZvaWRfdGVtcG9yYWxfdXBncmFkZQ=='). Every reported Parameter position in the page (0 through 19 at least) diverges on ParameterName/Description/DataType/ApplyType/AllowedValues/IsModifiable/ParameterValue/MinimumEngineVersion/Source/SupportedEngineModes.
Why: a client that diffs a DB cluster parameter group against its engine defaults, or that validates a ModifyDBClusterParameterGroup value against AllowedValues, works from the instance parameter set — so cluster parameters (aurora_binlog_*, aurora_load_from_s3_role, the Aurora-only settings) appear not to exist, and instance-only parameters appear settable at the cluster level. Paging the result walks the instance catalog, so no cluster parameter is ever reached.
Fix: the DescribeEngineDefaultClusterParameters handler — resolve the requested DBParameterGroupFamily against the CLUSTER-level engine-default catalog (a different parameter set from the instance-level one DescribeEngineDefaultParameters serves) and page its Marker over those rows.
Traces: rds-db-parameter-group-lifecycle-and-engine-defaults#task#11.

## Evidence
Cause 1 — rds-catalog-describe-source-regions#task#1, DescribeSourceRegions, expected 200 / actual 200 (cluster of 1 step):
$.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[RegionName="af-south-1"].SupportsDBInstanceAutomatedBackupsReplication value_mismatch (expected 'false', got 'true'), and the identical false->true mismatch on the rows for ap-east-1, ap-east-2, ap-northeast-3, ap-south-2, ap-southeast-3, ap-southeast-4, ap-southeast-5, ap-southeast-6, ap-southeast-7, ca-west-1, eu-central-2, eu-north-1, eu-south-1, eu-south-2, eu-west-2, eu-west-3, il-central-1, me-central-1, me-south-1, mx-central-1, sa-east-1 and us-west-2. The cluster's divergence key additionally lists $.DescribeSourceRegionsResponse.DescribeSourceRegionsResult.SourceRegions.SourceRegion[30].Endpoint as diverging. Status and error code are correct (200 both sides); the divergence is purely in the catalog row contents. divergence_key: service=rds|DescribeSourceRegions|status=200->200|keys=...SourceRegion[30].Endpoint,...SupportsDBInstanceAutomatedBackupsReplication (per region). owned_by: [] and stub_path: "".

Cause 2 — rds-db-parameter-group-lifecycle-and-engine-defaults#task#11, DescribeEngineDefaultClusterParameters, expected 200 / actual 200 (cluster of 1 step):
$...EngineDefaults.Marker value_mismatch (expected 'YXdzX2RlZmF1bHRfc2FnZW1ha2VyX3JvbGU=', got 'YXZvaWRfdGVtcG9yYWxfdXBncmFkZQ==');
$...EngineDefaults.Parameters.Parameter[0].ParameterName value_mismatch (expected 'aurora_binlog_read_buffer_size', got 'allow-suspicious-udfs');
[0].AllowedValues (expected '8192-536870912', got '0,1');
[0].ApplyType (expected 'dynamic', got 'static');
[0].DataType (expected 'integer', got 'boolean');
[0].IsModifiable (expected 'true', got 'false');
[0].MinimumEngineVersion missing (expected '5.7.mysql_aurora.2.04.5', got None);
[0].Description (expected 'Read buffer size used by master dump thread when the switch aurora_binlog_use_large_read_buffer is ON.', got 'Controls whether user-defined functions that have only an xxx symbol for the main function can be loaded');
[0].ParameterValue also diverges. The divergence key further lists Parameter[1] through Parameter[19] diverging on ParameterName, Description, DataType, ApplyType, AllowedValues, IsModifiable, ParameterValue, MinimumEngineVersion, Source and SupportedEngineModes.member — i.e. the whole page is a different parameter set. owned_by: [] and stub_path: "".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Cause 1: replay rds-catalog-describe-source-regions#task#1 and compare the SourceRegions list row by row against the recording — assert that SupportsDBInstanceAutomatedBackupsReplication is the region's own published value (false for af-south-1, ap-east-1, ap-east-2, ap-northeast-3, ap-south-2, ap-southeast-3..7, ca-west-1, eu-central-2, eu-north-1, eu-south-1, eu-south-2, eu-west-2, eu-west-3, il-central-1, me-central-1, me-south-1, mx-central-1, sa-east-1, us-west-2) rather than true on every row, and that each row's Endpoint is the region's published RDS endpoint (check list position 30 in particular).
3. Cause 2: replay rds-db-parameter-group-lifecycle-and-engine-defaults#task#11 (DescribeEngineDefaultClusterParameters for DBParameterGroupFamily aurora-mysql5.7) and check that the Parameters page is the CLUSTER-level default set — Parameter[0] aurora_binlog_read_buffer_size with DataType integer, ApplyType dynamic, AllowedValues '8192-536870912', IsModifiable true and MinimumEngineVersion '5.7.mysql_aurora.2.04.5' — not the instance-level set beginning with allow-suspicious-udfs, and that EngineDefaults.Marker names the next CLUSTER parameter row.
4. Both causes must be re-replayed and pass before this issue is closed.
