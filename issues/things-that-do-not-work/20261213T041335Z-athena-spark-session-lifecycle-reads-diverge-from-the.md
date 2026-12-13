Issue-Source: trace-sweep-divergence
Issue-Trace: athena-spark-connect-session-endpoint-and-status-lifecycle
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-spark-connect-session-endpoint-and-status-lifecycle athena-spark-session-start-inspect-terminate athena-notebook-session-listing-and-presigned-url athena-spark-session-executor-listing
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|GetSessionStatus|2xx->2xx|$.Status.StateChangeReason
Issue-Key: athena|GetSession|2xx->2xx|$.Status.StateChangeReason
Issue-Key: athena|GetSessionStatus|2xx->2xx|$.Status.EndDateTime
Issue-Key: athena|StartSession|2xx->2xx|$.SessionARN
Issue-Key: athena|StartSession|2xx->2xx|$.SessionId
Issue-Key: athena|ListSessions|2xx->2xx|$.Sessions[*]
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: c5a99d3a0a7ffe728d75ed2c1631cdeda500400c

# athena: Spark session lifecycle reads diverge from the recorded responses (termination reason, EndDateTime, session-id shape, terminated session still listed)

> _Note: this issue was identified against the code base at commit `c5a99d3a0a7ffe728d75ed2c1631cdeda500400c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSessionStatus, GetSession, StartSession, ListSessions

## Description
Four independent defects in the Athena interactive (Spark) session surface. Every status code is already right; what diverges is the content of the session projection that GetSession / GetSessionStatus / StartSession / ListSessions all render from. FOUR causes, all on service athena — all four must be closed before this issue is submitted.

=== Cause 1 of 4: SessionStatus.StateChangeReason after TerminateSession uses emulator-invented wording ===
Fixtures: athena-spark-connect-session-endpoint-and-status-lifecycle#task#8 (GetSessionStatus) and athena-spark-session-start-inspect-terminate#task#10 (GetSession).
AWS: Smithy (services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json) models SessionStatus.StateChangeReason as DescriptionString @length(min 1, max 1024), documented "The reason for the session state change (for example, canceled because the session was terminated)." The exact text for the user-requested-termination class is not in the model, so: recorded behavior only — for a session driven to TERMINATED by TerminateSession, both GetSessionStatus and GetSession return Status.StateChangeReason exactly "Termination requested by user". That string is entirely FIXED text for this state-change class: it has no variable part (no session id, workgroup, user or timestamp interpolated).
Emulator: returns Status.StateChangeReason = "Session was terminated per request" from the GetSessionStatus and GetSession reads. HTTP 200 and the rest of SessionStatus match. Note the emulator is also self-inconsistent: the ListSessions summary for the same terminated session (see cause 4 evidence) does carry "Termination requested by user", so only the single-session read path mints the wrong text.
Why: StateChangeReason is the human- and machine-readable explanation a client surfaces or matches on to distinguish a deliberate teardown from a failure or an idle-timeout reap. A client that classifies session endings by this reason string (dashboards, retry policies that only re-start sessions that died unexpectedly, test assertions on an orderly shutdown) sees an unknown reason and treats an intentional termination as an anomaly, re-starting sessions or alerting on a clean shutdown.
Fix: the session-status projection shared by the GetSessionStatus and GetSession handlers (the place where the terminate transition records its reason), so that the user-requested termination path records the AWS text verbatim. The TerminateSession handler's state transition is the single writer of that reason; the two readers must not rewrite it.
Traces: athena-spark-connect-session-endpoint-and-status-lifecycle#task#8; athena-spark-session-start-inspect-terminate#task#10.

=== Cause 2 of 4: SessionStatus.EndDateTime is populated for a session that has not ended ===
Fixtures: athena-notebook-session-listing-and-presigned-url#task#7 (GetSessionStatus); same cluster also covers athena-spark-session-executor-listing#task#6.
AWS: Smithy models SessionStatus.EndDateTime as a Date timestamp documented "The date and time that the session ended." — it is an optional member that only has a meaning once the session has ended (compare IdleSinceDateTime, explicitly documented as "Can be empty if the session is not currently idle"). In the recording the GetSessionStatus response for the session at this point in the lifecycle carries no end time at all (compared value epoch 0). The requirement is the rule, not the number: EndDateTime is reported only for a session in an ended state, and carries the instant that session ended.
Emulator: returns a real wall-clock end time on a session that has not ended — Status.EndDateTime = 1797135875.607 against an expected 0/absent, with HTTP 200 and State unchanged. Hypothesis: the projection fills EndDateTime from the session's last-modified instant unconditionally instead of only on the transition into TERMINATING/TERMINATED/FAILED.
Why: EndDateTime is the field clients use to decide whether a session is over and to compute session duration and billing/idle windows. A live session that advertises an end time reads as finished: pollers stop waiting and abandon a session that is actually about to go IDLE, duration arithmetic yields near-zero or negative lifetimes, and reconciliation logic garbage-collects resources still in use.
Fix: the session-status projection / state model behind GetSessionStatus (and the same projection used by GetSession and the ListSessions summaries) — EndDateTime must be left unset until the session reaches an ended state, and then set once to the instant of that transition rather than tracking last-modified.
Traces: athena-notebook-session-listing-and-presigned-url#task#7; athena-spark-session-executor-listing#task#6.

=== Cause 3 of 4: StartSession mints a SessionId in a shape AWS never issues, and embeds it in SessionARN ===
Fixture: athena-spark-session-start-inspect-terminate#task#4 (StartSession).
AWS: Smithy models StartSessionResponse.SessionId as SessionId (string, @length min 1 max 256) with no pattern, so the identifier's lexical form is recorded behavior only: across this corpus an Athena session identifier is a 36-character lowercase hyphenated UUID — e.g. the Spark calculation fixture's own result prefix s3://<bucket>/calc/session/78764a3b-fff9-4269-ae5b-ea215899becb/<calculation-uuid>/results embeds one. The recorded StartSession response's SessionId satisfies that shape, and the session ARN built from it has the form arn:aws:athena:<region>:<account>:workgroup/<workgroup-name>/session/<session-id> with the same identifier in the last segment. The identifier itself is a per-run value and is never a requirement; its SHAPE is.
Emulator: StartSession returns SessionId = "s-" followed by 32 hex characters (observed: s-a933d9082c124340a82ae0f03159a7be) and the same token in the session ARN's trailing segment (arn:aws:athena:us-west-2:000000000000:workgroup/<wg>/session/s-a933...). HTTP 200, and the ARN's region/account/workgroup prefix is correct — only the identifier's form diverges, and because every later read echoes the minted id, it propagates to GetSession/ListSessions/GetSessionEndpoint.
Why: clients and client-side tooling parse and route on this identifier: they split a session ARN on "/session/" and validate or key the suffix as a UUID, embed the session id in S3 result prefixes (calc/session/<session-id>/...) and in log/metric dimensions, and store it in UUID-typed columns. A non-UUID token fails that validation or silently keys records differently, so a session the emulator starts cannot be correlated to the artifacts a client builds for it.
Fix: the StartSession handler's identifier minting (the session id generator in the Athena session state), so a new session id is generated in AWS's recorded form; the SessionARN serializer should keep composing the ARN from that id rather than carrying a separate format.
Traces: athena-spark-session-start-inspect-terminate#task#4.

=== Cause 4 of 4: ListSessions with no StateFilter still lists the TERMINATED session ===
Fixture: athena-spark-session-start-inspect-terminate#task#11 (ListSessions).
AWS: Smithy documents ListSessions as listing "the sessions in a workgroup that are in an active state like CREATING, CREATED, IDLE, or BUSY", with ListSessionsRequest.StateFilter an optional httpQuery over SessionState (CREATING | CREATED | IDLE | BUSY | TERMINATING | TERMINATED | DEGRADED | FAILED) as the only way to select an ended state. So after the session reaches TERMINATED, GET /workgroups/{WorkGroup}/sessions with no StateFilter is 200 with an EMPTY Sessions list for a workgroup whose only session has ended — exactly what the recording shows (Sessions[0] absent).
Emulator: returns HTTP 200 with the terminated session still a member — Sessions[0] = {SessionId: s-a933..., Description: 'interactive analysis session', EngineVersion: {...Apache Spark version 3.5}, Status: {State: 'TERMINATED', StartDateTime/LastModifiedDateTime/EndDateTime: <per-run>, StateChangeReason: 'Termination requested by user'}} where the recording expects no such entry. (Ids, timestamps and the workgroup name are per-run values; the defect is that a summary whose Status.State is terminal is in the unfiltered page at all.)
Related open issue: 20261213T021351Z-athena-listsessions-without-a-statefilter-reports-ended-sessions.md describes the same behavior from the behavioral suite, but it carries no wire replay key, so this wire step is not covered by it and is filed here; fixing either should be verified by replaying this fixture step.
Why: a client that treats the unfiltered listing as the service's definition of "live" never converges — polling ListSessions to observe a teardown reports the session forever, per-workgroup active-session accounting over-counts so an idle workgroup looks busy and new sessions are refused, and reconciliation loops re-terminate already-ended sessions. Conversely, code that trusts the unfiltered page to be active-only hands a TERMINATED SessionId to StartCalculationExecution.
Fix: the ListSessions handler's selection predicate (the arm taken when the request names no StateFilter) must admit only the active states CREATING/CREATED/IDLE/BUSY and drop TERMINATING/TERMINATED/DEGRADED/FAILED, while an explicit StateFilter continues to select exactly the named state including TERMINATED; MaxResults/NextToken must be computed over the filtered set. ListNotebookSessions, which legitimately keeps ended sessions listed, must not change.
Traces: athena-spark-session-start-inspect-terminate#task#11.

## Evidence
Replay of trace set simparity-wire-aws-v1 (58 fixtures, 639 steps, 618 passed, 19 mismatched). The five net-new athena clusters, expected (recorded AWS) vs actual (emulator):

Cause 1 — GetSessionStatus, fixture athena-spark-connect-session-endpoint-and-status-lifecycle step task#8: status 200 both. $.Status.StateChangeReason: expected 'Termination requested by user', got 'Session was terminated per request'. Same divergence on GetSession, fixture athena-spark-session-start-inspect-terminate step task#10: $.Status.StateChangeReason expected 'Termination requested by user', got 'Session was terminated per request'. The expected string is fixed text for the user-terminated class; it interpolates nothing.

Cause 2 — GetSessionStatus, fixture athena-notebook-session-listing-and-presigned-url step task#7 (cluster also covers athena-spark-session-executor-listing step task#6): status 200 both. $.Status.EndDateTime: expected 0.0 (no end time recorded for a session that has not ended), got 1797135875.607 (a current wall-clock epoch-seconds value; the specific number is per-run, the defect is that any end time is reported).

Cause 3 — StartSession, fixture athena-spark-session-start-inspect-terminate step task#4: status 200 both. $.SessionId: recorded shape (36-char lowercase UUID) vs got 's-a933d9082c124340a82ae0f03159a7be'. $.SessionARN: expected 'arn:aws:athena:us-west-2:000000000000:workgroup/sim2real-probe-athena-spark-999209da/session/<recorded-shape>' vs got '...:workgroup/sim2real-probe-athena-spark-999209da/session/s-a933d9082c124340a82ae0f03159a7be' — ARN prefix correct, trailing identifier segment the wrong shape. Corroborating recorded shape in the same corpus: the Spark calculation result prefix 's3://<bucket>/calc/session/78764a3b-fff9-4269-ae5b-ea215899becb/<calc-id>/results'.

Cause 4 — ListSessions, fixture athena-spark-session-start-inspect-terminate step task#11: status 200 both. $.Sessions[0]: expected absent (empty Sessions after the only session terminated), got {'SessionId': 's-a933d9082c124340a82ae0f03159a7be', 'Description': 'interactive analysis session', 'EngineVersion': {'SelectedEngineVersion': 'Apache Spark version 3.5', 'EffectiveEngineVersion': 'Apache Spark version 3.5', 'Category': 'Spark'}, 'Status': {'StartDateTime': 1797134883.002, 'LastModifiedDateTime': 1797134893.561, 'EndDateTime': 1797134893.561, 'State': 'TERMINATED', 'StateChangeReason': 'Termination requested by user'}}.

## Steps to Reproduce
Causes 1, 3 and 4 (fixture athena-spark-session-start-inspect-terminate / athena-spark-connect-session-endpoint-and-status-lifecycle):
1. CreateWorkGroup with Configuration.EngineVersion.SelectedEngineVersion set to a Spark engine version, an ExecutionRole and a ResultConfiguration.OutputLocation.
2. StartSession(WorkGroup=<wg>, Description='interactive analysis session', EngineConfiguration={CoordinatorDpuSize, MaxConcurrentDpus, DefaultExecutorDpuSize}). Inspect SessionId and the returned session ARN -> CAUSE 3: SessionId is 's-'+32 hex instead of AWS's recorded UUID shape, and that token is the ARN's trailing /session/<id> segment.
3. Poll GetSessionStatus until State='IDLE'.
4. TerminateSession(SessionId=<sid>), then GetSessionStatus(SessionId=<sid>) and GetSession(SessionId=<sid>) once State='TERMINATED' -> CAUSE 1: Status.StateChangeReason is 'Session was terminated per request'; AWS returns 'Termination requested by user'.
5. ListSessions(WorkGroup=<wg>) with no StateFilter -> CAUSE 4: the terminated session is still in Sessions; AWS returns it empty. ListSessions(WorkGroup=<wg>, StateFilter='TERMINATED') must still carry it, and ListNotebookSessions must keep listing it.

Cause 2 (fixtures athena-notebook-session-listing-and-presigned-url, athena-spark-session-executor-listing):
6. Start a session in a Spark/notebook workgroup and, while it is still in a non-ended state (CREATING/CREATED/IDLE/BUSY), call GetSessionStatus(SessionId=<sid>).
7. Observed: Status.EndDateTime carries a wall-clock timestamp. Expected: EndDateTime is absent/unset until the session actually ends, and only then carries the instant of that transition.
