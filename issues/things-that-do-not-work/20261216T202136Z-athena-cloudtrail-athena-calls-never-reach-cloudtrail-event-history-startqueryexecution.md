Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena__cloudtrail.query-denied-by-workgroup-scoped-policy-is-audited-as-access-denied athena__cloudtrail.query-without-output-location-rejected-and-audited athena__cloudtrail.query-without-output-location-rejected-and-audited-with-its-error athena__cloudtrail.reused-request-token-with-changed-query-rejected-and-audited athena__cloudtrail.terminate-session-event-records-session-id athena__cloudtrail.terminate-session-is-audited-with-its-session-id-and-state
Issue-Key: athena__cloudtrail.query-denied-by-workgroup-scoped-policy-is-audited-as-access-denied|_trail_records#42|AssertionError|raise AssertionError(
Issue-Key: athena__cloudtrail.query-without-output-location-rejected-and-audited|_records#24|AssertionError|raise AssertionError(
Issue-Key: athena__cloudtrail.query-without-output-location-rejected-and-audited-with-its-error|_trail_records#32|AssertionError|raise AssertionError(
Issue-Key: athena__cloudtrail.reused-request-token-with-changed-query-rejected-and-audited|_trail_records#32|AssertionError|raise AssertionError(
Issue-Key: athena__cloudtrail.terminate-session-event-records-session-id|_find_event#34|AssertionError|raise AssertionError(f"no {name} record for this run's session within {budget_s:.0f}s")
Issue-Key: athena__cloudtrail.terminate-session-is-audited-with-its-session-id-and-state|_trail_record#34|AssertionError|raise AssertionError(f"event history holds no TerminateSession record {request_id!r}")
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# Athena calls never reach CloudTrail event history (StartQueryExecution, TerminateSession)

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
LookupEvents

## Description
Cause 1 of 1: no Athena management event is recorded in CloudTrail event history. Six checks that locate the record by the call's RequestId or by EventName find none, for served and for refused calls alike.

AWS: Athena is CloudTrail-supported; StartQueryExecution and TerminateSession appear in event history with eventSource athena.amazonaws.com, the request id of the SDK call as eventID/requestID, the workgroup/session id in requestParameters, and on refusals errorCode/errorMessage — e.g. AccessDeniedException "You are not authorized to perform: athena:StartQueryExecution on the resource. After your AWS administrator or you have updated your permissions, please try again." and InvalidRequestException "Idempotent parameters do not match" for a reused ClientRequestToken, where the only variable part is the operation/resource naming. Smithy models these errors on the Athena operations; the audit record's presence is recorded behavior only.

Emulator: event history holds none of them — "event history holds 0 of the 2 StartQueryExecution records by request id", "0 of the 3 ... by request id", "StartQueryExecution records for this workgroup did not settle within 5s: []", "no TerminateSession record for this run's session within 5s", "event history holds no TerminateSession record '<request id>'".

Why: a client cannot audit who ran or was denied a query, or correlate a query's SDK request id with its audit record; access-denied and idempotency refusals leave no trace at all.

Fix: the CloudTrail event-history recorder/state — Athena operations must emit management events keyed by the call's request id, including refused calls with their errorCode/errorMessage.

Traces: the six athena__cloudtrail checks in trace_ids.

## Evidence
Expected: a LookupEvents record per Athena call, found by the SDK RequestId (2 of 2, 3 of 3) or by EventName/session id.
Actual: zero records in every case — e.g. "event history holds 0 of the 2 StartQueryExecution records by request id ['343d1b10-...', '9e53e3fd-...']"; "event history holds no TerminateSession record 'ee5da95c-...'".

## Steps to Reproduce
1. Create a workgroup; run StartQueryExecution (accepted, denied by policy, and refused for a missing output location / reused request token).
2. Start and TerminateSession on a session.
3. Poll cloudtrail LookupEvents for those EventNames and match on the SDK RequestId.
4. Observe no records appear.
