Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: rds__rds-data.aurora-mysql-data-api-rejects-a-postgresql-cast-and-runs-mysql-json-and-auto-increment rds__rds-data.aurora-postgresql-data-api-reports-the-engine-version-rds-describes rds__rds-data.aurora-postgresql-data-api-returns-jsonb-arrays-series-and-returning-ids rds__rds-data.aurora-postgresql-data-api-types-jsonb-operator-results-as-jsonb-and-text rds__rds-data.aurora-postgresql-data-api-unhinted-json-parameter-rejected-by-jsonb-operators
Issue-Key: rds__rds-data|ExecuteStatement|DatabaseErrorException
Issue-Key: rds__rds-data.aurora-postgresql-data-api-types-jsonb-operator-results-as-jsonb-and-text|run#17|AssertionError|assert row == expected, f"the operator results read {row!r}, expected {expected!r}"
Issue-Key: rds__rds-data.aurora-postgresql-data-api-unhinted-json-parameter-rejected-by-jsonb-operators|_refusal#15|AssertionError|raise AssertionError("the statement was accepted, expected the engine to refuse it")
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19 com.amazonaws.rdsdata#RdsDataService
Issue-Commit: ac99f90b8f7e21ade2b771a3e552926632cf4b6c

# rds__rds-data: 5 net-new Data API engine causes — version() is unimplemented on both engines, the jsonb path operator is not even tokenised, a jsonb ->> result is typed as longValue, and an unhinted JSON parameter is accepted where PostgreSQL refuses it

> _Note: this issue was identified against the code base at commit `ac99f90b8f7e21ade2b771a3e552926632cf4b6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Five net-new root causes in the SQL engine the RDS Data API serves. Each shows the Data API answering for an engine whose dialect it does not implement; two of the error texts reveal a different engine underneath (a SQLite-style 'unrecognized token … at offset N' for PostgreSQL syntax).

Cause 1 of 5: VERSION() is unimplemented on aurora-mysql.
AWS: recorded behavior only — ExecuteStatement against an aurora-mysql cluster running SELECT VERSION() returns the engine's version string, which the check matches against the EngineVersion DescribeDBClusters reports.
Emulator: DatabaseErrorException — 'FUNCTION enginecheck.VERSION does not exist; Error code: 1305; SQLState: 42000'. The engine resolved the built-in as a schema-qualified user function in the request's database.
Why: VERSION() is the canonical way a client identifies the engine it is talking to; refusing it makes any dialect-detection or compatibility gate fail outright.
Fix: the MySQL dialect of the engine behind the Data API — implement the VERSION() built-in rather than resolving it as a named routine.
Traces: rds__rds-data.aurora-mysql-data-api-rejects-a-postgresql-cast-and-runs-mysql-json-and-auto-increment.

Cause 2 of 5: version() is unimplemented on aurora-postgresql.
AWS: recorded behavior only — SELECT version() on an aurora-postgresql cluster returns the PostgreSQL version banner, which the check matches against the EngineVersion RDS describes.
Emulator: DatabaseErrorException — 'ERROR: function version() does not exist; Position: 8; SQLState: 42883'.
Why: same as Cause 1, for PostgreSQL.
Fix: the PostgreSQL dialect of the engine behind the Data API — implement the version() built-in.
Traces: rds__rds-data.aurora-postgresql-data-api-reports-the-engine-version-rds-describes.

Cause 3 of 5: the PostgreSQL jsonb path operator #>> is not tokenised.
AWS: recorded behavior only — aurora-postgresql supports the jsonb path-extraction operator #>> (e.g. "doc" #>> '{a,b}'), returning the text at that path.
Emulator: DatabaseErrorException — 'unrecognized token: "#" in SELECT "doc", CAST(pg_typeof("doc") AS TEXT), "doc" #>> \'{a,b}\' FROM "docs_…" WHERE "id" = :id at offset 52'. The statement fails in the lexer, before any planning — and the diagnostic is not PostgreSQL's wording at all.
Why: jsonb path operators are ordinary PostgreSQL. A client whose statements use them cannot run anything through the Data API, and the error it gets names neither a PostgreSQL SQLSTATE nor a PostgreSQL position.
Fix: the PostgreSQL dialect's lexer/parser behind the Data API — accept the jsonb operator family (#>, #>>, and the rest) and report failures with PostgreSQL's error shape.
Traces: rds__rds-data.aurora-postgresql-data-api-returns-jsonb-arrays-series-and-returning-ids.

Cause 4 of 5: a jsonb -> result is typed as a numeric field instead of a string field.
AWS: recorded behavior only — the Data API types a jsonb-valued expression as stringValue carrying its JSON text, and the matching text-extraction expression as stringValue carrying the raw text; the column whose declared result is jsonb must come back as stringValue even when its JSON content is a number.
Emulator: the row comes back with 'tn': {'longValue': 12067620} where AWS answers 'tn': {'stringValue': '12067620'} — the engine inferred a numeric column type from the JSON content and the Data API serialised it into the long field.
Why: the Field union member a client reads is chosen by the column's declared type. Returning longValue where AWS returns stringValue makes every such column read as null (or raise) in a client that unpacks the modeled member, and silently changes the value's type.
Fix: the Data API's result-field typing for jsonb/text expressions — derive the Field member from the declared result type, not from the value's JSON content.
Traces: rds__rds-data.aurora-postgresql-data-api-types-jsonb-operator-results-as-jsonb-and-text.

Cause 5 of 5: an unhinted JSON string parameter is accepted where PostgreSQL refuses it.
AWS: recorded behavior only — a stringValue parameter carrying JSON text, supplied WITHOUT the typeHint that casts it to JSON/JSONB, is refused by the engine when the statement applies jsonb operators to it; the INSERT does not land.
Emulator: the statement is accepted.
Why: the typeHint is the whole mechanism by which a Data API client declares a parameter's SQL type. Accepting an unhinted JSON string means a client never learns its parameter was not cast, and the row it believes is jsonb is stored as something else — the refusal that would have told it to add the hint never comes.
Fix: the Data API parameter binding — bind an unhinted stringValue as text and let the engine's type resolution refuse the jsonb operator, instead of inferring a JSON cast.
Traces: rds__rds-data.aurora-postgresql-data-api-unhinted-json-parameter-rejected-by-jsonb-operators.

## Evidence
rds__rds-data.aurora-mysql-data-api-rejects-a-postgresql-cast-and-runs-mysql-json-and-auto-increment — botocore.errorfactory.DatabaseErrorException: An error occurred (DatabaseErrorException) when calling the ExecuteStatement operation: FUNCTION enginecheck.VERSION does not exist; Error code: 1305; SQLState: 42000.

rds__rds-data.aurora-postgresql-data-api-reports-the-engine-version-rds-describes — botocore.errorfactory.DatabaseErrorException: An error occurred (DatabaseErrorException) when calling the ExecuteStatement operation: ERROR: function version() does not exist; Position: 8; SQLState: 42883.

rds__rds-data.aurora-postgresql-data-api-returns-jsonb-arrays-series-and-returning-ids — botocore.errorfactory.DatabaseErrorException: An error occurred (DatabaseErrorException) when calling the ExecuteStatement operation: unrecognized token: "#" in SELECT "doc", CAST(pg_typeof("doc") AS TEXT), "doc" #>> '{a,b}' FROM "docs_e2c92025c35d" WHERE "id" = :id at offset 52.

rds__rds-data.aurora-postgresql-data-api-types-jsonb-operator-results-as-jsonb-and-text — AssertionError: the operator results read {'jn': {'stringValue': '12067620'}, 'tn': {'longValue': 12067620}, 'js': {'stringValue': '"w12067620"'}, 'ts': {'stringValue': 'w12067620'}, 'tm': {'isNull': True}}, expected {'jn': {'stringValue': '12067620'}, 'tn': {'stringValue': '12067620'}, 'js': {'stringValue': '"w12067620"'}, 'ts': {'stringValue': 'w12067620'}, 'tm': {'isNull': True}}.

rds__rds-data.aurora-postgresql-data-api-unhinted-json-parameter-rejected-by-jsonb-operators — AssertionError: the statement was accepted, expected the engine to refuse it.

## Steps to Reproduce
1. Create an aurora-mysql cluster with the Data API enabled and a database 'enginecheck'; ExecuteStatement 'SELECT VERSION()' — DatabaseErrorException 1305.
2. Create an aurora-postgresql cluster with the Data API enabled; ExecuteStatement 'SELECT version()' — DatabaseErrorException 42883.
3. On that PostgreSQL cluster create a table with a jsonb column and ExecuteStatement SELECT "doc" #>> '{a,b}' FROM … — the statement fails in the lexer on '#'.
4. Select a jsonb-typed expression whose JSON content is an integer and inspect the returned Field — longValue instead of stringValue.
5. ExecuteStatement an INSERT binding a JSON document as {'stringValue': '<json>'} with NO typeHint into a jsonb column used by jsonb operators — accepted instead of refused.
