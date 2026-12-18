Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.telemetry-only-host-absent-from-service-graph
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray.telemetry-only-host-absent-from-service-graph|run#16|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 0449f839072deb810c1144f06c8db869eb12c265

# xray: GetServiceGraph never derives a node for a service whose segment PutTraceSegments just accepted, so the telemetry-vs-trace pipeline separation is unobservable

> _Note: this issue was identified against the code base at commit `0449f839072deb810c1144f06c8db869eb12c265`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetServiceGraph

## Description
ONE net-new root cause in the X-Ray service (the failing check carries SERVICES = ['xray']; xray is bootstrapped and answering — 178/205 xray checks pass in this run — so this is a fidelity defect, not a bootstrap gap). The failing check is reported by the suite as `Check timed out after 60.0s`: the check polls GetServiceGraph with its own much larger budget (900 s), so the condition the emulator never satisfied is what that poll was waiting for and the harness ceiling is merely where it was cut off.

RELATED, NOT COVERING: open issue 20261025T043615Z-xray-3-net-new-behavioral-root-causes-getservicegraph.md describes the same GetServiceGraph projection gap as its Cause 1 and lists this check id, but the replay report does NOT mark this check OWNED by it (its recorded Issue-Key for this check, `run#16|Timeout|time.sleep(20)`, no longer matches the check as replayed here, which polls at `time.sleep(interval_s)` with a 240 s grace loop), so the check is not carried by that issue's replay key and is re-filed here. Also related but not covering: 20261022T142349Z-xray-x-ray-group-and-trace-segment-destination-responses.md covers the trace-segment-destination singleton, which is only this check's setup guard and not the graph content.

Cause 1 of 1: GetServiceGraph never reports a service-graph node for a service whose segment PutTraceSegments has just accepted.
AWS: Smithy (services/service-com-amazonaws-xray-awsxray/smithy-model/com-amazonaws-xray-awsxray.json) models GetServiceGraph as POST /ServiceGraph, success 200, required StartTime/EndTime, paginated on NextToken over Services -> ServiceList of Service{Name, Names, Type, State, Edges, SummaryStatistics, ...}; its only modeled errors are InvalidRequestException (400) and ThrottledException (429). PutTraceSegments is POST /TraceSegments returning UnprocessedTraceSegments, and PutTelemetryRecords is POST /TelemetryRecords returning an empty body. Recorded behavior only for the derivation: a segment accepted by PutTraceSegments (empty UnprocessedTraceSegments) makes its `name` appear, within a window containing the segment, as a graph node's Name or as an entry of some node's Names alias list; a host that only reported telemetry via PutTelemetryRecords never becomes a node, because the telemetry and trace pipelines are separate.
Emulator: PutTraceSegments accepted the segment (the check asserts UnprocessedTraceSegments == [] before polling) and PutTelemetryRecords answered HTTP 200, but a fully paginated GetServiceGraph walk (up to 30 pages) over [now-600s, now+300s] never contains the traced service name. No error and no non-2xx is returned — GetServiceGraph answers 200 with a Services list that simply never includes the submitted segment's service. Because the node never appears, the check's absence-side assertion (the telemetry-only hostname must never become a node) is never even reachable, so the separation of the two pipelines is untestable on the emulator.
Why: the service map is X-Ray's primary aggregate read. A client that submits segments and then reads GetServiceGraph to discover topology, latency and fault statistics sees a graph that omits its own services, so dependency discovery, console service-map views and anything alarming on the map are blind; worse, the client cannot distinguish 'no traffic in this window' from 'the graph is not derived at all'. Conversely, nothing in the emulator can demonstrate that telemetry-only hosts stay out of the map, so an emulator that later conflated the two pipelines would invent topology real X-Ray does not draw and no check could catch it.
Fix: derive the service-graph projection from the stored segment documents — nodes keyed by each segment's `name`, with Names/Type/State/Edges/SummaryStatistics, and fed ONLY by the trace-segment store, never by telemetry records — in the GetServiceGraph handler and the segment/service index it reads (the xray crate's get_service_graph operation plus the trace/segment state).
Traces: xray.telemetry-only-host-absent-from-service-graph.

## Evidence
xray.telemetry-only-host-absent-from-service-graph — suite verdict `mismatch`, Error: 'Check timed out after 60.0s'.

The check first pins the account-wide trace-segment destination to 'XRay' and waits for ACTIVE, then asserts the two positive controls:
  - xr.put_trace_segments(TraceSegmentDocuments=[json.dumps({id, name: 'sim2real-behav-xray-traced-<6hex>', trace_id: '1-<8hex>-<24hex>', start_time: now-1.5, end_time: now, http:{request:{method:'GET',url:'https://example.invalid/traced'}, response:{status:200}}})]) — asserted UnprocessedTraceSegments == [] (passed, so the segment WAS accepted).
  - xr.put_telemetry_records(EC2InstanceId='i-<17hex>', Hostname='sim2real-behav-xray-telonly-<6hex>', ResourceARN='*', TelemetryRecords=[one well-formed record]) — asserted HTTPStatusCode == 200 (passed).

It then enters `_poll_until(lambda: _graph_names(xr, now-600, time.time()+300), lambda names: traced_name in names, timeout_s=900, interval_s=15, description='the traced service present in the service graph')`, where `_graph_names` pages get_service_graph(StartTime, EndTime[, NextToken]) up to 30 pages and collects every Services[*].Name plus every entry of Services[*].Names.

Expected: a node named/aliased 'sim2real-behav-xray-traced-<6hex>' present in that window, and the telemetry-only hostname absent from the same walk, including through a 240 s re-check grace.
Observed: the traced-service predicate was never satisfied; execution was cut off inside that poll at the 60 s replay ceiling, so neither the absence assertion nor the grace loop ran. The GetServiceGraph calls themselves returned 200 (no InvalidRequestException, no ThrottledException) — the responses just never contain the submitted service.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite (it builds and boots the emulator); confirm bootstrap_signal is false and the xray service answers (178/205 xray checks pass).
2. xray.get_trace_segment_destination() / update_trace_segment_destination(Destination='XRay') and wait for Status ACTIVE (this is the check's setup guard; sibling checks using the same helper pass, so it is not what consumes the budget).
3. xray.put_trace_segments(TraceSegmentDocuments=[json of one segment {id: <16 hex>, name: 'svc-probe-<6hex>', trace_id: '1-<8 hex epoch>-<24 hex>', start_time: now-1.5, end_time: now, http: {request: {method: 'GET', url: 'https://example.invalid/traced'}, response: {status: 200}}}]) — observe UnprocessedTraceSegments == [].
4. xray.put_telemetry_records(EC2InstanceId='i-<17 hex>', Hostname='telonly-<6hex>', ResourceARN='*', TelemetryRecords=[{Timestamp: now, SegmentsReceivedCount: 5, SegmentsSentCount: 5, SegmentsSpilloverCount: 0, SegmentsRejectedCount: 0}]) — observe HTTP 200.
5. Page xray.get_service_graph(StartTime=now-600s, EndTime=now+300s) following NextToken, collecting every Services[*].Name and Services[*].Names[*] — observe 'svc-probe-<6hex>' is never present (expected: a node for it), so the companion assertion that 'telonly-<6hex>' is absent can never be evaluated against a populated graph.
6. Re-replay xray.telemetry-only-host-absent-from-service-graph to confirm the fix.
