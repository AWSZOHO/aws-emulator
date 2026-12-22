Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appsync__logs.event-api-logging-role-granting-only-its-log-group-logs-publish appsync__logs.graphql-logging-role-scoped-to-api-log-groups-delivers-request-logs
Issue-Key: appsync__logs.event-api-logging-role-granting-only-its-log-group-logs-publish|run#28|AssertionError|assert request_id, "the publish response carried no x-amzn-RequestId header"
Issue-Key: appsync__logs.graphql-logging-role-scoped-to-api-log-groups-delivers-request-logs|run#27|AssertionError|assert "GraphQLFieldRuntimeError" in {e.get("logType") for e in first_events}, (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.appsync#AWSDeepdishControlPlaneService com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# appsync__logs: 2 net-new causes — the Event API publish response carries no x-amzn-RequestId header, and fieldLogLevel ERROR never emits a GraphQLFieldRuntimeError entry

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AppSync Event API publish (HTTP POST to the event endpoint) / GraphQL request logging

## Description
Two independent defects in the AppSync emulator, both reached through its data plane.

Cause 1 of 2: the Event API publish response carries no x-amzn-RequestId header.
AWS: recorded behavior only — every AppSync data-plane HTTP response (the Event API publish endpoint included) carries an `x-amzn-RequestId` response header holding the request's id; the check reads it off the publish response to correlate the published event with the delivered log entries.
Emulator: the publish is answered without any `x-amzn-RequestId` header at all, so the check fails at `assert request_id, "the publish response carried no x-amzn-RequestId header"`.
Why: a client that correlates a publish with its CloudWatch Logs entries (or that logs the request id for support) has nothing to correlate on; AWS SDK/CLI retry and tracing tooling also loses the request id for the call.
Fix: the AppSync Event API data-plane response serializer — it must emit x-amzn-RequestId on every response, taking the value from the per-request id the emulator already mints.
Traces: appsync__logs.event-api-logging-role-granting-only-its-log-group-logs-publish

Cause 2 of 2: field-level request logging never emits a GraphQLFieldRuntimeError log type for a resolver that errors.
AWS: recorded behavior only — with `fieldLogLevel: ERROR` on a GraphQL API's log config, a query whose field raises puts a field event into the API's log group whose `logType` is `GraphQLFieldRuntimeError` (alongside RequestMapping/ResponseMapping entries), carrying the erroring field's `path`.
Emulator: for the erroring field the only log types delivered are ['RequestMapping', 'ResponseMapping']; no GraphQLFieldRuntimeError entry is ever written.
Why: a client relying on field-level error logging to detect resolver failures (dashboards, metric filters and subscription filters keyed on GraphQLFieldRuntimeError) sees a clean API — resolver errors are silently invisible, and the later leg of the check that proves a clean query logs none of the error types cannot even be evaluated.
Fix: the AppSync GraphQL request-logging emitter (the component that writes field-level entries to the API's log group) must classify a field that raised as logType GraphQLFieldRuntimeError.
Traces: appsync__logs.graphql-logging-role-scoped-to-api-log-groups-delivers-request-logs

## Evidence
Cause 1 — appsync__logs.event-api-logging-role-granting-only-its-log-group-logs-publish:
  AssertionError: the publish response carried no x-amzn-RequestId header
  Expected: the publish response carries an x-amzn-RequestId header whose value is the request id.
  Actual: header absent.

Cause 2 — appsync__logs.graphql-logging-role-scoped-to-api-log-groups-delivers-request-logs:
  assert "GraphQLFieldRuntimeError" in {e.get("logType") for e in first_events}
  AssertionError: the erroring field's log types were ['RequestMapping', 'ResponseMapping']
  Expected: the set of logTypes for the erroring field's events includes 'GraphQLFieldRuntimeError'.
  Actual: only RequestMapping and ResponseMapping entries delivered.

## Steps to Reproduce
1. Create an AppSync Event API with a CloudWatch logging role scoped to its own log group; publish an event to the API's event endpoint over HTTP and read the response headers — x-amzn-RequestId is absent.
2. Create a GraphQL API with logConfig fieldLogLevel=ERROR and a resolver field that raises; POST a query selecting that field, then read the API's log group (/aws/appsync/apis/<apiId>) for events naming the request id — no event carries logType GraphQLFieldRuntimeError.
