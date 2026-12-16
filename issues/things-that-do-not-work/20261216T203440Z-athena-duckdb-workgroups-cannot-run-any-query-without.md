Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena.duckdb-column-types-match-typeof-and-values-are-duckdb-text athena.duckdb-every-value-is-a-string-across-header-counted-pages athena.duckdb-result-stream-decodes-typed-columns-and-resumes-by-range athena.duckdb-result-stream-own-bucket-results-rejected athena.duckdb-select-data-manifest-read-rejected athena.duckdb-varchar-with-commas-quotes-and-newline-returned-unquoted athena.create-view-naming-a-column-the-table-lacks-rejected athena.integer-partition-projection-custom-template-serves-the-one-object
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena.create-view-naming-a-column-the-table-lacks-rejected|run#14|AssertionError|assert status["State"] == "FAILED", f"the view over a missing column ended {status['State']!r}"
Issue-Key: athena.integer-partition-projection-custom-template-serves-the-one-object|run#11|AssertionError|assert _rows(athena, everything) == [
Issue-Related: 20261216T203440Z-athena-the-query-engine-rejects-or-mis-evaluates.md
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: cb2cb644624ce3019c8f7e040d04c430faaf701d

# athena: DuckDB workgroups cannot run any query without an output location, CREATE VIEW over a missing column is admitted, and integer partition projection serves no rows (3 causes)

> _Note: this issue was identified against the code base at commit `cb2cb644624ce3019c8f7e040d04c430faaf701d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQueryExecution

## Description
Three net-new root causes in query submission and planning.

Cause 1 of 3: a DuckDB-engine workgroup is unusable because StartQueryExecution demands an output location.
AWS: a workgroup created with Configuration.EngineVersion.SelectedEngineVersion='DuckDB' serves its results through Athena managed query results, so a query needs no ResultConfiguration.OutputLocation; StartQueryExecution is accepted and the results are read with GetQueryResults / GetQueryResultsStream (docs: Athena DuckDB query results).
Emulator: every StartQueryExecution against such a workgroup is refused HTTP 400 InvalidRequestException 'No output location provided. You did not provide an output location for  your query results. Either specify an S3 bucket location or enable Athena managed query results in your workgroup settings.' — the emulator does not treat the DuckDB engine selection as implying managed results. (That message's double space after 'for' is reproduced as AWS words it; the defect is that it is raised at all.)
Why: the entire DuckDB engine surface — typed columns, result streaming, CSV quoting, manifests — is unreachable; six checks cannot get past their first query.
Fix: the workgroup-configuration resolution used by StartQueryExecution (DuckDB engine implies managed query results) .
Traces: athena.duckdb-column-types-match-typeof-and-values-are-duckdb-text, athena.duckdb-every-value-is-a-string-across-header-counted-pages, athena.duckdb-result-stream-decodes-typed-columns-and-resumes-by-range, athena.duckdb-result-stream-own-bucket-results-rejected, athena.duckdb-select-data-manifest-read-rejected, athena.duckdb-varchar-with-commas-quotes-and-newline-returned-unquoted

Cause 2 of 3: CREATE VIEW naming a column the table lacks succeeds.
AWS: the view body is analysed against the catalog, so CREATE VIEW coded AS SELECT uid, region_code FROM base where base has no region_code fails as a user error with StateChangeReason "line <line>:<col>: Column '<name>' cannot be resolved" (fixed text around the column name and the statement position), and SHOW VIEWS does not list it. After ALTER TABLE base ADD COLUMNS (region_code string) the identical statement succeeds.
Emulator: the query ended SUCCEEDED and the unresolvable view was registered.
Why: a broken view is stored and only fails later, at read time, for every consumer.
Fix: the CREATE VIEW analysis in the DDL handler.
Traces: athena.create-view-naming-a-column-the-table-lacks-rejected

Cause 3 of 3: integer partition projection with a custom storage.location.template matches nothing.
AWS: with projection.enabled=true, projection.<col>.type=integer, .range, .digits and storage.location.template='s3://<bucket>/proj/${year}/${month}/${day}/', an unfiltered SELECT enumerates the projected partitions, reads the one object under proj/2026/12/08/ and returns its row (scanning exactly that object); a filter on a non-existent day returns no rows and scans 0 bytes; SHOW PARTITIONS lists nothing because no partition is registered.
Emulator: the unfiltered SELECT SUCCEEDED but returned only the header row [['uid','year','month','day']] — no partition is projected, so no object is read.
Why: every projection-only table (the common Firehose/log layout) reads as empty.
Fix: the partition-projection planner (integer type, digits padding and storage.location.template expansion).
Traces: athena.integer-partition-projection-custom-template-serves-the-one-object

## Evidence
1. expected StartQueryExecution accepted on a DuckDB workgroup with no ResultConfiguration | got botocore.errorfactory.InvalidRequestException: 'No output location provided. You did not provide an output location for  your query results. Either specify an S3 bucket location or enable Athena managed query results in your workgroup settings.' (6 checks, all at their first query).
2. expected State FAILED with "line 1:34: Column 'region_code' cannot be resolved" and SHOW VIEWS == ['plain'] | got State 'SUCCEEDED' and the view registered.
3. expected rows [['uid','year','month','day'], ['proj-row-1','2026','12','08']] with DataScannedInBytes == len(object) | got [['uid','year','month','day']] only.

## Steps to Reproduce
1. CreateWorkGroup(Name=W, Configuration={'EngineVersion': {'SelectedEngineVersion': 'DuckDB'}, 'PublishCloudWatchMetricsEnabled': False}) with no ResultConfiguration; StartQueryExecution(QueryString="SELECT CAST(7 AS INTEGER) AS whole", WorkGroup=W).
2. CREATE EXTERNAL TABLE base (uid string) LOCATION 's3://<bucket>/base/'; then CREATE VIEW coded AS SELECT uid, region_code FROM base.
3. CREATE EXTERNAL TABLE events (uid string) PARTITIONED BY (year string, month string, day string) LOCATION 's3://<bucket>/proj/' TBLPROPERTIES ('projection.enabled'='true','projection.year.type'='integer','projection.year.range'='2026,2026','projection.month.type'='integer','projection.month.range'='1,12','projection.month.digits'='2','projection.day.type'='integer','projection.day.range'='1,31','projection.day.digits'='2','storage.location.template'='s3://<bucket>/proj/${year}/${month}/${day}/') with one object under proj/2026/12/08/; then SELECT uid, year, month, day FROM events.
