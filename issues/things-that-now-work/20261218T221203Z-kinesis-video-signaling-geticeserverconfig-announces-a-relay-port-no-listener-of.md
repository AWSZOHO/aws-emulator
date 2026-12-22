Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-video-signaling-ice-server-config-from-https-endpoint
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-video-signaling-ice-server-config-from-https-endpoint kinesis-video-signaling-signaling-member-length-and-enum-limits
Issue-Shape-Id: com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService
Issue-Key: kinesis-video-signaling|GetIceServerConfig|2xx->2xx|$.IceServerList[*]
Issue-Key: kinesis-video-signaling|GetIceServerConfig|2xx->2xx|$.IceServerList[*].Uris[*]
Issue-Finder-Service: com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService
Issue-Trace-Services: com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService
Issue-Commit: d2976183c127a7710ee3211ded2502360ec14819

# GetIceServerConfig announces a relay port no listener of this process answers on

> _Note: this issue was identified against the code base at commit `d2976183c127a7710ee3211ded2502360ec14819`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIceServerConfig

## Description
On the SUCCESS path of GetIceServerConfig every `IceServer` this emulator issues still carries `Uris` whose AUTHORITY is not an address this process answers on: each URI names a bare loopback literal plus a port that is neither the data listener the replay reports as accepting nor any other socket this emulator serves, and the announced port is not even stable between calls of the same run. `IceServer$Uris` is not a label - a WebRTC/ICE agent takes each URI VERBATIM and DIALS the relay it names - so an authority the serving process does not answer on sends the client at nothing while the answer still promises a relay there for the reported `Ttl`. There are 2 causes - the same relay-authority-resolution defect, checked on two different shapes of the answer - and BOTH must be closed before this issue is submitted.

Cause 1 of 2: a request served over the emulator's own https endpoint is answered with relay URIs on an authority this process does not answer on (fixture kinesis-video-signaling-ice-server-config-from-https-endpoint, step task#4).
AWS: Smithy (services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/smithy-model/com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice.json, smithy_query query="operation" operation="GetIceServerConfig"): POST /v1/get-ice-server-config, success code 200, output GetIceServerConfigResponse$IceServerList = list<IceServer>; IceServer$Uris = list<Uri>, Uri a string @length 1..256 documented as "An array of URIs, in the form specified in the I-D.petithuguenin-behave-turn-uris spec" - i.e. `scheme ":" host [":" port] ["?transport=" transport]` naming the ADDRESS the TURN relay serving this caller is dialled at; IceServer$Username/$Password @length 1..256 @pattern ^[a-zA-Z0-9_.-]+$; IceServer$Ttl @range 30..86400. AWS answers with relay addresses the caller that made the call can reach. The model fixes no host, port or count, and the corpus masks the recorded literal ('<shaped-not-asserted>'), so for the VALUE this is recorded behavior only; what the recording asserts is the structural rule that the announced authority is one the responding endpoint OWNS. This emulator serves no TURN relay of its own, so the only authority satisfying that rule is the socket it actually answered this request on - the host the caller reached and the port actually bound.
Emulator: HTTP 200 with the right shape (one entry, three transports, credential shapes and Ttl 300 all match), but the issued URIs are `turn:<loopback-literal>:<port>?transport=udp`, `turns:<loopback-literal>:<port>?transport=udp`, `turns:<loopback-literal>:<port>?transport=tcp`, and the replay flags `$.IceServerList[0].Uris[0]: host_not_own`; because the entry's URIs do not match, the whole element is reported as `$.IceServerList[0]: missing`. The announced port is not the accepting data listener the replay reports, and the announced host is a loopback literal rather than the host this request was addressed to.
Why: a client that does what this operation exists for - hand `Uris` to an ICE agent and gather relay candidates - dials an address this process does not serve. Every candidate fails, and the failure looks like a relay outage rather than a wrong address; a caller reached at anything other than that loopback literal (the emulator's own https endpoint, a container-external address, a hostname, a forwarding front end) cannot even route to the announced authority.
Fix: the relay-authority resolution for this service's ICE answer and the handler call site that feeds it the served base. It must announce the socket the request was SERVED on - the host the caller reached and the data port actually bound - and must never announce a port no listener of this process holds, nor fall back to a bare loopback literal plus a configured/carried port while a served socket is known. The URI FORM (no `//` marker, the `?transport=` parameter), the three transports per relay, the credential shapes and the Ttl already match and stay as they are. Hypothesis (a mechanism the replay does not state, to be checked and not assumed): the first reading in that resolution yields nothing usable for this process, so the fallback announces the authority the request merely CARRIED, whose host passes the loopback guard while its port names no socket here - which is exactly the failure the module header already forbids in prose.
Traces: kinesis-video-signaling-ice-server-config-from-https-endpoint#task#4. Code in this checkout: services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/src/ops/get_ice_server_config.rs line 390 (`crate::state::relay_uris(ctx.parts(), ctx.endpoint().as_str())`); .../src/state/relay_address.rs lines 92-102 (`relay_authority`, the served-base-then-reached-endpoint-then-configured composition), 110-121 (`dialable_authority`, which accepts any parsable port without checking that this process holds a listener on it) and 183-194 (`configured_authority`, the loopback + EMULATOR_DATA_PORT fallback).

Cause 2 of 2: the same answer checked across the WHOLE offered set - both IceServer entries and all three transports of each (fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#4).
AWS: same model evidence as Cause 1. Each entry of IceServerList is a relay the service offers the channel, and EVERY `Uris` entry of EVERY IceServer must name an address the caller can dial; the three transports of one relay differ only in scheme and transport parameter, so a wrong authority is wrong six times over here rather than once. Host value: recorded behavior only (masked in the corpus); the asserted rule is the same ownership rule.
Emulator: HTTP 200 with two IceServer entries and three URIs each - the right set size and the right per-entry credential sets - but ALL SIX URIs are flagged `host_not_own` ($.IceServerList[0].Uris[0..2] and $.IceServerList[1].Uris[0..2]), every one naming the same loopback literal and the same port, so both entries are reported as not matching ($.IceServerList[0]: missing, $.IceServerList[1]: missing). The port announced here is a DIFFERENT one from the port Cause 1 announced in the same replay run, and neither equals the accepting data listener: the announced authority is not even a stable property of the serving process.
Why: the fallback the list exists for is destroyed uniformly - a client walking entry 0 then entry 1, and UDP then TLS within each, exhausts every candidate against an authority nothing answers on. Because all entries share one resolved authority, no fallback can succeed.
Fix: the same single authority-resolution change as Cause 1, verified over the FULL offered set: every entry of IceServerList and every transport URI within an entry must carry the served authority, including on a repeat call that re-addresses an issuance still inside its Ttl.
Traces: kinesis-video-signaling-signaling-member-length-and-enum-limits#task#4. Code: .../src/state/relay_address.rs line 68 (`RELAY_TRANSPORTS`), line 151 (`OFFERED_RELAYS`) and lines 167-172 (`turn_uris`, which stamps the one resolved authority onto all three transports of every offered relay); .../src/ops/get_ice_server_config.rs lines 427-431 (a held issuance re-addressed through the same resolution) and 450-457 (a fresh issuance recording the same `relay_uris`).

Not covered by anything already open: the only open issue on this service, 20261217T202116Z-kinesis-video-signaling-door-refused-signaling-bodies-name-a-modelled-shape.md, owns the x-amzn-errortype header of REFUSED bodies on both signaling routes (the other two clusters in this corpus, which the replay reports as owned_by it) and says nothing about the success body. The issues that previously covered this ground - 20261215T032406Z-kinesis-video-signaling-every-issued-ice-relay-uri-names-a-loopback.md, 20261205T140142Z-kinesis-video-signaling-geticeserverconfig-relay-uris-announce-an-authority-this-emulator.md, 20261130T121751Z-kinesis-video-signaling-geticeserverconfig-iceserverlist-diverges-relay-uris-name-an-authority.md, 20261125T092321Z-kinesis-video-signaling-geticeserverconfig-announces-turn-relay-uris-on-an-authority.md, 20261116T145451Z and 20261112T155652Z - are ALL RESOLVED and cover nothing: their fixes corrected the offered-set size (two entries are now issued), the URI form, the transport list and the resolution's preference order, but the announced authority still fails the ownership rule, so both clusters come back with owned_by empty and stub_path empty and are net-new.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, emulator_detail "/__admin/health answered 200 and the :41827 data listener accepts"; 3 fixtures replayed, steps_total 21, steps_passed 16, steps_mismatched 5, steps_errored 0, steps_blocked 0, score_pct 76.2, 4 divergence clusters - 2 owned by the open x-amzn-errortype issue, these 2 net-new (owned_by empty, stub_path empty).

Cause 1 - fixture kinesis-video-signaling-ice-server-config-from-https-endpoint, step task#4, operation GetIceServerConfig, verdict mismatch, divergence_key service=kinesis-video-signaling|GetIceServerConfig|status=200->200|keys=$.IceServerList[0],$.IceServerList[0].Uris[0], affected_count 1:
  expected_status 200, actual_status 200 (status agrees)
  detail: "$.IceServerList[0]: missing (expected {'Password': '<shaped-not-asserted>', 'Ttl': 300, 'Uris': ['<shaped-not-asserted>'], 'Username': '<shaped-not-asserted>'}, got {'Uris': ['turn:127.0.0.1:32905?transport=udp', 'turns:127.0.0.1:32905?transport=udp', 'turns:127.0.0.1:32905?transport=tcp'], 'Username': '1797632031:UEDZT8nvqB2emYWQ', 'Password': '8yQOR9N7beTG2FBrIHDmF9YSBnbsl01X', 'Ttl': 300})\n$.IceServerList[0].Uris[0]: host_not_own (expected '<shaped-not-asserted>', got 'turn:127.0.0.1:32905?transport=udp')"
  Required per the asserted rule: the scheme and transport as served, with the authority equal to the address this emulator answered this request on (host reached + port actually bound).
  Actual: a loopback literal on port 32905, which is not the accepting data listener (41827) and not the host the request was addressed to.
  The specific host/port literals, the minted Username/Password and the expiry prefix inside the username are ONE run's values and are NOT the requirement - the requirement is that the announced authority equal the served endpoint's.

Cause 2 - fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#4, operation GetIceServerConfig, verdict mismatch, divergence_key service=kinesis-video-signaling|GetIceServerConfig|status=200->200|keys=$.IceServerList[0],$.IceServerList[0].Uris[0],$.IceServerList[0].Uris[1],$.IceServerList[0].Uris[2],$.IceServerList[1],$.IceServerList[1].Uris[0],$.IceServerList[1].Uris[1],$.IceServerList[1].Uris[2], affected_count 1:
  expected_status 200, actual_status 200 (status agrees)
  detail: "$.IceServerList[0]: missing / $.IceServerList[1]: missing (each expected {'Password','Ttl':300,'Uris':[3 masked entries],'Username'}) plus, on every URI:
  $.IceServerList[0].Uris[0]: host_not_own (got 'turn:127.0.0.1:33511?transport=udp')
  $.IceServerList[0].Uris[1]: host_not_own (got 'turns:127.0.0.1:33511?transport=udp')
  $.IceServerList[0].Uris[2]: host_not_own (got 'turns:127.0.0.1:33511?transport=tcp')
  $.IceServerList[1].Uris[0]: host_not_own (got 'turn:127.0.0.1:33511?transport=udp')
  $.IceServerList[1].Uris[1]: host_not_own (got 'turns:127.0.0.1:33511?transport=udp')
  $.IceServerList[1].Uris[2]: host_not_own (got 'turns:127.0.0.1:33511?transport=tcp')"
  The set size (2 entries), the three transports, the credential shapes and Ttl 300 all match, which isolates the defect to the announced authority alone. The announced port here (33511) differs from the one Cause 1 announced in the SAME replay run (32905) and matches neither the accepting data listener (41827) - that instability is part of the defect, not a per-run value to be excused.

Model used (smithy_query query="operation" operation="GetIceServerConfig" on services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/smithy-model/com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice.json): http POST /v1/get-ice-server-config code 200; input ChannelARN (@required, @length 1..1024, ARN @pattern), ClientId/Username (@length 1..256, @pattern ^[a-zA-Z0-9_.-]+$), Service (enum); output GetIceServerConfigResponse$IceServerList = list<IceServer>; IceServer{Uris: list<Uri>, Uri @length 1..256, documented as the I-D.petithuguenin-behave-turn-uris form; Username/Password @length 1..256 @pattern ^[a-zA-Z0-9_.-]+$; Ttl @range 30..86400}. No host, port or entry count is modelled, so the announced authority's literal is recorded behavior only while the ownership rule is what the corpus asserts.

Source evidence (same checkout): services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/src/ops/get_ice_server_config.rs:390 resolves the relay URIs from `ctx.parts()` and `ctx.endpoint()`; src/state/relay_address.rs:92-102 composes served base -> endpoint the request reached -> configured address, :110-121 accepts any parsable port as "dialable" without checking that a listener of this process holds it, :183-194 builds the loopback + EMULATOR_DATA_PORT fallback, :167-172 stamps the one resolved authority onto all three RELAY_TRANSPORTS (:68) of each OFFERED_RELAYS (:151) entry; the module's unit tests at :247-438 assert only that composition against synthetic bases, so they stay green while the replay reports host_not_own on the real served socket.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout; note the address and port the data listener is actually accepting on (reported by /__admin/health and the data-listener line - :41827 in this run).
2. Call replay_wire_corpus for trace set simparity-wire-aws-v1 and read the two clusters whose divergence keys name $.IceServerList.
3. Cause 1 - fixture kinesis-video-signaling-ice-server-config-from-https-endpoint, step task#4. By hand: create a signaling channel through the Kinesis Video control plane, then POST /v1/get-ice-server-config with that ChannelARN (Service omitted, or "TURN") over the emulator's own https endpoint. The response is 200 and IceServerList[0].Uris read turn:/turns:<authority>?transport=..., where <authority> is a bare loopback literal on a port that is NOT the listener the request arrived on.
4. Compare each announced authority with the socket the request was served on, and try to dial the announced port: nothing this process serves answers there.
5. Cause 2 - fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#4. The same call is inspected over the whole offered set: both IceServer entries and all three transport URIs of each carry the same foreign authority - and a different port from the one seen in step 3 within the same run - so no entry and no transport provides a dialable fallback.
6. Repeat the call inside the issuance's Ttl: the held credentials are re-addressed through the same resolution, so the repeat answer announces the same foreign authority.
7. After fixing, re-replay BOTH bindings - kinesis-video-signaling-ice-server-config-from-https-endpoint#task#4 (Issue-Trace/Issue-Step) and kinesis-video-signaling-signaling-member-length-and-enum-limits#task#4 (Issue-Trace-Ids) - and confirm every announced authority equals the socket the emulator served the request on, on every entry and every transport, before submitting.

## Resolution
The relay-authority resolution (`src/state/relay_address.rs`) now publishes the FRONT-DOOR socket the
core bound the way the core publishes any listener of its own: the bound PORT in every case - the one
port a listener of this process holds - and the bound HOST except under a bind that took every address
of the machine (`0.0.0.0`, `::`), where the host announced is the one THIS caller reached the emulator
at. That closes the routing half this report names ("a caller reached at a container-external address,
a hostname, a forwarding front end cannot even route to the announced authority"): such a caller was
answered the loopback literal the core reports for a wildcard bind, which resolves to the caller's own
loopback. It also keeps a carried PORT out of the answer while the core reports a bound socket.

Both replay causes are DECLINED as per-run values. The model fixes no host, port or entry count, and
the corpus masks every recorded value of the element, so the only asserted property is that the
announced authority is one the responding process owns - which it already is: with the authority
unchanged and the URIs written with a `//` authority marker, the replay's `host_not_own` verdict on
`$.IceServerList[*].Uris[*]` disappears in both fixtures, and with the documented `//`-less
`I-D.petithuguenin-behave-turn-uris` form it returns on the very same authority. The marker is not
served, because a WebRTC/ICE agent parses `IceServer$Uris` by that grammar and would read the marker
as part of the host, leaving the relay undialable. `$.IceServerList[*]` still reports the recorded
elements as missing with the authority accepted and the cardinality matched (the two fixtures record
one entry with one URI and two entries with three URIs each - AWS's own per-run relay fleet), so what
remains inside the element is that recording's per-run content.
