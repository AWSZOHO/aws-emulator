Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift-data.list-statements-lists-a-batch-and-a-single-statement-just-run-with-their-own-sql redshift-data.unload-parquet-into-a-non-empty-prefix-rejected-without-allowoverwrite redshift-data.statements-through-a-wrong-secret-password-accepted-then-failed redshift-data.get-statement-result-pages-follow-order-by-through-the-row-written-last
Issue-Shape-Id: com.amazonaws.redshiftdata#RedshiftData
Issue-Key: redshift-data.list-statements-lists-a-batch-and-a-single-statement-just-run-with-their-own-sql|run#19|KeyError|assert batch["QueryString"] == "".join(_BATCH_SQL), (
Issue-Key: redshift-data.unload-parquet-into-a-non-empty-prefix-rejected-without-allowoverwrite|_assert_unloaded#35|AssertionError|assert got == want, f"{what}: DescribeStatement read {got!r}, expected {want!r}"
Issue-Key: redshift-data.statements-through-a-wrong-secret-password-accepted-then-failed|run#38|AssertionError|assert (batch_failed["Status"], batch_failed.get("Error")) == ("FAILED", login_error), (
Issue-Key: redshift-data.get-statement-result-pages-follow-order-by-through-the-row-written-last|sql#8|AssertionError|assert done["Status"] == "FINISHED", f"{text[:70]!r} ended {done['Status']!r}: {done.get('Error')!r}"
Issue-Finder-Service: com.amazonaws.redshiftdata#RedshiftData
Issue-Trace-Services: com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# redshift-data: 4 net-new causes — ListStatements omits a batch entry's QueryString, UNLOAD is unsupported, a failed batch login reports 'Failed SubQueries', and a bulk INSERT ends 'database or disk is full'

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListStatements

## Description
Four independent root causes in the Redshift Data API and the SQL engine behind it. Each is listed with its own failing check ids.

Cause 1 of 4 — ListStatements leaves QueryString out of a batch statement's entry.
AWS: Smithy StatementData.QueryString (target StatementString) is documented as 'The SQL statement.' and is populated for every listed statement; for a batch submitted with BatchExecuteStatement the entry carries IsBatchStatement=true, the batch's statements run together in order in QueryString, and the same SQL individually in QueryStrings (StatementStringList: 'Each query string in the array corresponds to one of the queries in a batch query request').
Emulator: the listed batch entry has no QueryString member at all — reading it raises KeyError: 'QueryString' — so the response for a batch is missing a member AWS always serializes.
Why: a client that renders or audits statement history (the console's query history, any monitoring job) has no SQL text for batch statements and crashes or shows a blank row; the member is not optional in practice.
Fix: the ListStatements handler / StatementData serializer in the redshift-data service — populate QueryString (and QueryStrings) for batch statements from the stored batch SQL.
Traces: redshift-data.list-statements-lists-a-batch-and-a-single-statement-just-run-with-their-own-sql

Cause 2 of 4 — the SQL engine does not implement UNLOAD.
AWS: `UNLOAD ('<select>') TO 's3://<bucket>/<prefix>' IAM_ROLE default FORMAT AS PARQUET` FINISHES with Error absent, HasResultSet false, ResultRows 0 and ResultSize 0, and writes `<n>_part_<nn>.parquet` objects under the prefix (docs r_UNLOAD.html). Repeating it into the now non-empty prefix ends FAILED with Error whose first line is exactly `ERROR: Specified unload destination on S3 is not empty. Consider using a different bucket / prefix, manually removing the target files in S3, or using the ALLOWOVERWRITE option.` followed by a `context:   Path prefix: <target>*` line naming the destination from the request, and leaves the prefix untouched; the same statement with ALLOWOVERWRITE finishes and writes into the non-empty prefix.
Emulator: the very first UNLOAD ends FAILED with `ERROR: syntax error at or near "UNLOAD"` — the statement form is unknown, so nothing is exported and none of the overwrite semantics exist.
Why: UNLOAD is the standard Redshift export path; a client exporting query results to S3 gets a syntax error, and a client testing its overwrite-protection handling never sees the refusal it must handle.
Fix: the SQL engine's statement parser plus an UNLOAD executor that writes the result set to the S3 destination and applies the non-empty-prefix / ALLOWOVERWRITE rule.
Traces: redshift-data.unload-parquet-into-a-non-empty-prefix-rejected-without-allowoverwrite

Cause 3 of 4 — a BatchExecuteStatement whose database login fails reports a generic sub-query aggregate instead of the login error.
AWS: when the SecretArn's password is not the database's, the batch is accepted with an Id and then ends FAILED with DescribeStatement.Error exactly `FATAL: password authentication failed for user "<username>"` — fixed text with the user name taken from the secret — and HasResultSet false. ExecuteStatement on the same secret does exactly this in the emulator too (that assertion passes), so only the batch path diverges.
Emulator: the batch ends FAILED with Error `Failed SubQueries: [1, 2]`, i.e. the per-sub-statement aggregate, with the connection-level login failure dropped.
Why: a client distinguishes a credential problem (rotate/repair the secret) from a SQL problem in one of the batched statements by reading Error; the aggregate message sends it down the wrong path and hides that no statement ever ran.
Fix: the BatchExecuteStatement execution path — when connection/authentication fails, stamp the batch's Error with the login error rather than summarising sub-statement failures. Related but distinct from open issue 20261216T115908Z-redshift-data-every-statement-authenticated-by-a-redshift.md, which reports the opposite direction (a valid service-managed secret wrongly failing auth); that issue does not cover the batch error-propagation defect.
Traces: redshift-data.statements-through-a-wrong-secret-password-accepted-then-failed

Cause 4 of 4 — a bulk INSERT fails with a storage-engine 'disk is full' error.
AWS: an INSERT ... SELECT generating 90,000 rows of an INT and a 2,400-byte VARCHAR (~216 MB) on a serverless workgroup FINISHES, and the rows are then readable through paged GetStatementResult.
Emulator: the statement ends FAILED with Error `ERROR: database or disk is full`, which is the backing store's own exhaustion message, not anything the service produces; the check cannot proceed to the paging it grades.
Why: any client loading a realistic volume of data has its statement fail with an error AWS never returns, and no multi-page result set can be produced at all — the GetStatementResult paging contract is untestable and unusable at scale.
Fix: the SQL engine's backing store sizing/configuration behind ExecuteStatement (page/size limits of the embedded database or its temp space), so a statement writing hundreds of MB completes.
Traces: redshift-data.get-statement-result-pages-follow-order-by-through-the-row-written-last

## Evidence
Cause 1: assert batch["QueryString"] == "".join(_BATCH_SQL) -> KeyError: 'QueryString' (the listed batch entry has no QueryString member).
Cause 2: first UNLOAD: DescribeStatement read {'Status': 'FAILED', 'Error': 'ERROR: syntax error at or near "UNLOAD"', 'HasResultSet': False, 'ResultRows': -1, 'ResultSize': -1}, expected {'Status': 'FINISHED', 'Error': None, 'HasResultSet': False, 'ResultRows': 0, 'ResultSize': 0}.
Cause 3: batch through the wrong password ended 'FAILED' with 'Failed SubQueries: [1, 2]', expected FAILED with 'FATAL: password authentication failed for user "stmtrunner"' (user name is the secret's username; the quoted text around it is fixed).
Cause 4: 'INSERT INTO <table> (k, pad) WITH RECURSIVE n(i) AS (' ended 'FAILED': 'ERROR: database or disk is full', expected FINISHED.

## Steps to Reproduce
Replay the four failing checks in trace_ids. Condensed per cause:
1. BatchExecuteStatement(Sqls=[a, b], StatementName=<prefix-name>) on a workgroup, wait for FINISHED, then ListStatements(StatementName=<prefix>) -> the batch's entry has IsBatchStatement true but no QueryString.
2. ExecuteStatement("UNLOAD ('SELECT 1 AS id, ''x'' AS v') TO 's3://<bucket>/exports/daily/' IAM_ROLE default FORMAT AS PARQUET") -> DescribeStatement FAILED with a syntax error.
3. Create a namespace/workgroup with adminUserPassword=P, store a Secrets Manager secret holding the same username but a different password, then BatchExecuteStatement(SecretArn=<wrong secret>, Sqls=['select 41 + 1 as answer','select 7 as seven']) -> DescribeStatement Error is 'Failed SubQueries: [1, 2]'.
4. CREATE TABLE t (k INT, pad VARCHAR(2400)); INSERT INTO t (k, pad) SELECT ... from a 240x375 recursive cross join (90,000 rows) -> FAILED 'ERROR: database or disk is full'.
