Issue-Source: trace-sweep-divergence
Issue-Trace: ivs-channel-lifecycle
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ivs-channel-lifecycle ivs-viewer-session-revocation
Issue-Shape-Id: com.amazonaws.ivs#AmazonInteractiveVideoService
Issue-Key: ivs|CreateChannel|2xx->2xx|$.channel.ingestEndpoint
Issue-Key: ivs|CreateChannel|2xx->2xx|$.channel.playbackUrl
Issue-Related: 20261128T133221Z-ivs-createchannel-announces-channel-addresses-no-out-of.md
Issue-Finder-Service: com.amazonaws.ivs#AmazonInteractiveVideoService
Issue-Trace-Services: com.amazonaws.ivs#AmazonInteractiveVideoService
Issue-Commit: a2b7544b69b0300b276526f7075e0bee59aee76b

# IVS CreateChannel announces channel addresses as a raw IPv4 literal instead of AWS-shaped hostnames

> _Note: this issue was identified against the code base at commit `a2b7544b69b0300b276526f7075e0bee59aee76b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChannel

## Description
Replaying the wire corpus (simparity-wire-aws-v1, trace set simparity-wire-aws-v1) against the IVS emulator (service token `ivs`, crate services/service-com-amazonaws-ivs-amazoninteractivevideoservice) leaves exactly ONE net-new divergence cluster for the whole corpus: the CreateChannel 200 whose three announced-address members diverge. The replay reports owned_by [] and stub_path "" for it, so no open issue carries its replay key and no unimplemented operation blocks it. This issue has ONE cause; the fixer must close it and re-replay its step before submitting.

Cause 1 of 1: CreateChannel's 200 fills all three of a channel's announced address members with a bare IPv4 ADDRESS LITERAL rather than with the DNS hostname class AWS announces: `$.channel.ingestEndpoint` and `$.channel.srt.endpoint` with the loopback literal alone, and `$.channel.playbackUrl` with an absolute https URL whose authority is that same literal plus the emulator's ephemeral listener port. Fixture ivs-channel-lifecycle, step task#1; the cluster also covers ivs-viewer-session-revocation#setup#1.

AWS: recorded behavior only — the model fixes no form for these members. Smithy (services/service-com-amazonaws-ivs-amazoninteractivevideoservice/smithy-model/com-amazonaws-ivs-amazoninteractivevideoservice.json, com.amazonaws.ivs, restJson1; smithy_query query="shape" shape="Channel,Srt"): `Channel$ingestEndpoint` -> `IngestEndpoint`, `Channel$playbackUrl` -> `PlaybackURL` and `Srt$endpoint` -> `SrtEndpoint` are plain strings with NO @length and NO @pattern; their docs are "Channel ingest endpoint, part of the definition of an ingest server, used when you set up streaming software", "Channel playback URL" and "The endpoint to be used when streaming with IVS using the SRT protocol". Because the model pins no form, the recording is the authority, and the corpus deliberately does not pin these three values literally (it reports them `<shaped-not-asserted>`, because label, Region, account, channel id and port are per-run): it pins their CLASS. That class is (a) for `ingestEndpoint` and the `srt.endpoint` that equals it, a resolvable DNS HOSTNAME carrying NO port — an ingest server name a client completes with its protocol's own port, `rtmps://<ingestEndpoint>:443/app/<streamKey>`, `rtmp://<ingestEndpoint>:1935/...` or `srt://<srt.endpoint>:<port>`; and (b) for `playbackUrl`, an absolute `https://` URL whose authority is likewise a resolvable HOSTNAME and whose path is laid out `/api/video/v1/<region>.<account>.channel.<channel-id>.m3u8`, fetched by a player exactly as it stands. A NAME — not an address literal — is the requirement for all three: the recorded form is a hostname in every case, the ingest member carries no port, and the playback member's path layout is as above. The particular label, zone, Region, account, channel id and port of any one run are NOT the requirement. No status and no error code diverges here: the response is a correct 200 (expected_status 200, actual_status 200), so there is no error code or error message in this cause to quote.

Emulator: the replay reports verdict `mismatch` on that otherwise correct 200 with three divergent keys — `$.channel.ingestEndpoint` value_mismatch (expected '<shaped-not-asserted>', got '127.0.0.1'), `$.channel.srt.endpoint` value_mismatch (same value), and `$.channel.playbackUrl` value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:34111/api/video/v1/us-west-2.000000000000.channel.0757fcd6c734.m3u8'). The port is no longer appended to the two ingest members and the playback URL now carries the port the emulator is really reached on and AWS's own path layout, so what remains diverging is the HOST CLASS of all three: the emulator announces the raw interface ADDRESS LITERAL the listener was reached on, where AWS announces a name. The loopback literal in particular names, for every client that does not run on the emulator's own host, the CLIENT's own machine — the exact failure the module's own RULE comment rejects for the reserved loopback NAME (services/.../src/state/channel_endpoints.rs lines 15-21) while admitting the loopback LITERAL by the same rule's "an address literal stays the literal" clause.

Why: a client does not treat any of the three as an opaque string. Streaming software and the AWS-documented publish recipe resolve `<ingestEndpoint>` as a host name and dial `rtmps://<ingestEndpoint>:443/app/<stream key>`; an IP literal cannot be presented in TLS SNI and cannot be matched against a server certificate, so an RTMPS or SRT-with-TLS publish fails certificate verification before any media flows, and an encoder, console or UI that validates its "ingest server" field as a hostname rejects the value outright. On the playback side the player GETs the URL verbatim; an https URL whose authority is an IP literal fails the same hostname verification, and because the literal announced is the loopback interface, any client on another machine resolves it to itself and reaches no channel of this emulator at all. The control plane reports success while both halves of the IVS data plane are unusable to an out-of-process client.

Fix: the announced-address projection in services/service-com-amazonaws-ivs-amazoninteractivevideoservice/src/state/channel_endpoints.rs — `announced_host`, which returns the reached authority's host verbatim ("a name stays the name and an address literal stays the literal"), and its two callers `announced_ingest_endpoint` (filling `ingestEndpoint` and the copied `srt.endpoint` in `announced_channel`) and `named_authority`/`announced_playback_base` (composing the `playbackUrl` base), together with the planes they name (`super::ensure_ingest_plane`, `super::playback_plane`). All three members must be announced as an AWS-shaped DNS hostname, resolvable by an OUT-OF-PROCESS client to the plane that answers it, rather than as the bound interface's address literal. Not the serializer and not the store: create_channel.rs persists none of the three members and delegates all of them to this projection.

Traces: ivs-channel-lifecycle#task#1 (representative), ivs-viewer-session-revocation#setup#1.

Related open issue, which does NOT own this cluster (the replay reports owned_by [] for it): 20261128T133221Z-ivs-createchannel-announces-channel-addresses-no-out-of.md describes an earlier emulator state in which `ingestEndpoint`/`srt.endpoint` carried a bare IP WITH a port and `playbackUrl` was a minted `*.playback.ivs.<zone>` hostname the emulator did not serve. Both of those have since changed — the port is gone from the ingest members and the playback host is now one the emulator does serve — so that issue's described behavior is no longer what the emulator does; it is named here for context, not as coverage.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, status ok, bootstrap_signal false, emulator_up true ("/__admin/health answered 200 and the :35281 data listener accepts"), fixtures_replayed 15, fixtures_replay_error 0, fixtures_unreplayable 0, steps_total 84, steps_passed 72, steps_mismatched 7, steps_diverged 2, steps_blocked 5, steps_errored 0, not_implemented 5, score_pct 85.7, divergence_count 1.

Cause 1 cluster (net-new; owned_by [], stub_path "", stub_service ""):
  divergence_key: service=ivs|CreateChannel|status=200->200|keys=$.channel.ingestEndpoint,$.channel.playbackUrl,$.channel.srt.endpoint
  verdict: mismatch; expected_status 200, actual_status 200 (the status is CORRECT; no error code is involved)
  fixture_id: ivs-channel-lifecycle, step_key: task#1
  affected_count 2; affected: ivs-channel-lifecycle#task#1, ivs-viewer-session-revocation#setup#1
  detail:
    $.channel.ingestEndpoint: value_mismatch (expected '<shaped-not-asserted>', got '127.0.0.1')
    $.channel.playbackUrl: value_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:34111/api/video/v1/us-west-2.000000000000.channel.0757fcd6c734.m3u8')
    $.channel.srt.endpoint: value_mismatch (expected '<shaped-not-asserted>', got '127.0.0.1')

Per-run values vs the requirement: the port '34111', the Region 'us-west-2', the account '000000000000' and the channel id '0757fcd6c734' are ONE run's values and change every run — they are NOT the finding, and neither is any particular hostname. What diverges is the CLASS of each member: a resolvable DNS hostname carrying no port for `ingestEndpoint` and the equal `srt.endpoint`, and an https URL whose authority is likewise a resolvable hostname (path `/api/video/v1/<region>.<account>.channel.<id>.m3u8`) for `playbackUrl`. The emulator serves a bare IPv4 address literal — the loopback interface — as the host of all three.

Smithy used: Channel$ingestEndpoint -> IngestEndpoint, Channel$playbackUrl -> PlaybackURL, Srt$endpoint -> SrtEndpoint; all three plain strings with no @length and no @pattern, docs as quoted in the description — hence "recorded behavior only" for the form.

Source read for the fix location: src/state/channel_endpoints.rs — `announced_channel` (lines 127-147) fills `ingest_endpoint` from `announced_ingest_endpoint` and copies it into the `srt` block; `announced_ingest_endpoint` (lines 161-163) returns `announced_host(contribute)`; `announced_playback_base` (lines 222-231) and `named_authority` (lines 238-250) compose `scheme://host[:port]` from the reached authority; `announced_host` (lines 274-281) returns that host verbatim, lower-cased, rejecting only an empty host and an AWS-published endpoint — an address literal is passed through by design (module RULE, lines 7-25).

## Steps to Reproduce
Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus), or exercise the cause by hand against the data listener in Region us-west-2:

1. POST /CreateChannel with a body naming only `name` (fixture ivs-channel-lifecycle, step task#1; ivs-viewer-session-revocation#setup#1 issues the same call in its setup phase). The response is 200.
2. Read `$.channel.ingestEndpoint`, `$.channel.srt.endpoint` and `$.channel.playbackUrl` from the response body.
3. Observe that the host of all three is a bare IPv4 address literal (the loopback interface the listener was reached on), not a DNS hostname: AWS announces an ingest server and a playback host as NAMES.
4. Use the ingest value the way a client does: `ffmpeg ... -f flv "rtmps://<ingestEndpoint>:443/app/<streamKey.value>"`, or `srt://<srt.endpoint>:<port>`. The TLS handshake cannot present or verify a hostname, because the authority is an address literal; an encoder or console that validates the field as a hostname rejects it before dialling.
5. From a host OTHER than the one the emulator runs on, resolve the host of `$.channel.playbackUrl` and GET the URL as it stands (`curl "<playbackUrl>"`). The announced loopback literal names the CLIENT's own machine, which serves no channel of this emulator; AWS serves the HLS master playlist at the announced host.
6. Re-run: the port, Region, account and channel id all change while the divergence persists — the per-run values are not the finding; the address-literal host class is.

After a fix, re-replay ivs-channel-lifecycle#task#1 and its cluster member ivs-viewer-session-revocation#setup#1.
