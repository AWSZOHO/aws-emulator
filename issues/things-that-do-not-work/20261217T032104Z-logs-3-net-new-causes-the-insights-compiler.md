Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-jsonparse-scalar-json-text-yields-no-map-or-list logs.insights-jsonparse-yields-no-value-for-malformed-json-text logs.insights-replace-takes-regex-metacharacters-and-dollar-groups-literally logs.insights-stats-stddev-is-population-and-count-of-a-field-skips-events-without-it
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: cloudwatch-logs|StartQuery|MalformedQueryException
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# logs: 3 net-new causes — the Insights compiler does not know the functions jsonStringify, regexReplace and variance

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
Three CloudWatch Logs Insights functions the emulator's compiler rejects outright as unknown names, so every query using them is refused and the behaviour they implement cannot be reached at all. In each case AWS compiles the query and returns results; the emulator answers HTTP 400 MalformedQueryException `Unrecognized function name: <name> ([<span>]) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <id>; Proxy: null)`.

Cause 1 of 3: `jsonStringify` is not implemented. AWS: recorded behavior only — jsonStringify renders a value back to JSON text and is used to show what jsonParse produced (a scalar JSON text yields no map or list; malformed JSON text yields no value at all). Emulator: `Unrecognized function name: jsonStringify`.
Checks: logs.insights-jsonparse-scalar-json-text-yields-no-map-or-list, logs.insights-jsonparse-yields-no-value-for-malformed-json-text

Cause 2 of 3: `regexReplace` is not implemented. AWS: recorded behavior only — regexReplace takes its pattern and `$`-group replacement literally in the ways the check pins. Emulator: `Unrecognized function name: regexReplace`.
Check: logs.insights-replace-takes-regex-metacharacters-and-dollar-groups-literally

Cause 3 of 3: `variance` is not implemented. AWS: recorded behavior only — variance is an Insights stats aggregate (stddev is its population square root). Emulator: `Unrecognized function name: variance`.
Check: logs.insights-stats-stddev-is-population-and-count-of-a-field-skips-events-without-it

Why: a client whose saved query uses any of these three gets a hard 400 instead of results — dashboards and scheduled queries fail, and the failure reads as 'your query is malformed' when the query is valid CloudWatch Logs Insights.
Fix: the Insights function registry and evaluator behind StartQuery/GetQueryResults in the CloudWatch Logs handler — register and implement jsonStringify, regexReplace and variance.

## Evidence
logs.insights-jsonparse-scalar-json-text-yields-no-map-or-list:
  botocore.errorfactory.MalformedQueryException: An error occurred (MalformedQueryException) when calling the StartQuery operation: Unrecognized function name: jsonStringify ([126,143]) (Service: AWSLogs; Status Code: 400; ...)
logs.insights-jsonparse-yields-no-value-for-malformed-json-text:
  ... Unrecognized function name: jsonStringify ([160,175]) ...
logs.insights-replace-takes-regex-metacharacters-and-dollar-groups-literally:
  ... Unrecognized function name: regexReplace ([362,386]) ...
logs.insights-stats-stddev-is-population-and-count-of-a-field-skips-events-without-it:
  ... Unrecognized function name: variance ([143,155]) ...
Expected: the queries compile and return results.

## Steps to Reproduce
Against a log group with events, call StartQuery with a query using jsonStringify(jsonParse(@message)), one using regexReplace(field, '<pattern>', '$1'), and one using stats variance(x) — each is refused MalformedQueryException 'Unrecognized function name: <name>'.
