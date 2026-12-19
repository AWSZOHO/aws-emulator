Issue-Source: trace-sweep-divergence
Issue-Trace: ivs-realtime-stage-participant-token-attributes-roundtrip
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ivs-realtime-stage-participant-token-attributes-roundtrip
Issue-Shape-Id: com.amazonaws.ivsrealtime#AmazonInteractiveVideoServiceRealTime
Issue-Key: ivs-realtime|CreateStage|2xx->2xx|$.stage.endpoints.rtmp
Issue-Key: ivs-realtime|CreateStage|2xx->2xx|$.stage.endpoints.rtmps
Issue-Key: ivs-realtime|CreateStage|2xx->2xx|$.stage.endpoints.whip
Issue-Finder-Service: com.amazonaws.ivsrealtime#AmazonInteractiveVideoServiceRealTime
Issue-Trace-Services: com.amazonaws.ivsrealtime#AmazonInteractiveVideoServiceRealTime
Issue-Commit: d867d2409b66846adc6596dbd7ff6a0aa55172fe

# ivs-realtime CreateStage announces stage endpoints on a raw IPv4 literal instead of AWS-shaped hostnames

> _Note: this issue was identified against the code base at commit `d867d2409b66846adc6596dbd7ff6a0aa55172fe`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStage

## Description
Replaying the wire corpus (simparity-wire-aws-v1) against this checkout leaves exactly ONE net-new divergence cluster for the whole corpus: the CreateStage 200 whose announced stage endpoints diverge. The replay reports owned_by [] and stub_path "" for it, so no open issue carries its replay key and no unimplemented operation blocks it. This issue has ONE cause; the fixer must close it and re-replay its step before submitting.

Cause 1 of 1: CreateStage's 200 fills the announced real-time endpoints of a stage -- $.stage.endpoints.rtmp, $.stage.endpoints.rtmps and $.stage.endpoints.whip -- with an authority whose HOST is a bare IPv4 ADDRESS LITERAL (the loopback interface the listener was reached on) plus the core's ephemeral port, rather than with the resolvable DNS HOSTNAME class AWS announces. Fixture ivs-realtime-stage-participant-token-attributes-roundtrip, step task#1 (affected_count 1; the cluster's only member is that same step).

AWS: recorded behavior only for the FORM of these values -- the model pins no syntax. Smithy (services/service-com-amazonaws-ivsrealtime-amazoninteractivevideoservicerealtime/smithy-model/com-amazonaws-ivsrealtime-amazoninteractivevideoservicerealtime.json, com.amazonaws.ivsrealtime, restJson1; smithy_query query="shape" shape="Stage,StageEndpoints"): Stage$endpoints -> StageEndpoints, whose members events/whip/rtmp/rtmps all target StageEndpoint with @length min 0 max 2048 and NO @pattern. Their docs are "The endpoint to be used for IVS real-time streaming using the WHIP protocol", "... the RTMP protocol", "... the RTMPS protocol", on a structure documented "Summary information about various endpoints for a stage. We recommend that you cache these values at stage creation; the values can be cached for up to 14 days." Because the model pins no form, the recording is the authority. The recording shows each member as an absolute URL whose authority is a resolvable DNS HOSTNAME under AWS's IVS real-time domains -- a '<label>.global-contribute.live-video.net' contribution host carrying the '/app/' application path (plain rtmp:// with NO explicit port, rtmps:// with the explicit :443 its protocol's TLS port), and a distinct '<label>.global-bm.whip.live-video.net' host for the https:// WHIP endpoint with no path and no port. The requirement is that CLASS: a NAME, not an address literal; a contribution host distinct from the WHIP host; the scheme per member; the '/app/' path on both contribution members; and no ephemeral per-process port. The particular label, zone and port of any one run are per-run values and are NOT the requirement. No status and no error code diverges in this cause: the response is a correct 200 (expected_status 200, actual_status 200), so there is no error code or error message to quote here.

Emulator: the replay reports verdict `mismatch` on that otherwise correct 200 with three divergent keys -- $.stage.endpoints.rtmp value_mismatch (expected a 'rtmp://<label>.global-contribute.live-video.net/app/' host, got 'rtmp://127.0.0.1:36119/app/'), $.stage.endpoints.rtmps value_mismatch (expected a 'rtmps://<label>.global-contribute.live-video.net:443/app/' host, got 'rtmps://127.0.0.1:36119/app/') and $.stage.endpoints.whip value_mismatch (expected a 'https://<label>.global-bm.whip.live-video.net' host, got 'https://127.0.0.1:38023'). The scheme of each member and the '/app/' application path on the two contribution members are already correct; what diverges is the HOST CLASS of all three -- the emulator announces the raw interface ADDRESS LITERAL it was reached on, with an ephemeral port appended, where AWS announces a name.

Why: a client does not treat any of these three as an opaque string; the model tells it to cache them and dial them. An encoder completes rtmps://<endpoints.rtmps>/<ingest key> over TLS: an IP literal cannot be presented in TLS SNI and cannot be matched against a server certificate, so an RTMPS contribution fails certificate verification before any media flows, and an encoder or console that validates its 'ingest server' field as a hostname rejects the value outright. A WHIP publisher POSTs its SDP offer to the announced https endpoint and fails the same hostname verification. Because the literal announced is the loopback interface, any client NOT on the emulator's own host resolves all three to its OWN machine and reaches no stage of this emulator at all -- the control plane reports a healthy 200 while every announced address of the real-time data plane is unusable out-of-process. A client that caches the values for the documented 14 days caches an address that is wrong for every other host and goes stale with the next process.

Fix: the announced-address projection in services/service-com-amazonaws-ivsrealtime-amazoninteractivevideoservicerealtime/src/state/stage_endpoints.rs -- announced_stage_endpoints, which formats all four members, and announced_authority, which returns the reached authority's host:port verbatim via service_common::data_plane_addressing (reached_emulator_endpoint_of_parts / served_endpoint_authority / url_authority), together with the contribution plane authority it is handed (super::contribute_authority / super::ingest_plane). All three members must be announced as AWS-shaped DNS hostnames that an OUT-OF-PROCESS client can resolve to the plane that actually answers that member's protocol, rather than as the bound interface's address literal. Not the serializer and not the store: the stage record persists none of these members and the projection composes all of them per request.

Traces: ivs-realtime-stage-participant-token-attributes-roundtrip#task#1 (representative and sole cluster member).

Related open issues, NONE of which owns this cluster (the replay reports owned_by [] for it, and they must not be treated as coverage): 20261214T183201Z-ivs-createchannel-announces-channel-addresses-as-a-raw.md is the SAME host-class defect in the sibling ivs CHANNEL projection (src/state/channel_endpoints.rs) -- a different service, a different resource and a different replay key; 20261201T131340Z-ivs-realtime-reopens-ivs-realtime-stage-rtmp-rtmps-contribution-plane.md is a BEHAVIORAL issue about the contribution plane being unreachable so a publish never turns an IngestConfiguration ACTIVE, and carries only behavioral check ids, so this wire step is on no open issue; 20261031T073914Z-ivs-realtime-responses-omit-modeled-security-and-cors.md constrains only response headers.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, status ok, bootstrap_signal false, emulator_up true ("/__admin/health answered 200 and the :44809 data listener accepts"), fixtures_replayed 14, fixtures_replay_error 0, fixtures_unreplayable 0, fixtures_target_not_up 0, steps_total 56, steps_passed 55, steps_mismatched 1, steps_diverged 1, steps_blocked 0, steps_errored 0, not_implemented 0, score_pct 98.2, divergence_count 1.

Cause 1 cluster (net-new; owned_by [], stub_path "", stub_service ""):
  divergence_key: service=ivs-realtime|CreateStage|status=200->200|keys=$.stage.endpoints.rtmp,$.stage.endpoints.rtmps,$.stage.endpoints.whip
  verdict: mismatch; expected_status 200, actual_status 200 (the status is CORRECT; no error code is involved)
  fixture_id: ivs-realtime-stage-participant-token-attributes-roundtrip, step_key: task#1
  affected_count 1; affected: ivs-realtime-stage-participant-token-attributes-roundtrip#task#1
  detail:
    $.stage.endpoints.rtmp: value_mismatch (expected 'rtmp://812f1d865d39.global-contribute.live-video.net/app/', got 'rtmp://127.0.0.1:36119/app/')
    $.stage.endpoints.rtmps: value_mismatch (expected 'rtmps://812f1d865d39.global-contribute.live-video.net:443/app/', got 'rtmps://127.0.0.1:36119/app/')
    $.stage.endpoints.whip: value_mismatch (expected 'https://812f1d865d39.global-bm.whip.live-video.net', got 'https://127.0.0.1:38023')

Per-run values vs the requirement: the recorded label '812f1d865d39' and the emulator's ports '36119'/'38023' are ONE run's values and change every run -- they are NOT the finding, and neither is any particular hostname. What diverges is the CLASS of the host in all three members: AWS announces resolvable DNS hostnames (a '*.global-contribute.live-video.net' contribution host for rtmp/rtmps, a distinct '*.global-bm.whip.live-video.net' host for whip), with no ephemeral port, plain rtmp carrying no port and rtmps carrying its protocol's :443. The emulator serves a bare IPv4 address literal -- the loopback interface -- plus an ephemeral port as the authority of all three. The per-member scheme and the '/app/' contribution path already match, and $.stage.endpoints.events did not diverge.

Smithy used: Stage$endpoints -> StageEndpoints; StageEndpoints$whip/$rtmp/$rtmps -> StageEndpoint, @length min 0 max 2048, no @pattern; docs as quoted in the description, including StageEndpoints' own "We recommend that you cache these values at stage creation; the values can be cached for up to 14 days." Hence "recorded behavior only" for the form of the values.

Source read for the fix location: services/service-com-amazonaws-ivsrealtime-amazoninteractivevideoservicerealtime/src/state/stage_endpoints.rs -- announced_stage_endpoints (lines 68-80) formats events/whip from announced_authority and rtmp/rtmps as "rtmp(s)://{plane}/app/" from the contribution plane authority, using CONTRIBUTE_APPLICATION_PATH (line 54); announced_authority (lines 97-109) returns the reached authority verbatim via service_common::data_plane_addressing::reached_emulator_endpoint_of_parts, falling back to served_endpoint_authority then url_authority. The module's own RULE comment (lines 7-26) states the intent that each host be "an address of this deployment's that answers the member's own protocol" -- an address literal is passed through by that rule, which is exactly what diverges.

## Steps to Reproduce
Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or exercise the cause by hand against the data listener:

1. POST /CreateStage with a stage name (fixture ivs-realtime-stage-participant-token-attributes-roundtrip, step task#1). The response is 200.
2. Read $.stage.endpoints.rtmp, $.stage.endpoints.rtmps and $.stage.endpoints.whip from the response body (GetStage reports the same set).
3. Observe that the authority of all three is a bare IPv4 address literal plus an ephemeral port (the loopback interface the listener was reached on), not a DNS hostname: AWS announces a '<label>.global-contribute.live-video.net' contribution host (rtmp:// with no port, rtmps:// with :443, both carrying the '/app/' application path) and a distinct '<label>.global-bm.whip.live-video.net' host for the https WHIP endpoint.
4. Use the values the way a client does. Point an encoder at "<endpoints.rtmps><ingestConfiguration.streamKey>": the TLS handshake cannot present or verify a hostname because the authority is an address literal, and an encoder or console that validates its ingest-server field as a hostname rejects it before dialling.
5. From a host OTHER than the one the emulator runs on, resolve the host of $.stage.endpoints.whip and POST a WHIP SDP offer to it as it stands. The announced loopback literal names the CLIENT's own machine, which serves no stage of this emulator.
6. Re-run CreateStage: the ports change while the divergence persists -- the per-run port and label are not the finding; the address-literal host class is.

After a fix, re-replay ivs-realtime-stage-participant-token-attributes-roundtrip#task#1.
