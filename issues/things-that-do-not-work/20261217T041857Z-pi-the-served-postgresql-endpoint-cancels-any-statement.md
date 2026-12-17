Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pi.get-resource-metrics-unknown-group-by-group-rejected
Issue-Shape-Id: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Key: pi.get-resource-metrics-unknown-group-by-group-rejected|run#13|QueryCanceled|cur.execute(f"SELECT pg_sleep({_SLEEP_S})")
Issue-Finder-Service: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Trace-Services: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Commit: 31d2b5ee490be4bf06a95af84cf7dd6be5c4a5bb

# pi: the served PostgreSQL endpoint cancels any statement that outruns an internal serving budget (psycopg QueryCanceled 'canceling statement: it ran longer than this endpoint serves'), so no wait-event load can ever be held and GetResourceMetrics GroupBy db.wait_event is unreachable

> _Note: this issue was identified against the code base at commit `31d2b5ee490be4bf06a95af84cf7dd6be5c4a5bb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourceMetrics

## Description
Cause 1 of 1: the native PostgreSQL wire endpoint the emulator publishes for an RDS DB instance refuses to run a statement that takes longer than some internal per-statement serving budget, cancelling it with an emulator-authored message. Because that is the only way a client can put real, sampled load on a database, every Performance Insights behaviour that depends on a held session is unreachable.

AWS: recorded behavior only for the engine's statement budget — the Smithy pi model describes the API, not the engine. On an RDS PostgreSQL DB instance, `statement_timeout` defaults to 0 (disabled) in the default DB parameter group, so `SELECT pg_sleep(<n>)` runs for <n> seconds and then returns one row; nothing cancels it. When a statement IS cancelled, PostgreSQL reports SQLSTATE 57014 (query_canceled) with its own fixed texts — 'canceling statement due to statement timeout' or 'canceling statement due to user request' — and never with a message of the endpoint's own composition. While such a session is held, Performance Insights samples it: Smithy pi GetResourceMetrics (input ServiceType required enum, Identifier required ^[a-zA-Z0-9-]+$, MetricQueries required list 1..15, StartTime/EndTime required, PeriodInSeconds, errors InvalidArgumentException errorKind=client httpError=400, NotAuthorizedException 400, InternalServiceError 500) answers 200 with one ungrouped db.load.avg total series plus up to GroupBy.Limit wait-event series, among them the held session's Timeout wait event keyed by db.wait_event.name / db.wait_event.type; the neighbouring group db.wait_event_type answers a series keyed db.wait_event_type.name; and an unknown, DocumentDB-only or unprefixed group (db.nonexistent_group, db.query, wait_event) is refused HTTP 400 InvalidArgumentException with the message 'The specified group is not a known group' (fixed text, no variable part).

Emulator: the first `SELECT pg_sleep(20)` issued on the published endpoint of a freshly available PostgreSQL instance is cancelled by the server. psycopg raises `psycopg.errors.QueryCanceled: canceling statement: it ran longer than this endpoint serves` — a message no PostgreSQL build emits, announcing an endpoint-imposed budget rather than a configured statement_timeout. The session is torn out from under the client before the statement completes, so no load is ever sampled; the check dies at that execute and never reaches a single pi call. Consequently none of the GroupBy behaviour and none of the three unknown-group refusals above are exercised.

Why: a client cannot run any statement whose duration exceeds the endpoint's hidden budget — the ordinary shape of batch jobs, reports, migrations and, here, deliberate load generation. It gets a cancellation for a statement AWS runs to completion, with a message that matches neither of PostgreSQL's cancellation texts, so code keying on SQLSTATE 57014's wording or on statement_timeout being 0 misbehaves. Downstream, Performance Insights reports no wait-event load at all: a client diagnosing a database through db.load.avg grouped by db.wait_event sees an idle instance however hard it is working, and the GroupBy validation surface (InvalidArgumentException 400 'The specified group is not a known group') cannot be observed either.

Fix: the served PostgreSQL data plane of the RDS service — the simple/extended-query handler that imposes this per-statement budget. A statement must run to completion unless the session's own statement_timeout (default 0) or an explicit cancel request ends it, and a genuine cancellation must be reported with PostgreSQL's SQLSTATE 57014 and PostgreSQL's own message text. Behind that, the wait-event sampling that feeds pi's db.load.avg series for GroupBy db.wait_event / db.wait_event_type, and the GroupBy group-name validation in the pi GetResourceMetrics handler that must refuse an unknown group with 400 InvalidArgumentException 'The specified group is not a known group'. Related but not covering: open issue 20261128T143206Z-rds-data-3-net-new-causes-the-data.md reports pg_sleep() being unknown to the rds-data Data API's SQLite plane, a different plane and service; open issue 20261217T020504Z-rds-4-net-new-causes-the-db-instance.md covers endpoint publication and MySQL autocommit, not this cancellation. Neither carries this check's replay key.

Traces: pi.get-resource-metrics-unknown-group-by-group-rejected.

## Evidence
Expected (AWS): on a PostgreSQL RDS DB instance reached on its published Endpoint{Address,Port}, `SELECT pg_sleep(20)` returns one row after ~20 s (statement_timeout defaults to 0). With that session held, pi.GetResourceMetrics(ServiceType='RDS', Identifier=<DbiResourceId>, MetricQueries=[{Metric:'db.load.avg', GroupBy:{Group:'db.wait_event', Limit:5}}], StartTime=now-20m, EndTime=now, PeriodInSeconds=60) answers HTTP 200 with exactly one ungrouped series keyed {'Metric':'db.load.avg'}, 1..5 grouped series each keyed by {'db.wait_event.name','db.wait_event.type'}, and the held session appearing as {'db.wait_event.name':'Timeout:PgSleep','db.wait_event.type':'Timeout'} with a Value > 0.0; Group 'db.wait_event_type' answers a series keyed {'db.wait_event_type.name':'Timeout'}; and Group in ('db.nonexistent_group','db.query','wait_event') is refused with (InvalidArgumentException, 'The specified group is not a known group', 400).

Actual (emulator), from pi.get-resource-metrics-unknown-group-by-group-rejected:
  File "check_pi_get_resource_metrics_unknown_group_by_group_rejected.py", line 236, in run
    cur.execute(f"SELECT pg_sleep({_SLEEP_S})")   # _SLEEP_S = 20
  File "cursor.py", line 117, in execute
    raise ex.with_traceback(None)
  psycopg.errors.QueryCanceled: canceling statement: it ran longer than this endpoint serves

Message analysis: 'canceling statement' is the only part PostgreSQL shares; ': it ran longer than this endpoint serves' is entirely emulator-authored and has no variable part filled from the request or from state. PostgreSQL's own fixed texts for SQLSTATE 57014 are 'canceling statement due to statement timeout' and 'canceling statement due to user request'; the sleep duration (20 s here) is a value from the request, not part of any template.

The cancellation happens before any pi API call, so no HTTP status or error code from pi is observed in this check at all — the pi surface it targets (200 with the Timeout wait-event series, and the 400/InvalidArgumentException unknown-group refusal) is entirely unexercised.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay suite simparity-behavioral-aws-v1, check pi.get-resource-metrics-unknown-group-by-group-rejected.
2. CreateSecurityGroup + CreateDBSubnetGroup, then CreateDBInstance(Engine='postgres', DBInstanceClass='db.t3.medium', MasterUsername='db_user', MasterUserPassword=<valid>, EnablePerformanceInsights=True, PubliclyAccessible=False, VpcSecurityGroupIds=[<sg>], DBSubnetGroupName=<sng>) and wait for DBInstanceStatus 'available'.
3. Connect with any PostgreSQL client to the instance's published Endpoint.Address:Endpoint.Port (dbname='postgres', autocommit on).
4. Execute `SELECT pg_sleep(20)`.
   Expected: the statement runs for ~20 s and returns one row; `SHOW statement_timeout` reports 0.
   Actual: the server cancels it with SQLSTATE 57014 and the message 'canceling statement: it ran longer than this endpoint serves'.
5. With such a session held, call pi.GetResourceMetrics(ServiceType='RDS', Identifier=<DbiResourceId>, MetricQueries=[{Metric:'db.load.avg', GroupBy:{Group:'db.wait_event', Limit:5}}], StartTime=now-20m, EndTime=now, PeriodInSeconds=60): expected 200 with one ungrouped db.load.avg total plus a Timeout wait-event series keyed {'db.wait_event.name':'Timeout:PgSleep','db.wait_event.type':'Timeout'} carrying a positive Value, one datapoint per 60 s period of the aligned window. Unreachable today because step 4 fails.
6. Call the same operation with GroupBy.Group='db.nonexistent_group', then 'db.query', then 'wait_event': each must be refused HTTP 400 InvalidArgumentException 'The specified group is not a known group'. Also unreachable today.
