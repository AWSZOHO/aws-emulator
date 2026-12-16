Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: neptune.copy-db-cluster-parameter-group-onto-existing-name-rejected
Issue-Shape-Id: com.amazonaws.neptune#AmazonRDSv19
Issue-Key: neptune|ModifyDBClusterParameterGroup|InvalidParameterValue
Issue-Finder-Service: com.amazonaws.neptune#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.neptune#AmazonRDSv19
Issue-Commit: 6d4c35c43d6f71f4dc2645834fc26d3fd9836e27

# neptune: ModifyDBClusterParameterGroup refuses neptune1.4 cluster parameters the family actually publishes ("Could not find parameter with name: neptune_slow_query_log_threshold")

> _Note: this issue was identified against the code base at commit `6d4c35c43d6f71f4dc2645834fc26d3fd9836e27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyDBClusterParameterGroup

## Description
REOPENS 20261029T174713Z-neptune-parameter-group-and-event-subscription-handlers-skip.md: its fix left the call refused.

That issue's Cause 1 added the name-existence gate on ModifyDBClusterParameterGroup (the 'Could not find parameter with name: <name>' refusal). The gate is now in place, but the DB-cluster parameter catalog it checks against for family neptune1.4 does not carry the family's full parameter set, so a modify naming a parameter AWS accepts is refused instead of applied. THIS ISSUE HAS 1 CAUSE.

Cause 1 of 1: a valid neptune1.4 cluster parameter name is rejected as unknown.
AWS: Smithy ModifyDBClusterParameterGroup (com.amazonaws.neptune#AmazonRDSv19) takes DBClusterParameterGroupName (required) and Parameters (required, ParametersList); its modelled errors are only DBParameterGroupNotFoundFault (404) and InvalidDBParameterGroupStateFault (400) — the unknown-name refusal is a service-common query error, so this is recorded behavior for that class: AWS answers HTTP 400 / Error.Code 'InvalidParameterValue' with Message "Could not find parameter with name: <name>" (fixed text "Could not find parameter with name: ", variable part the ParameterName from the request) ONLY for a name the group's DBParameterGroupFamily does not define. For family neptune1.4 the cluster parameter set includes the slow-query-log parameters (neptune_enable_slow_query_log, neptune_slow_query_log_threshold) and the streams parameters (e.g. neptune_streams_expiry_days, whose catalog AllowedValues the already-fixed issue 20261029T181536Z cites as 1-90) alongside neptune_query_timeout, so a modify naming one of them succeeds with HTTP 200 and a DBClusterParameterGroupNameMessage body, and DescribeDBClusterParameters(Source='user') then reports the value.
Emulator: the modify is refused — HTTP 400, Error.Code 'InvalidParameterValue', Message "Could not find parameter with name: neptune_slow_query_log_threshold" — so the check cannot even set up the two user values it needs before exercising CopyDBClusterParameterGroup onto an existing target name (the refusal surfaces as a botocore ClientError before CopyDBClusterParameterGroup is ever called, so its DBParameterGroupAlreadyExists path is also unreachable).
Why: a client tuning a Neptune cluster parameter group is told a parameter the engine documents does not exist. Every configuration path that touches anything beyond the handful of names the emulator's catalog knows fails with a false 'unknown parameter' error, and the whole copy/compare workflow built on top of user-set parameters is unreachable.
Fix: the Neptune crate's DB-cluster parameter catalog (the family -> parameter table DescribeDBClusterParameters / DescribeEngineDefaultClusterParameters and the ModifyDBClusterParameterGroup name-existence gate share) must carry the full neptune1.4 cluster parameter set, so the gate refuses only names the family really lacks.
Traces: neptune.copy-db-cluster-parameter-group-onto-existing-name-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1, check neptune.copy-db-cluster-parameter-group-onto-existing-name-rejected (verdict: error).

Setup: CreateDBClusterParameterGroup(DBParameterGroupFamily='neptune1.4'), then the check sets two user values on that group before copying it.

Failing call: ModifyDBClusterParameterGroup(DBClusterParameterGroupName=<group>, Parameters=[{ParameterName:'neptune_slow_query_log_threshold', ...}])
  Expected: HTTP 200, body {'DBClusterParameterGroupName': '<group>'}; the value then reported by DescribeDBClusterParameters(Source='user').
  Actual: botocore.exceptions.ClientError: An error occurred (InvalidParameterValue) when calling the ModifyDBClusterParameterGroup operation: Could not find parameter with name: neptune_slow_query_log_threshold

The check never reaches CopyDBClusterParameterGroup, so its DBParameterGroupAlreadyExists refusal was not exercised at all.

## Steps to Reproduce
1. Boot the emulator and point a botocore 'neptune' client at it.
2. CreateDBClusterParameterGroup(DBClusterParameterGroupName='probe-cpg', DBParameterGroupFamily='neptune1.4', Description='probe').
3. ModifyDBClusterParameterGroup(DBClusterParameterGroupName='probe-cpg', Parameters=[{'ParameterName':'neptune_slow_query_log_threshold','ParameterValue':'5000','ApplyMethod':'pending-reboot'}]).
   Observed: HTTP 400 InvalidParameterValue "Could not find parameter with name: neptune_slow_query_log_threshold". Expected: HTTP 200.
4. Repeat with 'neptune_streams_expiry_days' — also expected to be accepted.
5. DescribeDBClusterParameters(DBClusterParameterGroupName='probe-cpg', Source='user') must then list both values.
Or replay the behavioral check: neptune.copy-db-cluster-parameter-group-onto-existing-name-rejected.
