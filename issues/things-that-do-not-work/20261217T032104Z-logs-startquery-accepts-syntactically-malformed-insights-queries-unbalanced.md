Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-coalesce-unclosed-call-rejected logs.insights-concat-unterminated-literal-rejected logs.insights-filter-unterminated-regex-or-dangling-and-rejected logs.insights-frommillis-unclosed-parenthesis-rejected logs.insights-isempty-unbalanced-call-rejected logs.insights-ispresent-expression-or-unclosed-argument-rejected logs.insights-isvalidip-without-argument-or-unclosed-rejected logs.insights-stats-by-clause-left-open-rejected logs.insights-tomillis-on-a-period-or-unclosed-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-coalesce-unclosed-call-rejected|_rejection#24|AssertionError|raise AssertionError(f"{text!r} started as query {resp['queryId']!r}; StartQuery must refuse it")
Issue-Key: logs.insights-concat-unterminated-literal-rejected|_refused_with#25|AssertionError|raise AssertionError(f"{text!r} was accepted as query {answer['queryId']!r}; it must be refused")
Issue-Key: logs.insights-filter-unterminated-regex-or-dangling-and-rejected|_refused_with#25|AssertionError|raise AssertionError(f"StartQuery started a query it must refuse: {accepted!r}")
Issue-Key: logs.insights-frommillis-unclosed-parenthesis-rejected|_refusal#13|AssertionError|raise AssertionError(f"StartQuery accepted {request['queryString']!r}; AWS refuses it")
Issue-Key: logs.insights-isempty-unbalanced-call-rejected|_refusal#26|AssertionError|raise AssertionError(f"StartQuery accepted the malformed query {text!r}: {started!r}")
Issue-Key: logs.insights-ispresent-expression-or-unclosed-argument-rejected|_refused#15|AssertionError|raise AssertionError(f"StartQuery accepted {text!r} as a query; it must be refused")
Issue-Key: logs.insights-isvalidip-without-argument-or-unclosed-rejected|_rejection#17|AssertionError|raise AssertionError(f"StartQuery took a query it must refuse and answered {reply!r}")
Issue-Key: logs.insights-stats-by-clause-left-open-rejected|_refusal#14|AssertionError|raise AssertionError(f"the malformed query was accepted and started: {started!r}")
Issue-Key: logs.insights-tomillis-on-a-period-or-unclosed-rejected|_refusal#12|AssertionError|raise AssertionError(f"StartQuery accepted a query AWS refuses: {got!r}")
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# logs: StartQuery accepts syntactically malformed Insights queries (unbalanced calls, unterminated literals, open clauses) instead of refusing them with MalformedQueryException

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
Cause 1 of 1: the Insights query compiler does not reject queries that do not parse — nine checks across different functions all see StartQuery mint a queryId for a query AWS refuses at compile time.
AWS: recorded behavior only for the exact wording (the model gives only `MalformedQueryException`, documented as 'The query string is not valid') — StartQuery compiles the query string before starting anything and refuses an unparseable query with HTTP 400 MalformedQueryException; no query is started and DescribeQueries lists none. The affected inputs are all parse failures: an unclosed function call (`coalesce(primary, backup as pick`, `isempty(note as blank`, `fromMillis(epoch as stamp`, `isValidIp(` with no argument or left unclosed, `toMillis(` unclosed), an unterminated string literal (`concat(svc, '.v2) as tagged`), an unterminated regex or a dangling `and` in filter, and a `stats ... by` clause left open.
Emulator: every one of these is accepted — StartQuery answers HTTP 200 with a queryId (recorded ids are the emulator's sequential 00000000-0000-4000-8000-0000000000NN placeholders) and the query is started.
Why: a client that submits a mistyped query gets a queryId instead of the 400 that tells it the query is wrong; it then polls GetQueryResults for a query that cannot mean anything, and tooling that surfaces MalformedQueryException to the user (consoles, query editors, CI linting of saved queries) reports success for queries AWS will reject in production.
Fix: the Insights query parser/compiler invoked by StartQuery in the CloudWatch Logs handler — a query that fails to parse must be refused with MalformedQueryException before a query id is minted or any state is created.
Traces: logs.insights-coalesce-unclosed-call-rejected, logs.insights-concat-unterminated-literal-rejected, logs.insights-filter-unterminated-regex-or-dangling-and-rejected, logs.insights-frommillis-unclosed-parenthesis-rejected, logs.insights-isempty-unbalanced-call-rejected, logs.insights-ispresent-expression-or-unclosed-argument-rejected, logs.insights-isvalidip-without-argument-or-unclosed-rejected, logs.insights-stats-by-clause-left-open-rejected, logs.insights-tomillis-on-a-period-or-unclosed-rejected

## Evidence
All nine checks fail the same way — StartQuery returns a queryId where a MalformedQueryException is required:
  logs.insights-coalesce-unclosed-call-rejected: AssertionError: 'fields r, coalesce(primary, backup as pick' started as query '00000000-0000-4000-8000-000000000002'; StartQuery must refuse it
  logs.insights-concat-unterminated-literal-rejected: AssertionError: "fields pos, concat(svc, '.v2) as tagged | sort pos asc" was accepted as query '...0002'; it must be refused
  logs.insights-filter-unterminated-regex-or-dangling-and-rejected: AssertionError: StartQuery started a query it must refuse: {'queryId': '...0003', 'HTTPStatusCode': 200}
  logs.insights-frommillis-unclosed-parenthesis-rejected: AssertionError: StartQuery accepted 'fields fromMillis(epoch as stamp'; AWS refuses it
  logs.insights-isempty-unbalanced-call-rejected: AssertionError: StartQuery accepted the malformed query 'fields k, isempty(note as blank'
  logs.insights-ispresent-expression-or-unclosed-argument-rejected: AssertionError: StartQuery accepted 'filter ispresent(a * 2)' as a query; it must be refused
  logs.insights-isvalidip-without-argument-or-unclosed-rejected: AssertionError: StartQuery took a query it must refuse and answered {'queryId': '...0001'}
  logs.insights-stats-by-clause-left-open-rejected: AssertionError: the malformed query was accepted and started: '...0002'
  logs.insights-tomillis-on-a-period-or-unclosed-rejected: AssertionError: StartQuery accepted a query AWS refuses
Expected in every case: HTTP 400 MalformedQueryException and no started query (DescribeQueries empty).

## Steps to Reproduce
1. Create a log group with a few events.
2. Call StartQuery with any of the malformed strings above, e.g. queryString="fields r, coalesce(primary, backup as pick" or "fields pos, concat(svc, '.v2) as tagged | sort pos asc" or "stats count(*) by" left open.
3. The emulator returns 200 with a queryId instead of refusing with MalformedQueryException; DescribeQueries lists the started query.
