Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-stats-bin-period-without-a-unit-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-stats-bin-period-without-a-unit-rejected|run#19|AssertionError|assert got == expected, f"{_REFUSED!r} was refused with {got!r}; expected {expected!r}"
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 60e4cf715db0e156dae043202538084bacfe5a05

# logs: StartQuery's MalformedQueryException for bin() without a time unit reports the span of the whole stats expression instead of the bin() call

> _Note: this issue was identified against the code base at commit `60e4cf715db0e156dae043202538084bacfe5a05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
One net-new root cause in the CloudWatch Logs Insights query compiler reached through StartQuery, grounded in the single failing check under the suite report's `### logs` heading that is neither ALREADY FILED nor OWNED by an open issue (every other failure in this run — all 116 of them, across all services — is marked OWNED/ALREADY FILED and was skipped).

Related but NOT covering this: the open issue 20261214T211310Z-logs-5-net-new-causes-in-the-insights.md carries, as its Cause 2, a different span defect — for `fields datefloor(@timestamp, 1x)` the emulator reports the FUNCTION-CALL span where AWS reports the enclosing COMMAND span. The defect below is the opposite direction on a different query form and a different check (`stats ... by bin(5)`), where AWS reports the span of the offending `bin()` call and the emulator reports a WIDER span that starts at the first function call in the command. The check named here does not appear in that issue's replay-key list, so closing it does not close this one; it is filed separately and named against it.

----------------------------------------------------------------
Cause 1 of 1: the `Too Few Arguments ([first,last])` span for a `bin()` whose period carries no time unit starts at the first function call of the stats command instead of at the `bin(` token.
Failing check: logs.insights-stats-bin-period-without-a-unit-rejected

AWS: Smithy (com.amazonaws.cloudwatchlogs#Logs_20140328) models StartQuery with required `startTime`, `endTime` and `queryString` (@length 0-10000), returning `queryId` (@length 1-256), and among its errors MalformedQueryException (errorKind client, HTTP 400) — "The query string is not valid. Details about this error are displayed in a QueryCompileError object." The `bin()` period must carry a time unit (Insights stats reference, CWL_QuerySyntax-Stats): `bin(5)` is refused at compile time while `bin(5mins)` is accepted. Recorded behavior for the refusal: HTTP 400, error code MalformedQueryException, message `Too Few Arguments ([<first>,<last>])` followed by the service envelope ` (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request id>; Proxy: null)`. Fixed text: `Too Few Arguments ([`, `,`, `])` and the whole envelope apart from the request id. Variable parts: `<first>` and `<last>`, which are character offsets into the service's OWN rewritten query text — the submitted query behind the prefix `SOURCE "<logGroupName>" START=<startTime in ms> END=<endTime in ms + 999> | ` — with `<first>` the offset of the offending call's `bin(` token and `<last>` the offset of that call's closing `)`. The offsets are a rule derived from the request (the log group name, the window and the query text), never a constant: the check recomputes both from the group name it generated. The request id is per-call and is not part of the contract.
Emulator: for `stats count(*) as n by bin(5)` the status (400), the code (MalformedQueryException) and the envelope are all correct, but the reported span starts in the wrong place. With a rewritten-prefix length of 83 the emulator answered `Too Few Arguments ([89,111])` where the rule gives `Too Few Arguments ([106,111])`. The end offset 111 is right (83 + 28, the closing `)` of `bin(5)`); the start 89 is 83 + 6, which is the offset of the `count(` token — the FIRST function call in the command — instead of 83 + 23, the offset of the `bin(` token that actually has too few arguments. The emulator therefore widens the span to begin at the leading aggregate call, so the span covers `count(*) as n by bin(5)` rather than `bin(5)`.
Why: the `[first,last]` pair is the only machine-readable part of this refusal — a console, an SDK wrapper or an editor integration uses it to underline the failing sub-expression in the user's query. Starting the span at the leading aggregate makes the highlight cover text that is perfectly valid and hides the one call that is not, so a user is pointed at `count(*)` for an error in `bin()`. It also makes the service self-inconsistent: the end offset is measured from the `bin()` call while the start offset is measured from a different expression entirely.
Fix: the StartQuery handler's Insights query-compiler error reporting — the offset computation that renders the `[first,last]` span for the arity/`Too Few Arguments` class must anchor the start at the offending call's own token (the same call whose closing `)` it already uses for the end), measured in the SOURCE/START/END-prefixed rewritten query text, rather than at the first call in the command.
Traces: logs.insights-stats-bin-period-without-a-unit-rejected.

## Evidence
Suite: simparity-behavioral-aws-v1 — 1321/1457 passed (90.7%); mismatched 102, errored 34, skipped 0, unloadable 0. 117 failing check entries were listed; 116 carry an "OWNED by ... — already filed; skip it." marker and were skipped. The one below is the only failure in the whole run that is neither ALREADY FILED nor OWNED, and it sits under the `### logs` heading.

[mismatch] logs.insights-stats-bin-period-without-a-unit-rejected
  check_logs_insights_stats_bin_period_without_a_unit_rejected.py, line 146:
    assert got == expected, f"{_REFUSED!r} was refused with {got!r}; expected {expected!r}"
    AssertionError: 'stats count(*) as n by bin(5)' was refused with ('MalformedQueryException', 'Too Few Arguments ([89,111]) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <rid>; Proxy: null)'); expected ('MalformedQueryException', 'Too Few Arguments ([106,111]) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <rid>; Proxy: null)')

  Call under test: logs.StartQuery(logGroupNames=[<g>], startTime=<first-300>, endTime=<now+60>, queryString="stats count(*) as n by bin(5)").
  Span rule the check applies (derived, not recorded):
    prefix = 'SOURCE "<g>" START=<startTime*1000> END=<endTime*1000+999> | '
    first  = len(prefix) + queryString.index('bin(')   -> len(prefix) + 23
    last   = len(prefix) + queryString.rindex(')')     -> len(prefix) + 28
  In this run len(prefix) = 83, so the rule gives [106,111].
  Expected: HTTP 400, Code MalformedQueryException, Message 'Too Few Arguments ([106,111])' + the AWSLogs envelope (same request id as the actual response — the check reuses it, so the request id is explicitly not under test).
  Actual:   HTTP 400, Code MalformedQueryException, Message 'Too Few Arguments ([89,111])' + the same envelope. 89 = 83 + 6 = the offset of the `count(` token; the correct 106 = 83 + 23 = the offset of the `bin(` token. The end offset 111 agrees.
  Status, error code and envelope shape are therefore all correct; only the start offset in the message diverges.
  Left unverified behind the failure (the check stops at this assertion): that `stats count(*) as n by bin(5mins) as slot | sort slot asc` buckets the three planted events into 5-minute UTC slots as ('<slot1>','2'), ('<slot2>','1'), and that DescribeQueries lists the accepted query but never the refused one.

## Steps to Reproduce
Boot the emulator from this checkout and replay logs.insights-stats-bin-period-without-a-unit-rejected. By hand:

1. logs.CreateLogGroup(logGroupName=<g>) and logs.CreateLogStream(logGroupName=<g>, logStreamName='app').
2. Pick now_s = current epoch seconds; first = (now_s - 900) // 300 * 300; second = first + 300.
   logs.PutLogEvents(<g>, 'app', events at (first+10)*1000, (first+20)*1000, (second+10)*1000 with messages 'tick 0'..'tick 2'); assert no rejectedLogEventsInfo.
3. window = {logGroupNames: [<g>], startTime: first-300, endTime: now_s+60}.
4. logs.StartQuery(**window, queryString="stats count(*) as n by bin(5)").
   Expect: ClientError, HTTP 400, Code MalformedQueryException, Message 'Too Few Arguments ([F,L])' + ' (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <rid>; Proxy: null)', where
     prefix = 'SOURCE "<g>" START=<(first-300)*1000> END=<(now_s+60)*1000+999> | ',
     F = len(prefix) + 23 (offset of the `bin(` token), L = len(prefix) + 28 (offset of its closing `)`).
   Observe: the same code and envelope, but F reported as len(prefix) + 6 — the offset of the `count(` token — i.e. '[89,111]' where the rule gives '[106,111]' for a prefix of 83 characters.
5. Vary the log group name length and/or the window so len(prefix) changes: both offsets must shift by exactly that many characters; the divergence is the constant 17-character (23-6) shortfall in the start offset, not the absolute numbers of any one run.
6. Then logs.StartQuery(**window, queryString="stats count(*) as n by bin(5mins) as slot | sort slot asc") and poll GetQueryResults to 'Complete' -> rows [(slot(first),'2'), (slot(second),'1')]; DescribeQueries(logGroupName=<g>) must list that query and must not list the refused one.
