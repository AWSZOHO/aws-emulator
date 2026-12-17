Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs__rds.aurora-mysql-cluster-log-export-of-foreign-log-type-rejected
Issue-Key: logs__rds.aurora-mysql-cluster-log-export-of-foreign-log-type-rejected|_refusal#14|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.rds#AmazonRDSv19
Issue-Commit: ac99f90b8f7e21ade2b771a3e552926632cf4b6c

# logs__rds: CreateDBCluster and ModifyDBCluster accept a CloudWatch log type the engine does not have, so an aurora-mysql cluster is created exporting 'postgresql' (1 cause)

> _Note: this issue was identified against the code base at commit `ac99f90b8f7e21ade2b771a3e552926632cf4b6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBCluster

## Description
Cause 1 of 1: EnableCloudwatchLogsExports / CloudwatchLogsExportConfiguration are not validated against the cluster's engine and engine version.
AWS: recorded behavior only (EnableCloudwatchLogsExports targets LogTypeList, an unconstrained string list in the Smithy model, so the per-engine set is not expressible there). CreateDBCluster for aurora-mysql exporting a log type that engine does not have is refused with code 'InvalidParameterCombination' and a message whose fixed text is "You cannot use the log types '<log-type>' with engine version <engine-version>. For supported log types, see the documentation." — the log type comes from the request and the engine version from the resolved cluster, and the refused request creates no cluster and no /aws/rds/cluster/<id>/ log group. The same refusal is made by ModifyDBCluster(CloudwatchLogsExportConfiguration={'EnableLogTypes': [<foreign type>]}), leaving EnabledCloudwatchLogsExports unchanged. A request naming only MySQL log types ('error', 'slowquery') is accepted.
Emulator: CreateDBCluster succeeds. It returns a DBCluster envelope for an aurora-mysql cluster with EnabledCloudwatchLogsExports ['error', 'postgresql'] — a PostgreSQL log type recorded on a MySQL engine.
Why: a client that asks for a log type by mistake (or from a template shared between engines) is told the export is configured and then waits forever for a log group and log events that can never appear, with no refusal to key on. The negative class AWS defines for this surface is unreachable, and the cluster's own EnabledCloudwatchLogsExports becomes a list of things that do not exist.
Fix: the log-export validation shared by the CreateDBCluster and ModifyDBCluster handlers — intersect the requested log types with the set the resolved engine/engine version supports, and raise InvalidParameterCombination with that message before any state change or log-group creation.
Traces: logs__rds.aurora-mysql-cluster-log-export-of-foreign-log-type-rejected.

## Evidence
logs__rds.aurora-mysql-cluster-log-export-of-foreign-log-type-rejected — AssertionError: expected a refusal, but the call succeeded: {'DBCluster': {'DBClusterIdentifier': 'sim2real-xsvc-amref-a1d1859d7070', 'Engine': 'aurora-mysql', 'EngineVersion': '8.0.mysql_aurora.3.10.3', 'EnabledCloudwatchLogsExports': ['error', 'postgresql'], 'Status': 'creating', ...}}.

Expected: code 'InvalidParameterCombination' and a message beginning "You cannot use the log types 'postgresql' with engine version " and ending '. For supported log types, see the documentation.' — with the cluster absent afterwards and no log groups under /aws/rds/cluster/<id>/. The same refusal is expected from ModifyDBCluster(CloudwatchLogsExportConfiguration={'EnableLogTypes': ['postgresql']}) on an aurora-mysql cluster already exporting ['error'].

## Steps to Reproduce
1. Read the default aurora-mysql engine version via DescribeDBEngineVersions(Engine='aurora-mysql', DefaultOnly=True).
2. Call CreateDBCluster(Engine='aurora-mysql', EngineVersion=<that version>, EnableCloudwatchLogsExports=['error', 'postgresql'], ...).
3. Observe a 200 whose DBCluster reports EnabledCloudwatchLogsExports ['error', 'postgresql'], instead of InvalidParameterCombination "You cannot use the log types 'postgresql' with engine version <version>. For supported log types, see the documentation."
4. Create the same cluster with EnableCloudwatchLogsExports=['error'], wait for 'available', then call ModifyDBCluster(CloudwatchLogsExportConfiguration={'EnableLogTypes': ['postgresql']}, ApplyImmediately=True) — also accepted.
