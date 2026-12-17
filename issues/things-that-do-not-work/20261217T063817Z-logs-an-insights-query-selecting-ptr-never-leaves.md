Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.get-log-object-record-pointer-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.get-log-object-record-pointer-rejected|_query_pointer#10|AssertionError|assert time.monotonic() < deadline, f"query never finished: {result['status']!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# logs: an Insights query selecting @ptr never leaves status "Scheduled", so GetQueryResults never completes and no record pointer can be obtained

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetQueryResults

## Description
One net-new root cause, grounded in a failing behavioral check the replay report marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: a StartQuery whose queryString selects @ptr (`fields @ptr, @message | limit 5`) is accepted and issued a queryId, but GetQueryResults keeps answering status "Scheduled" indefinitely — the query is never run, so it never reaches a terminal status and never yields a row.
Failing check: logs.get-log-object-record-pointer-rejected

AWS: Smithy (com-amazonaws-cloudwatchlogs) models StartQuery(startTime, endTime, queryString @required) -> {queryId} and GetQueryResults(queryId @required) -> {queryLanguage, results, statistics, status: QueryStatus, encryptionKey, nextToken}, with errors limited to InvalidParameterException (400), ResourceNotFoundException (400) and ServiceUnavailableException (500). QueryStatus is a progress enum: a query reported as Scheduled or Running is one that is still being worked, and AWS advances every accepted query to a terminal status (Complete, Failed, Cancelled or Timeout) — "Scheduled" forever is not a state AWS produces. For a log group holding one event in the window, status becomes "Complete" and `results` carries exactly one row with a non-empty @ptr field, which GetLogRecord then resolves back to that event's @message and its parsed JSON fields.
Emulator: GetQueryResults answers HTTP 200 with status "Scheduled" on every poll until the check's own deadline expires — `AssertionError: query never finished: 'Scheduled'` (check line 53, reached from line 85). The query is accepted (a queryId is minted) and then never executed or advanced. Other Insights checks in this run do get results back, so the stall is specific to this query shape; Hypothesis: the compiler/executor cannot produce the @ptr field and leaves the query parked in its initial state instead of running it or failing it.
Why: a client that starts a query and polls for a terminal status waits forever and gets neither rows nor an error it can branch on — the SDK's only correct behavior against "Scheduled" is to keep polling. Because the @ptr row never arrives, the record-pointer surface downstream of it is unreachable too: GetLogRecord can never be given a real pointer, and the contract this check grades — that GetLogObject refuses a LOG RECORD pointer with 400 InvalidParameterException and the fixed message "Invalid log object pointer format." (no variable parts), and that the pointer still resolves through GetLogRecord afterwards — cannot be observed at all.
Fix: the Insights query execution path in the cloudwatch-logs crate — the StartQuery handler's query state machine and the executor GetQueryResults reads — must run every accepted query to a terminal status, emit @ptr for each matched event (a pointer GetLogRecord can resolve), and fail the query with a terminal status rather than parking it when a requested field cannot be produced. Related OPEN issues that touch the Insights surface but do NOT carry this replay key, so they do not cover it: 20261216T073452Z-logs-cloudwatch-logs-query-import-anomaly-detector-and-transformer.md and 20261217T032104Z-logs-7-net-new-causes-startquery-accepts-semantically.md.
Traces: logs.get-log-object-record-pointer-rejected.

## Evidence
Replay report (suite simparity-behavioral-aws-v1), service logs — this check is one of the failures the report marks neither ALREADY FILED nor OWNED:

  [mismatch] logs.get-log-object-record-pointer-rejected
  Error: File "check_logs_get_log_object_record_pointer_rejected.py", line 85, in run
      pointer = _query_pointer(ctx, logs, group, now_ms // 1000 - 300, now_ms // 1000 + 300)
    File "check_logs_get_log_object_record_pointer_rejected.py", line 53, in _query_pointer
      assert time.monotonic() < deadline, f"query never finished: {result['status']!r}"
  AssertionError: query never finished: 'Scheduled'

Setup before the call: CreateLogGroup, CreateLogStream("pointer-source"), PutLogEvents of a single event whose message is {"marker": "<marker>", "size": 3} at now_ms. StartQuery(logGroupName=<group>, startTime=now-300s, endTime=now+300s, queryString="fields @ptr, @message | limit 5") is accepted and returns a queryId.

Expected: GetQueryResults(queryId) reaches status "Complete" with exactly one row carrying a non-empty @ptr; GetLogRecord(logRecordPointer=@ptr) resolves to that @message with its parsed marker field; GetLogObject(logObjectPointer=<that record pointer>) is then refused 400 InvalidParameterException with message exactly "Invalid log object pointer format."; and GetLogRecord still resolves the pointer afterwards.
Actual:   GetQueryResults returns status "Scheduled" on every poll for the whole polling window (up to 240s) and never advances; no row, no @ptr, and the GetLogRecord / GetLogObject legs are never reached.

## Steps to Reproduce
Boot the emulator from this checkout and replay logs.get-log-object-record-pointer-rejected.

1. logs.CreateLogGroup(logGroupName=<g>); logs.CreateLogStream(logGroupName=<g>, logStreamName="pointer-source").
2. logs.PutLogEvents(logGroupName=<g>, logStreamName="pointer-source", logEvents=[{timestamp: <now_ms>, message: '{"marker": "<marker>", "size": 3}'}]).
3. logs.StartQuery(logGroupName=<g>, startTime=<now_s-300>, endTime=<now_s+300>, queryString="fields @ptr, @message | limit 5") -> note queryId.
4. Poll logs.GetQueryResults(queryId=<queryId>) once a second.
   -> expect status to leave "Scheduled"/"Running" and become "Complete" with one row whose @ptr is non-empty.
   -> observe status "Scheduled" on every poll, never advancing.
5. (unreachable today) logs.GetLogRecord(logRecordPointer=<@ptr>) -> expect the event's @message plus its parsed marker field.
6. (unreachable today) logs.GetLogObject(logObjectPointer=<@ptr>) -> expect 400 InvalidParameterException with message exactly "Invalid log object pointer format.", and step 5 to still succeed afterwards.
