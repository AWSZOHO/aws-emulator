Issue-Source: trace-sweep-divergence
Issue-Trace: rds-engine-default-parameters-filtered-pages-by-marker
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-engine-default-parameters-filtered-pages-by-marker rds-db-parameter-group-memory-formula-value-range rds-option-group-catalog-pagination-and-input-validation
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeDBParameters|2xx->2xx|$.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters
Issue-Key: rds|DescribeOptionGroupOptions|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Related: 20261209T113110Z-rds-catalog-and-parameter-read-paths-serve-synthetic-data.md
Issue-Related: 20261212T191206Z-rds-read-only-catalog-surfaces-serve-emulator-authored.md
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 557a797f1d8a506da122dc34bb45cde56ec58584

# rds parameter and option-group queries drop the pagination marker, ignore selection filters and reword validation

> _Note: this issue was identified against the code base at commit `557a797f1d8a506da122dc34bb45cde56ec58584`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeEngineDefaultParameters

## Description
Three net-new causes on one service (rds). These are not catalog-content divergences but request-handling ones: the response envelope loses the pagination token, a parameter query ignores its selection criteria, and an input-validation refusal carries emulator-authored message text. Open issue 20261209T113110Z-rds-catalog-and-parameter-read-paths-serve-synthetic-data.md mentions the same fixture for Cause 1 but the replay reports no owner for this key, so it is filed here.

Cause 1 of 3: DescribeEngineDefaultParameters returns no EngineDefaults.Marker, so a paging client stops after one page.
AWS: Smithy: DescribeEngineDefaultParameters is @paginated with inputToken Marker, outputToken EngineDefaults.Marker, items EngineDefaults.Parameters and pageSize MaxRecords; EngineDefaults.Marker is documented as "an optional pagination token provided by a previous EngineDefaults request ... the response includes only records beyond the marker, up to the value specified by MaxRecords". The recorded first page of this filtered/limited request carries a Marker naming the next parameter (the recording's value is 'dG1wX3RhYmxlX3NpemU=', i.e. base64 of the next parameter name — that exact string is this run's value, the requirement is that a Marker is present whenever parameters remain).
Emulator: the response has no EngineDefaults.Marker member at all, and the page's parameter rows also diverge at indices 3 and 17-19.
Why: an SDK paginator or a hand-written loop terminates after the first page and silently sees only part of the engine defaults, so a client comparing a parameter group against the engine defaults concludes parameters are absent.
Fix: the DescribeEngineDefaultParameters handler's pagination — emit EngineDefaults.Marker whenever more parameters remain after MaxRecords/filters are applied (and serve the engine's rows for the page).
Traces: rds-engine-default-parameters-filtered-pages-by-marker#task#1.

Cause 2 of 3: DescribeDBParameters answers with a parameter where AWS answers an empty Parameters list.
AWS: Smithy: DescribeDBParameters takes DBParameterGroupName plus Source and Filters and returns the Parameters those criteria select. recorded behavior only for this request: after the group's innodb_buffer_pool_size has been modified to the formula value, the recorded response's Parameters element is EMPTY.
Emulator: returns one Parameter — ParameterName innodb_buffer_pool_size, ParameterValue '{DBInstanceClassMemory*3/4}', Source 'user', ApplyType 'dynamic', DataType 'integer', AllowedValues '5242880-18446744073709551615', IsModifiable 'true', ApplyMethod 'immediate' — so the list type itself diverges (expected '', got a Parameter element).
Hypothesis: the emulator ignores the request's Source/Filters selection and returns every parameter the group holds.
Why: a client that uses a parameter query as a drift check sees a modified parameter AWS does not report for that selection, and a client that treats a non-empty result as "needs reconciliation" loops forever.
Fix: the DescribeDBParameters handler's selection logic — apply the request's Source and Filters before serialising Parameters.
Traces: rds-db-parameter-group-memory-formula-value-range#task#5.

Cause 3 of 3: the DescribeOptionGroupOptions invalid-EngineName refusal carries an emulator-authored message.
AWS: the recorded refusal is HTTP 400 with the error message 'Invalid DB engine' — the whole message is fixed text, with no variable part interpolated from the request (the status and the error code already match; only the message diverges). DescribeOptionGroupOptions models EngineName as a required String, so the value check is service-side.
Emulator: answers 400 with "invalid value 'faux-db-engine' for EngineName: valid values are db2-ae, db2-ce, db2-se, mariadb, mysql, oracle-ee, oracle-ee-cdb, oracle-se2, oracle-se2-cdb, postgres, sqlserver-ee, sqlserver-se, sqlserver-ex, sqlserver-web" — text of its own authorship that echoes the rejected value and an enum list AWS does not send.
Why: a client that matches on, logs or displays the error message gets wording AWS never returns, so message-based handling and golden-output tests diverge.
Fix: the DescribeOptionGroupOptions input validation's error message — emit AWS's fixed text for the invalid-engine class.
Traces: rds-option-group-catalog-pagination-and-input-validation#task#2.

## Evidence
rds-engine-default-parameters-filtered-pages-by-marker#task#1 DescribeEngineDefaultParameters 200->200: $.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Marker expected 'dG1wX3RhYmxlX3NpemU=', got None; Parameters.Parameter[3] and [17]-[19] also diverge from the recorded page.
rds-db-parameter-group-memory-formula-value-range#task#5 DescribeDBParameters 200->200: $.DescribeDBParametersResponse.DescribeDBParametersResult.Parameters type_mismatch — expected '' (empty), got {'Parameter': {'ParameterName': 'innodb_buffer_pool_size', 'ParameterValue': '{DBInstanceClassMemory*3/4}', 'Source': 'user', 'ApplyMethod': 'immediate', ...}}.
rds-option-group-catalog-pagination-and-input-validation#task#2 DescribeOptionGroupOptions 400->400: $.ErrorResponse.Error.Message expected 'Invalid DB engine', got "invalid value 'faux-db-engine' for EngineName: valid values are db2-ae, db2-ce, db2-se, mariadb, mysql, oracle-ee, oracle-ee-cdb, oracle-se2, oracle-se2-cdb, postgres, sqlserver-ee, sqlserver-se, sqlserver-ex, sqlserver-web".

## Steps to Reproduce
Replay rds-engine-default-parameters-filtered-pages-by-marker#task#1 and check the first page for EngineDefaults.Marker; replay rds-db-parameter-group-memory-formula-value-range#task#5 and check that the Parameters list is empty for that Source/Filters selection; replay rds-option-group-catalog-pagination-and-input-validation#task#2 with an unknown EngineName and compare the 400 message against 'Invalid DB engine'.
