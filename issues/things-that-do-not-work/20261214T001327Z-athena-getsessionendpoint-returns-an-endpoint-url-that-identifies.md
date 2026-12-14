Issue-Source: trace-sweep-divergence
Issue-Trace: athena-spark-connect-session-endpoint-and-status-lifecycle
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-spark-connect-session-endpoint-and-status-lifecycle
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|GetSessionEndpoint|2xx->2xx|$.EndpointUrl
Issue-Finder-Service: com.amazonaws.athena#AmazonAthena
Issue-Trace-Services: com.amazonaws.athena#AmazonAthena
Issue-Commit: 8b8e4e521c4e4267b8b6a08b767b2822bb8f0222

# athena: GetSessionEndpoint returns an endpoint URL that identifies no session

> _Note: this issue was identified against the code base at commit `8b8e4e521c4e4267b8b6a08b767b2822bb8f0222`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSessionEndpoint

## Description
One cause, on service athena.

=== Cause 1 of 1: GetSessionEndpoint.EndpointUrl is the emulator's own data-listener socket address instead of a session-scoped Athena session endpoint ===
Fixture: athena-spark-connect-session-endpoint-and-status-lifecycle#task#6 (GetSessionEndpoint).

AWS: Smithy (services/service-com-amazonaws-athena-amazonathena/smithy-model/com-amazonaws-athena-amazonathena.json) models GetSessionEndpoint as GET /sessions/{SessionId}/endpoint -> 200 with GetSessionEndpointResponse.EndpointUrl a @required String documented "The endpoint for connecting to the session." (plus the required AuthToken / AuthTokenExpirationTime). The model carries no @pattern for EndpointUrl, so its lexical form is recorded behavior only: AWS returns an https URL whose FIRST host label is the identifier of the session that was asked for, followed by the fixed, region-scoped suffix ".sessions.athena.<region>.amazonaws.com" — i.e. https://<session-id>.sessions.athena.<region>.amazonaws.com. In this recording that is https://s-6c40787ac4b44c3789b22f7886782923.sessions.athena.us-west-2.amazonaws.com for the session StartSession returned. The session id and the region are the VARIABLE parts, taken from the request and from the session state; the "https://" scheme, the per-session leading label and the ".sessions.athena.<region>.amazonaws.com" suffix are the fixed structure. The particular id in the recording is a per-run value and is not itself a requirement.

Emulator: answers HTTP 200 but returns EndpointUrl = "https://127.0.0.1:46507" — a bare host:port with no session-identifying leading label and none of the sessions.athena endpoint structure. The replay verdict for the member is resource_not_identified: the returned URL does not name the session resource at all, so the SAME string comes back for every session in every workgroup. The concrete host and port are environment-specific and are not the finding; the finding is that the endpoint carries no session identity and no session-endpoint form.

Why: EndpointUrl is the only thing a client gets to connect to an interactive (Spark Connect) session, and clients treat it as session-scoped: they key a connection pool or channel per endpoint host, assert that the endpoint handed back belongs to the SessionId they requested, and derive routing, TLS SNI and credential scoping from the host label. When the endpoint is identical for every session, two concurrently started sessions collapse onto one connection target — a client cannot tell them apart, cannot validate the response against its request, and work submitted for session A can be sent to whatever the shared target resolves to. Clients that parse the host to recover the session id (for logging, metric dimensions or re-attachment) get nothing to parse and fail outright.

Fix: the GetSessionEndpoint handler's response construction in the Athena session surface — EndpointUrl must be composed from the session's own identifier plus the region-scoped session-endpoint suffix held in the session/endpoint state, rather than being emitted as the data listener's socket address. The required AuthToken / AuthTokenExpirationTime members already serialize correctly and should not change. Note that the session identifier the emulator mints is itself the wrong shape (filed as cause 3 of 20261213T041335Z-athena-spark-session-lifecycle-reads-diverge-from-the.md); whatever id that fix settles on must be the label this endpoint is built from.

Related open issue: 20261213T041335Z-athena-spark-session-lifecycle-reads-diverge-from-the.md covers the session lifecycle READS (StateChangeReason, EndDateTime, session-id shape, ListSessions filtering) on the same fixtures, but it carries no replay key for this GetSessionEndpoint step, so this divergence is not covered by it and is filed here.

Traces: athena-spark-connect-session-endpoint-and-status-lifecycle#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (58 fixtures, 639 steps, 621 passed, 16 mismatched, 2 blocked, score 97.2%; emulator_up=true).

Cluster service=athena|GetSessionEndpoint|status=200->200|keys=$.EndpointUrl, fixture athena-spark-connect-session-endpoint-and-status-lifecycle, step task#6, verdict mismatch, affected_count 1, no stub_path and no owning issue:

  status: expected 200, actual 200 (status is correct)
  $.EndpointUrl: resource_not_identified
      expected (recorded AWS): 'https://s-6c40787ac4b44c3789b22f7886782923.sessions.athena.us-west-2.amazonaws.com'
      actual (emulator):       'https://127.0.0.1:46507'

Reading of the two values: the recorded URL's leading host label is the session identifier returned by the StartSession step of the same fixture, and '.sessions.athena.us-west-2.amazonaws.com' is the fixed suffix for the request's region; the emulator's value has neither — it is the emulator's own data listener address (the summary reports that same listener as ':33287' on this run, confirming the port is per-run and that the value tracks the listener rather than the session). Because nothing in the emulator's URL derives from the session, every GetSessionEndpoint call in the corpus would yield the same string.

## Steps to Reproduce
1. CreateWorkGroup with Configuration.EngineVersion.SelectedEngineVersion set to a Spark engine version, an ExecutionRole, and a ResultConfiguration.OutputLocation.
2. StartSession(WorkGroup=<wg>, EngineConfiguration={CoordinatorDpuSize, MaxConcurrentDpus, DefaultExecutorDpuSize}) and keep the returned SessionId.
3. Poll GetSessionStatus(SessionId=<sid>) until State='IDLE'.
4. Call GetSessionEndpoint(SessionId=<sid>) (GET /sessions/<sid>/endpoint).
5. Observed: 200 with EndpointUrl = 'https://127.0.0.1:<data-listener-port>' — no session-identifying host label, no sessions.athena endpoint suffix. Expected: an https URL of the form https://<sid>.sessions.athena.<region>.amazonaws.com, i.e. whose first host label is the SessionId from the request and whose suffix is the region-scoped Athena session-endpoint domain.
6. Confirm the identity requirement by starting a SECOND session in the same workgroup and calling GetSessionEndpoint for it: AWS returns a different EndpointUrl per session, the emulator returns the identical string for both.
