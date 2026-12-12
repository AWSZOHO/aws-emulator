Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.telemetry-only-host-absent-from-service-graph
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray.telemetry-only-host-absent-from-service-graph|run#16|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 888666dae0456addd02eb6a603b6bb076a746ddb

# GetServiceGraph never settles for a just-ingested PutTraceSegments service: telemetry/trace separation check never completes

> _Note: this issue was identified against the code base at commit `888666dae0456addd02eb6a603b6bb076a746ddb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetServiceGraph

## Description
Cause 1 of 1: the X-Ray service-map read never reaches the state a client polling it is waiting for after a segment has been accepted, so a poll-until-present loop over GetServiceGraph runs to its budget instead of completing.

AWS: GetServiceGraph "[r]etrieves a document that describes services that process incoming requests, and downstream services that they call as a result" (Smithy: GetServiceGraph, required StartTime/EndTime Timestamps, output Services: ServiceList, errors InvalidRequestException 400 / ThrottledException 429). A top-level segment accepted by PutTraceSegments (PutTraceSegments returns an empty UnprocessedTraceSegments list for it) becomes a graph node identified by the segment's `name`, reported as Service$Name and among Service$Names, for any window that contains the segment's start_time; GetServiceGraph answers that window with HTTP 200 and the node present, and keeps answering it on repeated reads over the aggregation window. Separately, PutTelemetryRecords is "[u]sed by the Amazon Web Services X-Ray daemon to upload telemetry" (Smithy: PutTelemetryRecords, EC2InstanceId/Hostname/ResourceARN + required TelemetryRecords; PutTelemetryRecordsResult models no members): the telemetry pipeline draws no topology, so a host that only reported telemetry records is never a GetServiceGraph node by Name or by Names. Both halves of that contrast are reachable in bounded time on AWS — the positive half (traced service present) is what a client waits for before it can assert the negative half. The modeled GetServiceGraph window members are plain Timestamps with no near-present restriction, so a window whose EndTime reaches a few minutes past the present is a normal, accepted request.

Emulator: the check that exercises exactly this contrast never completes. It pins the account trace-segment destination to XRay (GetTraceSegmentDestination until Status=ACTIVE), accepts the traced segment through PutTraceSegments, accepts the telemetry record through PutTelemetryRecords (HTTP 200), then polls GetServiceGraph over StartTime=now-600s / EndTime=now+300s every 15s until the traced segment's `name` appears among the Name/Names values of the returned Services, paging NextToken. The replay run ends with "Check timed out after 60.0s" — no response mismatch and no error response was produced, i.e. the awaited node never showed up within the run's budget while the emulator kept answering the poll. Hypothesis (neither the model nor the recording states which): either the derivation that answers GetServiceGraph does not surface a single-segment trace's root `name` as a node for that window, or the repeated page-through of the same window does not keep answering it quickly enough to get past the wait.

Why: a client that submits segments and then reads the service map to discover its own topology — the normal X-Ray SDK/console loop, and any assertion that the telemetry pipeline does NOT invent topology — blocks forever on a map that never shows the service it just reported. The negative assertion a client makes afterwards (telemetry-only host absent) also becomes untestable, since it can only be measured against a populated aggregate.

Fix: the GetServiceGraph handler and the shared service-map derivation it reads through (services/service-com-amazonaws-xray-awsxray/src/ops/get_service_graph.rs and the crate::state::service_graph derivation / page_service_graph paging it calls): a trace holding one accepted root segment whose start_time lies inside the requested window must yield one node carrying that segment's `name` in Name and Names, on every read of that window.

Traces: xray.telemetry-only-host-absent-from-service-graph.

## Evidence
Failing check: xray.telemetry-only-host-absent-from-service-graph — verdict [mismatch], "Error: Check timed out after 60.0s".

Recorded/expected sequence and the AWS outcome:
1. GetTraceSegmentDestination polled until Status=ACTIVE, destination pinned to "XRay" (UpdateTraceSegmentDestination if needed) — fixed enum values, no per-run data.
2. PutTraceSegments with one root segment document {id, name=<traced-name>, trace_id, start_time=now-1.5, end_time=now, http.request/response} → HTTP 200 with UnprocessedTraceSegments == [].
3. PutTelemetryRecords{EC2InstanceId, Hostname=<telemetry-only-name>, ResourceARN="*", TelemetryRecords=[one record with SegmentsReceivedCount/SentCount=5, Spillover/Rejected=0]} → HTTP 200.
4. GetServiceGraph(StartTime=now-600s, EndTime=now+300s), all NextToken pages → HTTP 200 and the union of Service$Name + Service$Names CONTAINS <traced-name> and DOES NOT CONTAIN <telemetry-only-name>.
5. Re-read of the same window over the following grace period → <traced-name> still present, <telemetry-only-name> still absent.

Emulator outcome: steps 1–3 succeed; step 4's wait for <traced-name> never resolves and the run is cut at the 60s budget with no HTTP error and no mismatched field. Note for the fixer: the check's own absence re-read loop spans a further grace period, so confirm the fix by observing that step 4 returns the traced node on its FIRST GetServiceGraph read (and that the telemetry-only host is absent from it), rather than by wall-clock completion alone. The segment/host names, instance id, trace id and timestamps above are per-run values generated by the check; only the shapes, the 200 statuses and the presence/absence rule are the requirement.

## Steps to Reproduce
1. Boot the emulator and point an xray client at it.
2. UpdateTraceSegmentDestination(Destination="XRay") if GetTraceSegmentDestination does not already report XRay, and wait until GetTraceSegmentDestination reports Status=ACTIVE.
3. now = time.time(); PutTraceSegments(TraceSegmentDocuments=[json of {"id": <16 hex>, "name": "svc-traced", "trace_id": "1-<8 hex ts>-<24 hex>", "start_time": now-1.5, "end_time": now, "http": {"request": {"method": "GET", "url": "https://example.invalid/traced"}, "response": {"status": 200}}}]) and assert UnprocessedTraceSegments == [].
4. PutTelemetryRecords(EC2InstanceId="i-<17 hex>", Hostname="svc-telonly", ResourceARN="*", TelemetryRecords=[{"Timestamp": now, "SegmentsReceivedCount": 5, "SegmentsSentCount": 5, "SegmentsSpilloverCount": 0, "SegmentsRejectedCount": 0}]) and assert HTTP 200.
5. GetServiceGraph(StartTime=now-600, EndTime=now+300), following NextToken, and collect every Service$Name plus every entry of Service$Names.
6. Observe: "svc-traced" is not in that set (the emulator), where AWS returns it on this first read; "svc-telonly" must never be in it. Repeat the read over the next few minutes — the traced node must be present on every read and the telemetry-only host absent on every read.
