Issue-Source: trace-sweep-divergence
Issue-Trace: rds-postgres18-log-connections-list-parameter-values
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-postgres18-log-connections-list-parameter-values
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Parameters.Parameter.AllowedValues
Issue-Key: rds|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Parameters.Parameter.DataType
Issue-Key: rds|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Parameters.Parameter.Description
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter.AllowedValues
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter.DataType
Issue-Key: rds|ModifyDBParameterGroup|2xx->4xx|$.ModifyDBParameterGroupResponse
Issue-Key: rds|ModifyDBParameterGroup|2xx->4xx|status
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters.Parameter.ParameterValue
Issue-Key: rds|ModifyDBParameterGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Related: 20261214T003459Z-rds-reserved-db-instance-offering-and-parameter-catalogs.md
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# rds: the postgres log_connections parameter is served as a boolean instead of the list AWS publishes

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyDBParameterGroup

## Description
6 causes with one root: the emulator's parameter catalog still describes postgres 'log_connections' with its pre-18 boolean definition, so its metadata, its validation, its accepted values and its refusal message all diverge from the list-typed parameter AWS now publishes.

Cause 1 of 6: DescribeEngineDefaultParameters reports log_connections as a boolean.
AWS: Smithy: DescribeEngineDefaultParameters -> DescribeEngineDefaultParametersResult{EngineDefaults{Parameters}}, no modeled errors; parameter metadata is recorded behavior only. The recording shows log_connections with DataType 'list', AllowedValues 'receipt, authentication, authorization, setup_durations, all' and Description 'Logs specified aspects of connection establishment and setup'. Those three member values are the requirement for this parameter in the postgres 18 family.
Emulator: serves DataType 'boolean', AllowedValues '0,1' and Description 'Logs each successful connection.'.
Why: a client that reads parameter metadata to build an editor or to validate before submitting offers an on/off toggle, and rejects every legal value of the parameter.
Fix: the engine-default parameter catalog behind DescribeEngineDefaultParameters for the postgres 18 family.
Traces: rds-postgres18-log-connections-list-parameter-values#task#2.

Cause 2 of 6: DescribeDBParameters repeats the stale boolean metadata.
AWS: as cause 1 — the per-group read reports the same DataType/AllowedValues/Description as the engine default until the value is overridden.
Emulator: DescribeDBParameters serves DataType 'boolean', AllowedValues '0,1', Description 'Logs each successful connection.'.
Why: the group view disagrees with AWS the same way, so neither read can be used to discover legal values.
Fix: shared parameter-metadata source used by the DescribeDBParameters handler.
Traces: rds-postgres18-log-connections-list-parameter-values#task#3.

Cause 3 of 6: ModifyDBParameterGroup refuses a legal list value.
AWS: Smithy: ModifyDBParameterGroup -> DBParameterGroupNameMessage{DBParameterGroupName}, modeled errors only DBParameterGroupNotFoundFault (404) and InvalidDBParameterGroupStateFault (400) — a legal value is not refusable. The recording shows setting log_connections to a comma-separated subset of the allowed values answering 200 with ModifyDBParameterGroupResult.DBParameterGroupName echoing the requested group name.
Emulator: answers 400 with no ModifyDBParameterGroupResponse envelope.
Why: the parameter simply cannot be configured — a client applying the documented list form of log_connections gets a hard validation failure for a request AWS accepts.
Fix: the ModifyDBParameterGroup handler's per-parameter value validation, which must branch on the catalog's DataType.
Traces: rds-postgres18-log-connections-list-parameter-values#task#4.

Cause 4 of 6: DescribeDBParameters reports no user-source parameters after a successful modify.
AWS: recorded behavior only. After the modify, DescribeDBParameters filtered to Source=user returns Parameters containing the log_connections row with Source 'user', ApplyMethod 'immediate', ParameterValue set to the submitted list, and the list metadata (DataType 'list', AllowedValues 'receipt, authentication, authorization, setup_durations, all').
Emulator: returns an empty Parameters element.
Why: a client reading back its own override sees nothing applied and cannot confirm or diff its configuration.
Fix: the DescribeDBParameters handler's Source=user projection over parameter-group state (downstream of cause 3; re-replay after fixing it).
Traces: rds-postgres18-log-connections-list-parameter-values#task#5.

Cause 5 of 6: the read-back value is coerced to a boolean.
AWS: recorded behavior only — after setting log_connections to 'all', DescribeDBParameters reports ParameterValue 'all' with the list metadata.
Emulator: reports ParameterValue '1' with DataType 'boolean', AllowedValues '0,1' and Description 'Logs each successful connection.'.
Why: the stored configuration is silently rewritten, so what the client reads back is not what it wrote and a converging config loop never converges.
Fix: the parameter-value store/serializer must keep the submitted string for non-boolean parameters rather than normalizing to 0/1.
Traces: rds-postgres18-log-connections-list-parameter-values#task#9.

Cause 6 of 6: the invalid-value refusal is worded as a boolean refusal.
AWS: recorded behavior only (no modeled error covers an out-of-range parameter value; the recording shows HTTP 400 with ErrorResponse.Error.Code 'InvalidParameterValue'). The message's fixed text is 'Invalid parameter value: <value> for: <ParameterName> allowed values are: <AllowedValues>' — the rejected value, the parameter name and the allowed-value list come from the request and the parameter catalog.
Emulator: answers 400 with the message 'Invalid boolean value: <value>', naming no parameter and no allowed-value set.
Why: a client parsing or surfacing the refusal cannot tell which parameter or which values were at fault, and the text contradicts the published type of the parameter.
Fix: the ModifyDBParameterGroup validation error construction, which must emit the parameter-scoped message from the catalog's AllowedValues.
Traces: rds-postgres18-log-connections-list-parameter-values#task#10.

## Evidence
Fixture rds-postgres18-log-connections-list-parameter-values.

task#2 DescribeEngineDefaultParameters 200/200 — Parameter.AllowedValues expected 'receipt, authentication, authorization, setup_durations, all', got '0,1'; Parameter.DataType expected 'list', got 'boolean'; Parameter.Description expected 'Logs specified aspects of connection establishment and setup', got 'Logs each successful connection.'.

task#3 DescribeDBParameters 200/200 — identical three-member divergence.

task#4 (and task#6) ModifyDBParameterGroup — expected status 200 with $.ModifyDBParameterGroupResponse.ModifyDBParameterGroupResult.DBParameterGroupName; got status 400 and no ModifyDBParameterGroupResponse.

task#5 (and task#7) DescribeDBParameters 200/200 — Parameters expected {'Parameter': {'ParameterName': 'log_connections', 'ParameterValue': 'receipt,authentication,authorization', 'Source': 'user', 'ApplyMethod': 'immediate', 'DataType': 'list', 'AllowedValues': 'receipt, authentication, authorization, setup_durations, all', 'ApplyType': 'dynamic', 'IsModifiable': 'true', 'Description': 'Logs specified aspects of connection establishment and setup'}}; got '' (empty).

task#9 (and task#11) DescribeDBParameters 200/200 — ParameterValue expected 'all', got '1', plus the same DataType/AllowedValues/Description divergence.

task#10 ModifyDBParameterGroup 400/400 — $.ErrorResponse.Error.Message expected 'Invalid parameter value: sessions for: log_connections allowed values are: receipt, authentication, authorization, setup_durations, all', got 'Invalid boolean value: receipt,sessions'.

## Steps to Reproduce
1. Replay fixture rds-postgres18-log-connections-list-parameter-values.
2. task#2 / task#3: read log_connections metadata via DescribeEngineDefaultParameters and DescribeDBParameters for a postgres 18 parameter group — observe DataType 'boolean' / AllowedValues '0,1'.
3. task#4: ModifyDBParameterGroup setting log_connections to 'receipt,authentication,authorization' — observe HTTP 400.
4. task#5: DescribeDBParameters with Source=user — observe an empty Parameters element.
5. task#9: after setting log_connections to 'all', DescribeDBParameters — observe ParameterValue '1'.
6. task#10: ModifyDBParameterGroup with an illegal member ('receipt,sessions') — observe the message 'Invalid boolean value: receipt,sessions'.
