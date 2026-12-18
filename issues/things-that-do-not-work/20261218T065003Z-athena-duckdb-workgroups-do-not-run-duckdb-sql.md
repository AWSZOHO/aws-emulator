Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena.duckdb-column-types-match-typeof-and-values-are-duckdb-text athena.duckdb-every-value-is-a-string-across-header-counted-pages athena.duckdb-varchar-with-commas-quotes-and-newline-returned-unquoted athena.duckdb-result-stream-decodes-typed-columns-and-resumes-by-range athena.duckdb-result-stream-own-bucket-results-rejected
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena.duckdb-column-types-match-typeof-and-values-are-duckdb-text|_one_row#5|AssertionError|assert execution["Status"]["State"] == "SUCCEEDED", (
Issue-Key: athena.duckdb-every-value-is-a-string-across-header-counted-pages|run#8|AssertionError|assert execution["Status"]["State"] == "SUCCEEDED", (
Issue-Key: athena.duckdb-varchar-with-commas-quotes-and-newline-returned-unquoted|run#11|AssertionError|assert types == [("k", "INTEGER"), ("s", "VARCHAR"), ("n", "BIGINT"), ("comma_at", "BIGINT")], (
Issue-Key: athena.duckdb-result-stream-decodes-typed-columns-and-resumes-by-range|run#20|AssertionError|assert types == ["int32", "string", "decimal128(4, 2)", "date32[day]"], (
Issue-Key: athena.duckdb-result-stream-own-bucket-results-rejected|_refusal#25|AssertionError|raise AssertionError(f"expected a refusal, but the call returned {result!r}")
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 2efd6b77cb31a504d476d4847c3c04cda3a3c636

# athena: DuckDB workgroups do not run DuckDB SQL, report Trino type names, stream untyped Arrow, and never refuse streaming of own-bucket results (4 causes)

> _Note: this issue was identified against the code base at commit `2efd6b77cb31a504d476d4847c3c04cda3a3c636`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueryResults

## Description
Four net-new root causes, all in the DuckDB query engine path of the Athena emulator (workgroups created with Configuration.EngineVersion.SelectedEngineVersion = "DuckDB"). No open issue covers the DuckDB engine (list_existing_issues query='duckdb' returns nothing); the open issue 20261216T203440Z-athena-refusal-and-query-failure-messages-are-emulator.md covers Trino-engine refusal wording only, not these.

Cause 1 of 4: a query submitted to a DuckDB workgroup is parsed and executed by the Athena/Trino SQL path instead of DuckDB, so DuckDB-only syntax fails.
AWS: on a DuckDB workgroup Athena runs the statement with the DuckDB dialect (reference in the check: https://docs.aws.amazon.com/athena/latest/ug/duckdb-data-types.html). DuckDB struct literals ({'a': 1, 'b': 'x'}), MAP {'k': 1} and the range(a, b) table function are valid there, and StartQueryExecution/GetQueryExecution report Status.State = SUCCEEDED. Smithy says nothing about dialects (recorded behavior only: the check asserts SUCCEEDED for both statements).
Emulator: both statements end FAILED. For the struct/map statement Status.StateChangeReason is 'unrecognized token: "{" in SELECT whole, typeof(whole) AS whole_type, ... FROM (SELECT CAST(__athena_cast_argument('INT', 7) AS INTEGER) AS whole, ... __athena_temporal_literal('date', '2026-11-01') AS day, ...' — the message also leaks the emulator's internal rewrite helpers __athena_cast_argument / __athena_temporal_literal into a client-visible reason, which AWS never emits. For the range() statement Status is FAILED with StateChangeReason/AthenaError.ErrorMessage "TABLE_NOT_FOUND: line 1:287: Table 'awsdatacatalog.default.range' does not exist" (ErrorCategory 2, ErrorType 1301) — a Trino-catalog resolution error, proving the DuckDB workgroup was executed by the Hive/Trino engine. The fixed text here is the error-class prefix ('TABLE_NOT_FOUND: line <line>:<col>: Table '<catalog>.<schema>.<name>' does not exist'); the catalog/schema/name and the leaked helper names are values from the request and the emulator's own rewriting.
Why: a client that targets a DuckDB workgroup cannot run any DuckDB-dialect statement — every struct/map literal and every DuckDB table function comes back as a failed query, and the failure reason exposes emulator internals rather than an AWS error.
Fix: the StartQueryExecution/query-execution engine dispatch for workgroups whose EngineVersion is DuckDB (the query planner/executor selection and its SQL rewriting layer), not the serializer.
Traces: athena.duckdb-column-types-match-typeof-and-values-are-duckdb-text, athena.duckdb-every-value-is-a-string-across-header-counted-pages.

Cause 2 of 4: ColumnInfo.Type for a DuckDB query carries lowercase Trino type names and the wrong widths.
AWS: on a DuckDB workgroup each ResultSetMetadata.ColumnInfo.Type is the DuckDB type name that typeof() reports for that column — uppercase names such as INTEGER, VARCHAR, BIGINT, DECIMAL(10,2), BOOLEAN, DOUBLE, DATE, and the BIGINT that DuckDB gives a string-length expression. Smithy: ColumnInfo.Type is a required String documented as "The data type of the column" (no enumeration, so the value is recorded behavior).
Emulator: GetQueryResults returns the Trino-style lowercase names and the wrong integer width: column names/types came back as [('k', 'integer'), ('s', 'varchar'), ('n', 'integer'), ('comma_at', 'bigint')] where AWS reports [('k', 'INTEGER'), ('s', 'VARCHAR'), ('n', 'BIGINT'), ('comma_at', 'BIGINT')].
Why: a client that switches on ColumnInfo.Type to decode a DuckDB result (or compares it with typeof() in the same row) mis-types every column — case alone breaks exact matches, and an INTEGER where BIGINT is expected truncates.
Fix: the result-metadata construction for DuckDB-engine query results (the ColumnInfo type mapper in the query-results handler/state), which must emit DuckDB type names rather than the Hive/Trino ones.
Traces: athena.duckdb-varchar-with-commas-quotes-and-newline-returned-unquoted.

Cause 3 of 4: GetQueryResultStream serves an Arrow stream whose every column is typed string.
AWS: the Arrow IPC stream returned for a DuckDB managed-results query carries the query's real column types in its schema — for SELECT of an INTEGER, a VARCHAR, a DECIMAL(4,2) and a DATE column the Arrow field types are int32, string, decimal128(4, 2) and date32[day] (https://docs.aws.amazon.com/athena/latest/ug/duckdb-query-results-read.html). Smithy: GetQueryResultStream returns Body (streaming blob, httpPayload) with ContentType application/vnd.apache.arrow.stream.
Emulator: the stream decodes, but every field is Arrow 'string' — Arrow types were ['string', 'string', 'string', 'string'].
Why: the whole point of the Arrow stream over GetQueryResults is typed, binary-faithful columns; a client reading it gets text for numbers, decimals and dates and must re-parse, losing scale and date semantics.
Fix: the Arrow serializer behind GetQueryResultStream (the result-stream writer that builds the Arrow schema from the query's column types).
Traces: athena.duckdb-result-stream-decodes-typed-columns-and-resumes-by-range.

Cause 4 of 4: GetQueryResultStream is not refused for a query whose results went to the caller's own output location.
AWS: GetQueryResultStream is supported only for DuckDB queries in a workgroup with managed query results enabled. For a DuckDB query whose workgroup sets ResultConfiguration.OutputLocation (the caller's own bucket), the call is refused with HTTP 400 InvalidRequestException and the message "GetQueryResultStream is supported only for queries that run on DuckDB in a workgroup with managed query results enabled. Use GetQueryResults instead." — that message is entirely fixed text, with no value taken from the request. Smithy: GetQueryResultStream models InvalidRequestException (client error, httpError 400).
Emulator: the call succeeds — HTTP 200 with ContentType application/vnd.apache.arrow.stream, Accept-Ranges bytes and a 520-byte Arrow body — for a query whose ResultConfiguration.OutputLocation is under the caller's own s3://.../results/ prefix, while the managed-results control query in the same check streams correctly.
Why: a client cannot discover from the API which executions are streamable; it will stream results AWS refuses to stream, so code paths gated on that refusal (falling back to GetQueryResults) are never taken and behave differently against real Athena.
Fix: the GetQueryResultStream handler's precondition check (managed-query-results / engine gate on the execution's workgroup configuration), which must raise InvalidRequestException before opening the stream.
Traces: athena.duckdb-result-stream-own-bucket-results-rejected.

## Evidence
Cause 1 — athena.duckdb-column-types-match-typeof-and-values-are-duckdb-text:
  expected: Status.State == SUCCEEDED for "SELECT whole, typeof(whole) ... FROM (SELECT CAST(7 AS INTEGER) AS whole, ..., {'a': 1, 'b': 'x'} AS pair, MAP {'k': 1} AS lookup) AS t"
  actual:   {'State': 'FAILED', 'StateChangeReason': 'unrecognized token: "{" in SELECT ... FROM (SELECT CAST(__athena_cast_argument(\'INT\', 7) AS INTEGER) AS whole, ..., __athena_temporal_literal(\'date\', \'2026-11-01\') AS day, ...'}
  athena.duckdb-every-value-is-a-string-across-header-counted-pages:
  expected: SUCCEEDED for "... FROM range(1, 6) AS t(i) ORDER BY i"
  actual:   {'State': 'FAILED', 'StateChangeReason': "TABLE_NOT_FOUND: line 1:287: Table 'awsdatacatalog.default.range' does not exist", 'AthenaError': {'ErrorCategory': 2, 'ErrorType': 1301, 'Retryable': False, ...}}

Cause 2 — athena.duckdb-varchar-with-commas-quotes-and-newline-returned-unquoted:
  expected ColumnInfo (Name, Type): [('k','INTEGER'), ('s','VARCHAR'), ('n','BIGINT'), ('comma_at','BIGINT')]
  actual:                           [('k','integer'), ('s','varchar'), ('n','integer'), ('comma_at','bigint')]

Cause 3 — athena.duckdb-result-stream-decodes-typed-columns-and-resumes-by-range:
  expected Arrow field types: ['int32', 'string', 'decimal128(4, 2)', 'date32[day]']
  actual:                     ['string', 'string', 'string', 'string']

Cause 4 — athena.duckdb-result-stream-own-bucket-results-rejected:
  expected: ClientError InvalidRequestException (HTTP 400), Message "GetQueryResultStream is supported only for queries that run on DuckDB in a workgroup with managed query results enabled. Use GetQueryResults instead."
  actual:   HTTP 200, {'ContentType': 'application/vnd.apache.arrow.stream', 'AcceptRanges': 'bytes', 'Body': <StreamingBody>} (content-length 520)

## Steps to Reproduce
1. CreateWorkGroup with Configuration.EngineVersion.SelectedEngineVersion = "DuckDB" (managed results, no ResultConfiguration.OutputLocation).
2. Cause 1: StartQueryExecution with "SELECT whole, typeof(whole) AS whole_type, ... FROM (SELECT CAST(7 AS INTEGER) AS whole, CAST(3000000000 AS BIGINT) AS wide, CAST(2.5 AS DECIMAL(4,1)) AS money, DATE '2026-11-01' AS day, [1, 2] AS nums, {'a': 1, 'b': 'x'} AS pair, MAP {'k': 1} AS lookup) AS t" and poll GetQueryExecution — it ends FAILED with 'unrecognized token: "{"'. Same with "... FROM range(1, 6) AS t(i)" — FAILED with TABLE_NOT_FOUND on awsdatacatalog.default.range.
3. Cause 2: run "SELECT k, s, length(s) AS n, strpos(s, ',') AS comma_at FROM (VALUES ...) ORDER BY k" on the DuckDB workgroup and read GetQueryResults ResultSetMetadata.ColumnInfo — the Type values are lowercase Trino names and 'n' is integer, not BIGINT.
4. Cause 3: run "SELECT * FROM (VALUES (1,'alpha',CAST(19.99 AS DECIMAL(4,2)),DATE '2026-11-01'), (2,NULL,CAST(7.50 AS DECIMAL(4,2)),DATE '2026-11-02')) AS t(id,label,amount,day) ORDER BY id", then GetQueryResultStream and decode the Arrow IPC stream — every field is string.
5. Cause 4: create a second DuckDB workgroup whose Configuration.ResultConfiguration.OutputLocation is s3://<own-bucket>/results/, run "SELECT 42 AS answer" there, then call GetQueryResultStream on that QueryExecutionId — it returns 200 with an Arrow stream instead of InvalidRequestException.
