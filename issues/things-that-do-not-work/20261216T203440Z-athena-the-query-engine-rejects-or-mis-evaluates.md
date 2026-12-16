Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena.array-agg-distinct-collapses-duplicates-overall-and-per-group athena.double-nan-and-infinities-render-as-java-text athena.query-without-catalog-runs-in-awsdatacatalog athena.query-without-database-runs-in-default-schema athena.array-subscript-past-the-end-fails-the-query athena.map-array-and-row-values-render-as-text athena.null-datum-carries-no-varchar-value-for-every-type athena.typed-nulls-carry-no-varchar-value-and-keep-their-column-types athena.like-pattern-match-is-case-sensitive athena.order-by-places-nulls-last-in-both-directions athena.from-iso8601-date-select-reports-a-date-typed-column athena.views-over-a-table-project-iso8601-date-and-truncated-timestamp athena.query-naming-missing-database-rejected athena.query-naming-unregistered-catalog-rejected
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena.array-agg-distinct-collapses-duplicates-overall-and-per-group|run#6|AssertionError|assert flat["Status"]["State"] == "SUCCEEDED", (
Issue-Key: athena.double-nan-and-infinities-render-as-java-text|_finished#5|AssertionError|assert status["State"] == "SUCCEEDED", (
Issue-Key: athena.query-without-catalog-runs-in-awsdatacatalog|_single_value#5|AssertionError|assert qe["Status"]["State"] == "SUCCEEDED", f"probe with {context!r} ended {qe['Status']!r}"
Issue-Key: athena.query-without-database-runs-in-default-schema|_rows#5|AssertionError|assert qe["Status"]["State"] == "SUCCEEDED", f"{sql!r} with {context!r} ended {qe['Status']!r}"
Issue-Key: athena.array-subscript-past-the-end-fails-the-query|run#4|AssertionError|assert last["State"] == "SUCCEEDED", f"subscript 3 ended {last['State']!r}: {last!r}"
Issue-Key: athena.map-array-and-row-values-render-as-text|_finished#4|AssertionError|assert status["State"] == "SUCCEEDED", (
Issue-Key: athena|StartQueryExecution|InvalidRequestException
Issue-Key: athena.like-pattern-match-is-case-sensitive|run#14|AssertionError|assert rows == [["a", "b", "c"], ["false", "true", "false"]], (
Issue-Key: athena.order-by-places-nulls-last-in-both-directions|run#6|AssertionError|assert ascending == ["1", "2", None], f"ORDER BY x returned {ascending!r}, expected 1, 2, NULL"
Issue-Key: athena.from-iso8601-date-select-reports-a-date-typed-column|run#12|AssertionError|assert rows == [["d", "t"], ["2026-12-08", "date"]], f"result rows were {rows!r}"
Issue-Key: athena.views-over-a-table-project-iso8601-date-and-truncated-timestamp|_ok#12|AssertionError|assert qe["Status"]["State"] == "SUCCEEDED", (
Issue-Key: athena.query-naming-missing-database-rejected|run#10|AssertionError|assert got == [["schemata"]], f"control query returned {got!r}"
Issue-Key: athena.query-naming-unregistered-catalog-rejected|run#10|AssertionError|assert got == [["information_schema"]], f"control query returned {got!r}"
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: cb2cb644624ce3019c8f7e040d04c430faaf701d

# athena: the query engine rejects or mis-evaluates core Trino SQL — missing functions, unparsed constructs, wrong LIKE/NULL semantics and an empty information_schema (10 causes)

> _Note: this issue was identified against the code base at commit `cb2cb644624ce3019c8f7e040d04c430faaf701d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQueryExecution

## Description
Ten net-new root causes, all in the SQL engine that backs Athena query execution. The emulator's engine is plainly a SQLite/DuckDB-style engine reached through a thin rewriter (failure texts such as 'no such function: array_agg', 'no such column: current_catalog', 'near "AS": syntax error in SELECT __athena_array(...)' leak the host engine and the rewriter's own __athena_* helpers). Athena engine version 3 is Trino-based, so these constructs must evaluate, not fail.

Cause 1 of 10: array_agg is not implemented.
AWS: Trino/Athena engine v3 provides array_agg(DISTINCT x) and array_sort; typeof(array_agg(DISTINCT x)) is array(integer) and duplicates collapse overall and per GROUP BY group (recorded behavior only — the Smithy model does not describe SQL).
Emulator: the query ends FAILED with StateChangeReason "no such function: array_agg in SELECT array_agg(DISTINCT x) ... at offset 7".
Why: any aggregation building arrays returns no result at all; a client sees a user-error FAILED query for valid SQL.
Fix: the SQL function registry / rewriter behind StartQueryExecution.
Traces: athena.array-agg-distinct-collapses-duplicates-overall-and-per-group

Cause 2 of 10: nan(), infinity(), -infinity() and is_nan() are not implemented.
AWS: these double-producing functions exist and their values render as the Java texts NaN, Infinity, -Infinity in the result set.
Emulator: FAILED with "no such function: nan in SELECT nan() AS not_a_number, infinity() AS pos_inf, ...".
Why: no client can represent or probe non-finite doubles.
Fix: same function registry.
Traces: athena.double-nan-and-infinities-render-as-java-text

Cause 3 of 10: current_catalog and current_schema do not resolve.
AWS: a query with no QueryExecutionContext runs in catalog AwsDataCatalog and schema default, and SELECT current_catalog / SELECT current_schema return those names.
Emulator: FAILED with "no such column: current_catalog in SELECT current_catalog AS cat at offset 7" (and the same for current_schema).
Why: the session's implicit catalog/schema is unobservable, and valid SQL fails.
Fix: the query-context binding in the execution handler plus the two session identifiers.
Traces: athena.query-without-catalog-runs-in-awsdatacatalog, athena.query-without-database-runs-in-default-schema

Cause 4 of 10: array subscripting expr[n] is a syntax error.
AWS: ARRAY[10,20,30][3] evaluates; a subscript past the end fails the query as a user error naming the out-of-range index.
Emulator: FAILED with 'near "AS": syntax error in SELECT __athena_array(10, 20, 30)[3] AS v at offset 37' — the rewriter emits a helper call the host engine cannot subscript.
Why: both the happy path and the documented out-of-range failure are unreachable.
Fix: the SQL rewriter's array handling.
Traces: athena.array-subscript-past-the-end-fails-the-query

Cause 5 of 10: MAP/ARRAY/ROW construction and CAST to a named ROW are syntax errors.
AWS: SELECT MAP(ARRAY['k'],ARRAY['v']), ARRAY[1,2], CAST(ROW(7,'x') AS ROW(id integer, note varchar)) succeeds and each complex value renders as text ({k=v}, [1, 2], {id=7, note=x}).
Emulator: FAILED with 'near "id": syntax error in SELECT MAP(__athena_array(...)), ... CAST(ROW(7, 'x') AS ROW(id, integer, note, varchar)) ...' — the rewriter also flattens the ROW field list into a comma list, losing the field/type pairing.
Why: no complex-typed projection can be read back.
Fix: the SQL rewriter's complex-type handling.
Traces: athena.map-array-and-row-values-render-as-text

Cause 6 of 10: parameterized Trino type names in CAST are refused at submission.
AWS: StartQueryExecution accepts CAST(NULL AS array(integer)), CAST(NULL AS map(varchar, integer)) and CAST(NULL AS decimal(4,1)); the query runs and each typed NULL comes back as a Datum with no VarCharValue while keeping its ColumnInfo.Type.
Emulator: StartQueryExecution itself answers HTTP 400 InvalidRequestException "line 1:196: mismatched input '('" (and "line 1:184: mismatched input '('"), so the query never starts. The fixed text is "line <line>:<col>: mismatched input '<token>'" and only the position and token come from the request — here the position points at the '(' of a parameterized type name.
Why: typed NULLs, decimals and container types are unusable, and the refusal arrives as an API error rather than a query failure.
Fix: the SQL grammar used by the StartQueryExecution pre-parse.
Traces: athena.null-datum-carries-no-varchar-value-for-every-type, athena.typed-nulls-carry-no-varchar-value-and-keep-their-column-types

Cause 7 of 10: LIKE is case-insensitive.
AWS: Trino LIKE is case-sensitive, so 'ABC' LIKE 'abc%' is false while 'abc' LIKE 'abc%' is true.
Emulator: the three probes returned true, true, true where the expected row is false, true, false — the host engine's case-insensitive LIKE is used unchanged.
Why: predicates silently match extra rows; filters and partition pruning over-select.
Fix: the LIKE translation in the SQL rewriter.
Traces: athena.like-pattern-match-is-case-sensitive

Cause 8 of 10: ORDER BY puts NULLs first.
AWS: Trino sorts NULLs LAST by default in both ASC and DESC.
Emulator: ORDER BY x returned [NULL, 1, 2] where 1, 2, NULL is required.
Why: paging and top-N over nullable columns return the wrong rows.
Fix: the ORDER BY translation / null-ordering default.
Traces: athena.order-by-places-nulls-last-in-both-directions

Cause 9 of 10: from_iso8601_date does not produce a date, and is refused inside a view.
AWS: SELECT from_iso8601_date('2026-12-08') yields a date column — typeof is 'date' — and a view whose body calls it can be selected from.
Emulator: typeof reports 'text' (result rows were [['d','t'], ['2026-12-08','text']]), and a SELECT over a view built on it ends FAILED with 'unsafe use of from_iso8601_date()'.
Why: date-typed projections are reported as strings and date-producing views cannot be read.
Fix: the function's return-type mapping and the view-expansion guard.
Traces: athena.from-iso8601-date-select-reports-a-date-typed-column, athena.views-over-a-table-project-iso8601-date-and-truncated-timestamp

Cause 10 of 10: information_schema is empty.
AWS: in AwsDataCatalog the information_schema schema is always present and self-describing: SELECT table_name FROM tables WHERE table_name='schemata' (run with Database=information_schema) returns one row 'schemata', and SELECT schema_name FROM information_schema.schemata WHERE schema_name='information_schema' returns 'information_schema'.
Emulator: both control queries SUCCEEDED but returned zero data rows ([]).
Why: every catalog-introspection client (JDBC/ODBC metadata, BI tools) sees an account with no schemas and no tables. It also hides the SCHEMA_NOT_FOUND (category 2, type 1301) and unregistered-catalog (category 2, type 1006) failures the same checks then assert.
Fix: the information_schema views served by the query engine.
Traces: athena.query-naming-missing-database-rejected, athena.query-naming-unregistered-catalog-rejected

## Evidence
Expected vs actual, per cause:
1. array_agg(DISTINCT x) -> array(integer) with duplicates collapsed | FAILED: "no such function: array_agg in SELECT array_agg(DISTINCT x) AS xs, typeof(array_agg(DISTINCT x)) AS ty, array_sort(array_agg(DISTINCT x)) AS sorted_xs FROM (SELECT column1 AS \"x\" FROM (VALUES (1), (1), (2))) AS t at offset 7".
2. NaN/Infinity/-Infinity rendered | FAILED: "no such function: nan in SELECT nan() AS not_a_number, infinity() AS pos_inf, -infinity() AS neg_inf, ...".
3. 'AwsDataCatalog' / 'default' | FAILED: AthenaError {'ErrorCategory': 2, 'ErrorType': 1000, 'ErrorMessage': 'no such column: current_catalog in SELECT current_catalog AS cat at offset 7'}.
4. subscript 3 fails with an out-of-range user error | FAILED: 'near "AS": syntax error in SELECT __athena_array(10, 20, 30)[3] AS v at offset 37'.
5. {k=v}, [1, 2], {id=7, note=x} | FAILED: 'near "id": syntax error in SELECT MAP(__athena_array(''k''), __athena_array(''v'')) AS one_entry, ... CAST(ROW(7, ''x'') AS ROW(id, integer, note, varchar)) AS named_row at offset 167'.
6. query starts and returns typed NULL Datums | HTTP 400 InvalidRequestException from StartQueryExecution: "line 1:196: mismatched input '('" and "line 1:184: mismatched input '('".
7. [false, true, false] | ['true', 'true', 'true'].
8. [1, 2, NULL] | [NULL, '1', '2'].
9. typeof = 'date'; view readable | typeof = 'text'; view SELECT FAILED 'unsafe use of from_iso8601_date()'.
10. [['schemata']] / [['information_schema']] | [] (query SUCCEEDED with only the header row).

## Steps to Reproduce
Create a workgroup with an output location (or ManagedQueryResultsConfiguration.Enabled) and run, each via StartQueryExecution + GetQueryExecution + GetQueryResults:
1. SELECT array_agg(DISTINCT x) AS xs, typeof(array_agg(DISTINCT x)) AS ty FROM (VALUES 1, 1, 2) AS t(x)
2. SELECT nan() AS n, infinity() AS p, -infinity() AS m, is_nan(nan()) AS b
3. SELECT current_catalog AS cat   (no QueryExecutionContext); SELECT current_schema AS sch
4. SELECT ARRAY[10, 20, 30][3] AS v
5. SELECT MAP(ARRAY['k'], ARRAY['v']) AS one_entry, ARRAY[1, 2] AS two_ints, CAST(ROW(7, 'x') AS ROW(id integer, note varchar)) AS named_row
6. SELECT CAST(NULL AS array(integer)) AS a, CAST(NULL AS map(varchar, integer)) AS m, CAST(NULL AS decimal(4,1)) AS d
7. SELECT 'ABC' LIKE 'abc%' AS a, 'abc' LIKE 'abc%' AS b, 'AbC' LIKE 'abc%' AS c
8. SELECT x FROM (VALUES 1, 2, NULL) AS t(x) ORDER BY x
9. SELECT from_iso8601_date('2026-12-08') AS d, typeof(from_iso8601_date('2026-12-08')) AS t; then CREATE VIEW v AS SELECT from_iso8601_date(s) AS dt FROM base and SELECT dt FROM v
10. With QueryExecutionContext={'Database': 'information_schema'}: SELECT table_name FROM tables WHERE table_name = 'schemata'; and SELECT schema_name FROM information_schema.schemata WHERE schema_name = 'information_schema'
