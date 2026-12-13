Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: athena.session-full-lifecycle athena.session-lifecycle-start-get-status-endpoint-terminate athena.start-session-token-reuse-keeps-first-engine-and-outlives-session
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena.session-full-lifecycle|run#33|AssertionError|assert session_id not in by_id_after, (
Issue-Key: athena.session-lifecycle-start-get-status-endpoint-terminate|run#26|AssertionError|assert session_id not in remaining, f"{session_id} still in ListSessions after termination"
Issue-Key: athena.start-session-token-reuse-keeps-first-engine-and-outlives-session|run#26|AssertionError|assert active == [], f"after the repeat the workgroup lists {len(active)} active session(s); expected none"
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: f77085a45f0141aecf849fc9e02f83f253c5a2cb

# athena: ListSessions without a StateFilter reports ended sessions (TERMINATED/FAILED) instead of only the active states, so a terminated session never leaves the workgroup listing

> _Note: this issue was identified against the code base at commit `f77085a45f0141aecf849fc9e02f83f253c5a2cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListSessions

## Description
Cause 1 of 1: ListSessions called WITHOUT the opt-in StateFilter member returns every session the workgroup ever held, including sessions that have reached a terminal state, instead of only the sessions in an active state.

Failing check ids for this cause: athena.session-full-lifecycle, athena.session-lifecycle-start-get-status-endpoint-terminate, athena.start-session-token-reuse-keeps-first-engine-and-outlives-session.

AWS: Smithy (services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json) documents ListSessions as "Lists the sessions in a workgroup that are in an active state like CREATING, CREATED, IDLE, or BUSY. Newer sessions are listed first; older sessions are listed later." ListSessionsRequest.StateFilter is an optional httpQuery filter over SessionState (BUSY | CREATED | CREATING | DEGRADED | FAILED | IDLE | TERMINATED | TERMINATING); naming a state narrows the listing to that state, and that is the ONLY way to see an ended session. So the unfiltered default set is the active states, not "all states": after TerminateSession settles, GET /workgroups/{WorkGroup}/sessions with no StateFilter is 200 with the session absent from Sessions, while the same call with StateFilter=TERMINATED is 200 and still carries it. GetSession/GetSessionStatus remain the reads that report the terminal state; the listing is not one of them.

Emulator: the unfiltered listing keeps the ended session. In the replay, after TerminateSession and GetSessionStatus settling on State=TERMINATED, ListSessions(WorkGroup=<spark wg>) still returned that SessionId, with its full summary carrying Status.State='TERMINATED' and an EndDateTime/StateChangeReason ('Termination requested by user'). Reported as: "expected ListSessions to exclude the TERMINATED session '<session-id>', but it was still present"; "<session-id> still in ListSessions after termination"; and, in the idempotency check, "after the repeat the workgroup lists 1 active session(s); expected none". The status code and shape are right — only the membership of the unfiltered result set diverges; the behavior is deliberate in the handler, whose comment states the no-filter case "reports the workgroup's sessions whatever state each is in — including the ones a session ENDS in".

Why: a client that uses the unfiltered listing as the service's own definition of "live" is wrong on every count. Polling ListSessions to observe a teardown never converges (the session is reported forever), per-workgroup active-session accounting and concurrency gating over-count (an idle workgroup looks busy, so a client refuses to start or scale a new session), and reconciliation loops that terminate whatever ListSessions returns re-issue TerminateSession against already-ended sessions indefinitely. Conversely, code that trusts the unfiltered page to be active-only and skips reading Status will hand a TERMINATED SessionId to StartCalculationExecution. Note that ListNotebookSessions legitimately KEEPS terminated sessions listed (its summary carries no status), so the fix must change ListSessions only.

Fix: the ListSessions handler's selection predicate — the state_filter match that short-circuits to `true` when the request names no filter. It belongs there (or in the session-state projection it calls) and must, when StateFilter is absent, admit only sessions whose composed state is an active one (CREATING, CREATED, IDLE, BUSY) and drop the ended/unhealthy ones (TERMINATING, TERMINATED, FAILED, DEGRADED) — while an explicit StateFilter continues to select exactly the named state, including TERMINATED. Pagination and the NextToken minting must be computed over the already-filtered set so page sizes and tokens stay consistent. ListNotebookSessions must be left as-is.

Traces: athena.session-full-lifecycle (asserts ListSessions excludes the session once GetSessionStatus reports TERMINATED); athena.session-lifecycle-start-get-status-endpoint-terminate (same assertion, and additionally asserts the session REMAINS in ListNotebookSessions); athena.start-session-token-reuse-keeps-first-engine-and-outlives-session (after a ClientRequestToken repeat that returns the ended session, expects the unfiltered listing to be empty and StateFilter='TERMINATED' to carry exactly that session). Emulator source: services/service-com-amazonaws-athena-amazonathena/src/ops/list_sessions.rs lines 237-257 (the `None => true` arm) and the module doc at lines 4-11 that states the all-states intent.

## Evidence
Expected (AWS, per the ListSessions doc trait): after TerminateSession settles, ListSessions(WorkGroup=<spark workgroup>) with no StateFilter -> HTTP 200, Sessions does NOT contain the terminated SessionId; ListSessions(..., StateFilter='TERMINATED') -> HTTP 200 with that SessionId present; ListNotebookSessions(NotebookId=...) still lists it.

Actual (emulator): ListSessions with no StateFilter -> HTTP 200 and the terminated session is still a member, e.g. {'SessionId': '6bba0322-...', 'EngineVersion': {'SelectedEngineVersion': 'PySpark engine version 3', 'EffectiveEngineVersion': 'PySpark engine version 3'}, 'NotebookVersion': 'Athena notebook version 1', 'Status': {'StartDateTime': ..., 'LastModifiedDateTime': ..., 'EndDateTime': ..., 'State': 'TERMINATED', 'StateChangeReason': 'Termination requested by user'}} (the session id, timestamps and workgroup name are per-run values; the defect is that a summary whose Status.State is a terminal state is a member of the unfiltered page at all).

Check assertions that caught it:
- athena.session-full-lifecycle: AssertionError: expected ListSessions to exclude the TERMINATED session '<uuid>', but it was still present: {...'State': 'TERMINATED'...}
- athena.session-lifecycle-start-get-status-endpoint-terminate: AssertionError: <uuid> still in ListSessions after termination
- athena.start-session-token-reuse-keeps-first-engine-and-outlives-session: AssertionError: after the repeat the workgroup lists 1 active session(s); expected none

## Steps to Reproduce
1. CreateWorkGroup with Configuration.EngineVersion.SelectedEngineVersion='PySpark engine version 3', an ExecutionRole and a ResultConfiguration.OutputLocation (a Spark/interactive workgroup).
2. StartSession(WorkGroup=<wg>, EngineConfiguration={CoordinatorDpuSize:1, MaxConcurrentDpus:2, DefaultExecutorDpuSize:1}); poll GetSessionStatus until State='IDLE'.
3. ListSessions(WorkGroup=<wg>) with no StateFilter -> the session is listed with Status.State='IDLE' (correct).
4. TerminateSession(SessionId=<sid>); poll GetSessionStatus until Status.State='TERMINATED'.
5. ListSessions(WorkGroup=<wg>) with no StateFilter again. Observed: the terminated SessionId is still in Sessions with Status.State='TERMINATED'. Expected: it is absent (only CREATING/CREATED/IDLE/BUSY sessions are listed).
6. ListSessions(WorkGroup=<wg>, StateFilter='TERMINATED') -> must still carry it; ListNotebookSessions(NotebookId=<nb>) -> must still carry it (both behaviors are correct today and must not regress).
