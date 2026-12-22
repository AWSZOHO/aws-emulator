Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-abs-call-as-sort-key-rejected logs.insights-datefloor-period-past-its-unit-cap-rejected logs.insights-greatest-string-operand-type-mismatch-rejected logs.insights-latest-in-filter-or-without-parentheses-rejected logs.insights-source-unknown-log-groups-keyword-rejected logs.insights-strcontains-numeric-search-value-rejected logs.insights-unnest-of-two-source-lists-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-abs-call-as-sort-key-rejected|_refusal#10|AssertionError|raise AssertionError(f"StartQuery accepted a query AWS refuses and answered {answer!r}")
Issue-Key: logs.insights-datefloor-period-past-its-unit-cap-rejected|_refusal#10|AssertionError|raise AssertionError(f"StartQuery accepted a query AWS refuses and answered {answer!r}")
Issue-Key: logs.insights-greatest-string-operand-type-mismatch-rejected|_refusal#11|AssertionError|raise AssertionError(f"StartQuery accepted {request['queryString']!r}; AWS refuses it")
Issue-Key: logs.insights-latest-in-filter-or-without-parentheses-rejected|_turned_down#17|AssertionError|raise AssertionError(f"StartQuery took {query!r} and returned {started['queryId']!r}; it must refuse it")
Issue-Key: logs.insights-source-unknown-log-groups-keyword-rejected|_turned_away#16|AssertionError|raise AssertionError(f"StartQuery ran {request['queryString']!r}: {running!r}")
Issue-Key: logs.insights-strcontains-numeric-search-value-rejected|_refusal#11|AssertionError|raise AssertionError(f"StartQuery accepted {request['queryString']!r}; AWS refuses it")
Issue-Key: logs.insights-unnest-of-two-source-lists-rejected|_refusal#14|AssertionError|raise AssertionError(f"StartQuery was expected to refuse the query but returned {accepted!r}")
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# logs: 7 net-new causes — StartQuery accepts semantically invalid Insights queries (abs as sort key, over-cap datefloor period, mixed-type greatest, latest outside stats, unknown logGroups keyword, numeric strcontains needle, two-list unnest)

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
Seven distinct semantic validations the Insights compiler does not perform. Each query parses but AWS refuses it at compile time with HTTP 400 MalformedQueryException and no query started; the emulator answers HTTP 200 with a queryId every time (recorded ids are the emulator's sequential 00000000-0000-4000-8000-0000000000NN placeholders).

Cause 1 of 7: a function call used as a sort key. AWS refuses `sort abs(...)`; the sort command takes field names, not call expressions. Emulator: accepted and started.
Check: logs.insights-abs-call-as-sort-key-rejected

Cause 2 of 7: a datefloor period past its unit's cap. AWS refuses a dateFloor period larger than the unit permits. Emulator: accepted and started.
Check: logs.insights-datefloor-period-past-its-unit-cap-rejected

Cause 3 of 7: greatest() over operands of mixed types. AWS refuses `greatest(low, 'a')` — a string literal beside a numeric field is a type mismatch. Emulator: accepted and started.
Check: logs.insights-greatest-string-operand-type-mismatch-rejected

Cause 4 of 7: `latest` used outside a parenthesised aggregate. AWS refuses `stats latest amt by host` (the aggregate needs its parentheses). Emulator: accepted and started.
Check: logs.insights-latest-in-filter-or-without-parentheses-rejected

Cause 5 of 7: an unknown keyword in a SOURCE clause. AWS refuses `SOURCE logGroups(prefix: [...])` — `prefix` is not a logGroups keyword. Emulator: accepted and started.
Check: logs.insights-source-unknown-log-groups-keyword-rejected

Cause 6 of 7: a numeric search value for strcontains. AWS refuses `strcontains(label, 5)` — the needle must be a string. Emulator: accepted and started.
Check: logs.insights-strcontains-numeric-search-value-rejected

Cause 7 of 7: unnest over two source lists. AWS refuses an unnest naming two lists at once. Emulator: accepted and started.
Check: logs.insights-unnest-of-two-source-lists-rejected

AWS (all seven): recorded behavior only for the exact wording — the model exposes only MalformedQueryException ('The query string is not valid'); what is recorded is the 400 refusal and the absence of a started query.
Why: a client gets a queryId for a query that cannot produce the result it asked for and then polls results that are empty or wrong, instead of the 400 that names the mistake; query editors and CI that validate saved queries against the service pass queries real CloudWatch Logs will reject.
Fix: the semantic/type-checking stage of the Insights query compiler behind StartQuery in the CloudWatch Logs handler (sort-key kinds, period caps, operand typing, aggregate placement, SOURCE keyword set, unnest arity) — refuse with MalformedQueryException before minting a query id.

## Evidence
logs.insights-abs-call-as-sort-key-rejected: AssertionError: StartQuery accepted a query AWS refuses and answered {'queryId': '00000000-0000-4000-8000-000000000001', 'HTTPStatusCode': 200}
logs.insights-datefloor-period-past-its-unit-cap-rejected: AssertionError: StartQuery accepted a query AWS refuses and answered {'queryId': '...0001', 'HTTPStatusCode': 200}
logs.insights-greatest-string-operand-type-mismatch-rejected: AssertionError: StartQuery accepted "fields greatest(low, 'a') as top"; AWS refuses it
logs.insights-latest-in-filter-or-without-parentheses-rejected: AssertionError: StartQuery took 'stats latest amt by host' and returned '...0001'; it must refuse it
logs.insights-source-unknown-log-groups-keyword-rejected: AssertionError: StartQuery ran "SOURCE logGroups(prefix: ['<group>']) | stats count(*) as hits": {'queryId': '...0002', 'HTTPStatusCode': 200}
logs.insights-strcontains-numeric-search-value-rejected: AssertionError: StartQuery accepted 'fields strcontains(label, 5) as hit'; AWS refuses it
logs.insights-unnest-of-two-source-lists-rejected: AssertionError: StartQuery was expected to refuse the query but returned {'queryId': '...0003', 'HTTPStatusCode': 200}
Expected in every case: HTTP 400 MalformedQueryException, no query started.

## Steps to Reproduce
Against a log group with a few events, call StartQuery with each of: "fields n | sort abs(n) desc"; a dateFloor whose period exceeds its unit cap; "fields greatest(low, 'a') as top"; "stats latest amt by host"; "SOURCE logGroups(prefix: ['<group>']) | stats count(*) as hits"; "fields strcontains(label, 5) as hit"; an unnest naming two source lists. Each returns 200 with a queryId instead of MalformedQueryException.
