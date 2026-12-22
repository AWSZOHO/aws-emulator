Issue-Source: trace-sweep-divergence
Issue-Trace: athena-create-workgroup-classification-name-length-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-create-workgroup-classification-name-length-bounds athena-update-work-group-description-length-edge athena-update-work-group-refuses-name-outside-pattern athena-update-work-group-state-outside-enum athena-catalog-list-engine-versions athena-query-runtime-statistics-after-success list-table-metadata-expression-length-boundary
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|GetWorkGroup|2xx->2xx|$.WorkGroup.Configuration.ResultConfiguration
Issue-Key: athena|ListEngineVersions|2xx->2xx|$.EngineVersions[*]
Issue-Key: athena|GetQueryRuntimeStatistics|2xx->2xx|$.QueryRuntimeStatistics.OutputStage.InputBytes
Issue-Key: athena|GetQueryRuntimeStatistics|2xx->2xx|$.QueryRuntimeStatistics.OutputStage.InputRows
Issue-Key: athena|GetQueryRuntimeStatistics|2xx->2xx|$.QueryRuntimeStatistics.OutputStage.OutputBytes
Issue-Key: athena|GetQueryRuntimeStatistics|2xx->2xx|$.QueryRuntimeStatistics.OutputStage.QueryStagePlan
Issue-Key: athena|GetQueryRuntimeStatistics|2xx->2xx|$.QueryRuntimeStatistics.OutputStage.SubStages
Issue-Key: athena|GetQueryRuntimeStatistics|2xx->2xx|$.QueryRuntimeStatistics.Rows.OutputBytes
Issue-Key: athena|ListTableMetadata|2xx->2xx|$.TableMetadataList[*].Parameters
Issue-Key: athena|ListTableMetadata|2xx->2xx|$.TableMetadataList[*]
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 010d2af7ae1110510c581d4d84df721f692c88cb

# athena: read responses omit empty maps and structures, list a wrong engine version and drop query-stage statistics

> _Note: this issue was identified against the code base at commit `010d2af7ae1110510c581d4d84df721f692c88cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkGroup

## Description
Five net-new causes in which an operation answers 200 but the serialized body differs from AWS's: three members AWS always serializes are absent, one catalog entry is wrong, and one listing is empty.

Cause 1 of 5: GetWorkGroup omits WorkGroup.Configuration.ResultConfiguration when it is empty.
AWS (Smithy: WorkGroup.Configuration targets WorkGroupConfiguration whose ResultConfiguration member targets the ResultConfiguration structure): for a workgroup created without any result configuration, the member is still serialized, as an empty object {}.
Emulator: the member is absent from Configuration entirely (null).
Why: an SDK client that dereferences Configuration.ResultConfiguration (to read or to merge an output location) gets a null where AWS gives an empty structure, so it takes the "no configuration object" path instead of the "configured but empty" one.
Fix: GetWorkGroup's serializer / the workgroup state's configuration projection — serialize an empty ResultConfiguration rather than skipping it.
Traces: athena-create-workgroup-classification-name-length-bounds#task#2, athena-create-workgroup-classification-name-length-bounds#task#5, athena-update-work-group-description-length-edge#task#4, athena-update-work-group-refuses-name-outside-pattern#task#4, athena-update-work-group-state-outside-enum#task#4

Cause 2 of 5: ListEngineVersions serves the wrong entry in the engine-version catalog.
AWS (recorded behavior; Smithy's EngineVersion structure models only SelectedEngineVersion/EffectiveEngineVersion, so the Category member is recorded-only): the catalog contains an entry whose Category is 'SparkSQL' with SelectedEngineVersion 'DuckDB' and no EffectiveEngineVersion.
Emulator: at that position in EngineVersions it serves Category 'Spark' with SelectedEngineVersion 'PySpark engine version 3'; the SparkSQL/DuckDB entry is not served.
Why: clients choose an engine version from this list; a version AWS advertises cannot be selected, and the Category a client filters on is wrong.
Fix: the static engine-version catalog behind ListEngineVersions (membership and order).
Traces: athena-catalog-list-engine-versions#task#1

Cause 3 of 5: GetQueryRuntimeStatistics returns a hollow OutputStage.
AWS (Smithy: QueryRuntimeStatistics.OutputStage targets QueryStage with InputBytes/InputRows/OutputBytes/OutputRows, QueryStagePlan targeting QueryStagePlanNode (Name/Identifier/Children) and SubStages targeting QueryStages): after a successful query the output stage reports the bytes and rows actually fed into and written out of it, carries a QueryStagePlan node tree, and serializes SubStages (an empty list when the stage has none); QueryRuntimeStatistics.Rows.OutputBytes equals the bytes of the result set.
Emulator: OutputStage.InputBytes and InputRows are 0, OutputBytes (and Rows.OutputBytes) disagree with the result actually produced, and QueryStagePlan and SubStages are absent.
Why: this operation exists to expose per-stage statistics; a client reading the plan or the stage inputs gets zeros and nulls, so cost/plan tooling sees a query that read nothing.
Fix: the query-execution state's runtime-statistics collection and GetQueryRuntimeStatistics' serializer (populate stage input/output counters, build the stage plan node, always serialize SubStages).
Traces: athena-query-runtime-statistics-after-success#task#4

Cause 4 of 5: ListTableMetadata omits TableMetadata.Parameters when the table has no properties.
AWS (Smithy: TableMetadata.Parameters targets ParametersMap): the member is serialized as an empty map {} for a table with no table properties.
Emulator: the member is absent (null).
Why: same empty-vs-absent confusion as Cause 1 — a client iterating table properties must special-case null where AWS guarantees a map.
Fix: the TableMetadata serializer used by ListTableMetadata/GetTableMetadata.
Traces: list-table-metadata-expression-length-boundary#task#4

Cause 5 of 5: ListTableMetadata returns an empty TableMetadataList where AWS lists the database's tables.
AWS (Smithy: ListTableMetadata.Expression targets ExpressionString @length 0..256, output TableMetadataList): the recorded call at the expression-length boundary returns both tables of the database, each with Name and an empty Parameters map.
Emulator: TableMetadataList is empty — no element at index 0 or 1.
Why: a metadata listing that matches nothing makes every table in the catalog invisible to a client at that boundary, which is a data-loss-shaped failure, not a cosmetic one.
Fix: ListTableMetadata's expression filtering / catalog lookup in the handler.
Traces: list-table-metadata-expression-length-boundary#task#6

## Evidence
1. GetWorkGroup (5 steps in the cluster): expected $.WorkGroup.Configuration.ResultConfiguration == {} | got None.
2. ListEngineVersions athena-catalog-list-engine-versions#task#1: expected $.EngineVersions[3] == {'Category': 'SparkSQL', 'SelectedEngineVersion': 'DuckDB', 'EffectiveEngineVersion': None} | got {'Category': 'Spark', 'SelectedEngineVersion': 'PySpark engine version 3'}.
3. GetQueryRuntimeStatistics athena-query-runtime-statistics-after-success#task#4: OutputStage.InputBytes expected 30 got 0; OutputStage.InputRows expected 3 got 0; OutputStage.OutputBytes expected 30 got 24; Rows.OutputBytes expected 30 got 24; OutputStage.QueryStagePlan expected a node tree ({'Name': 'Output', 'Identifier': '{"columnNames":"[n, doubled]"}', 'Children': [{'Name': 'Values', 'Identifier': '{}', 'Children': []}]}) got None; OutputStage.SubStages expected [] got None.
4. ListTableMetadata list-table-metadata-expression-length-boundary#task#4: expected $.TableMetadataList[0].Parameters == {} | got None.
5. ListTableMetadata list-table-metadata-expression-length-boundary#task#6: expected two elements (both with Name and Parameters {}) | got an empty list. All five answered 200; only the bodies diverge.

## Steps to Reproduce
1. CreateWorkGroup(<name>) with no ResultConfiguration, then GetWorkGroup(<name>) and inspect WorkGroup.Configuration.ResultConfiguration.
2. ListEngineVersions() and compare the entries (category and selected version) with the recorded catalog.
3. StartQueryExecution of a small SELECT, wait for SUCCEEDED, then GetQueryRuntimeStatistics(QueryExecutionId) and inspect OutputStage (InputBytes/InputRows/OutputBytes, QueryStagePlan, SubStages) and Rows.OutputBytes.
4. Create two tables in a database, then ListTableMetadata(CatalogName, DatabaseName, Expression=<256-character boundary expression>) and inspect TableMetadataList and each element's Parameters.
