Issue-Source: trace-sweep-divergence
Issue-Trace: key-signing-key-deactivate-then-delete
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: key-signing-key-deactivate-then-delete route53-record-geoproximity-location-refusals route53-record-routing-policy-change-batch-refusals
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateHostedZone|2xx->2xx|$headers.location
Issue-Key: route53|CreateKeySigningKey|2xx->2xx|$headers.location
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 05150677a4eaa11eefc89aa462a427c68b9ef102

# route53 create responses publish a Location header for an endpoint that is not the one serving the request

> _Note: this issue was identified against the code base at commit `05150677a4eaa11eefc89aa462a427c68b9ef102`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedZone

## Description
Two net-new causes in service route53 sharing one root cause: the `Location` response header the 201-create paths emit is built from an authority the emulator picked for itself rather than from the endpoint the request was actually addressed to and is being served on, so the URI it hands back addresses nothing a client can follow. Both causes are reported by the replay with an empty `owned_by` and an empty `stub_path`; no open issue carries either replay key (the closest route53 Location-shaped reports concern published DNS names and load-balancer authorities, not this header). Each cause is numbered with its own fixture and step, and BOTH must be closed before submitting.

Cause 1 of 2: CreateHostedZone's Location header names a host:port the emulator does not serve.
AWS: Smithy (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): CreateHostedZone POST /2013-04-01/hostedzone, http code 201; output member `Location` -> ResourceURI (@length 0..1024), @required, bound @httpHeader("Location"). Recorded behavior only for the value itself (the fixture asserts its shape, not its literal text): AWS returns an absolute URI whose scheme+authority are the service endpoint the request was sent to and whose path is the created resource's own path, `/2013-04-01/hostedzone/<HostedZoneId>` — i.e. a GET of the Location by the same client reaches the resource just created.
Emulator: the header is returned as an absolute URI on an authority that is NOT the listener serving the corpus — the replay is served on the data listener the run reports as accepting, while the header announces a different host and port (`https://<other-host>:<other-port>/2013-04-01/hostedzone/<HostedZoneId>`), which the comparator reports as `$headers.location: shape_mismatch`. The path component is correct; the announced authority is not the one the request arrived on.
Why: the Location header is the documented way to fetch a freshly created hosted zone, and SDK/HTTP clients that follow it (and any tool that treats a 201 Location as canonical) are sent to an address the emulator is not listening on — they get a connection failure instead of the zone, even though the create succeeded. Because the authority is self-announced rather than derived from the request, it is also wrong in every deployment whose host/port differ from the one baked in.
Fix: the CreateHostedZone handler's response serializer, where the `Location` header is rendered — it must derive scheme and authority from the incoming request (its Host/forwarded headers, i.e. the endpoint the caller reached) and append only the resource path, instead of composing an authority of its own.
Traces: key-signing-key-deactivate-then-delete#setup#2 (cluster also covers route53-record-geoproximity-location-refusals#task#1 and route53-record-routing-policy-change-batch-refusals#task#1).

Cause 2 of 2: CreateKeySigningKey's Location header has the same self-announced authority.
AWS: Smithy: CreateKeySigningKey POST /2013-04-01/keysigningkey, http code 201; output member `Location` -> ResourceURI (@length 0..1024), @required, @httpHeader("Location"). Recorded behavior only: an absolute URI on the endpoint the request was addressed to, path `/2013-04-01/keysigningkey/<HostedZoneId>/<Name>`.
Emulator: same divergence class — `$headers.location: shape_mismatch`; the KSK path is composed correctly but prefixed with a host:port the emulator is not reached on.
Why: identical client impact for the DNSSEC key-signing-key create path; a client that follows the 201 Location to read back the KSK cannot reach it.
Fix: the same header-rendering component, shared by the 201-create paths (CreateHostedZone, CreateKeySigningKey) — one request-derived base URI, not a configured or default authority.
Traces: key-signing-key-deactivate-then-delete#task#3.

Note on values: the concrete hosts, ports and generated ids in the evidence below are per-run and are NOT part of the requirement; the requirement is that the announced authority equal the endpoint serving the request and that the path identify the created resource.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 894 steps total / 858 passed / 29 mismatched / 7 blocked, score 96.0%, 16 divergence clusters. Emulator detail reported by the replay: "/__admin/health answered 200 and the :45785 data listener accepts".

Cause 1 — key-signing-key-deactivate-then-delete#setup#2, CreateHostedZone, expected 201 / actual 201, verdict mismatch, divergence_key `service=route53|CreateHostedZone|status=201->201|keys=$headers.location`:
  $headers.location: shape_mismatch (expected '<shaped-not-asserted>', got 'https://localhost:35595/2013-04-01/hostedzone/Z1JTMWPDPR3MGL0')
  affected_count 3: key-signing-key-deactivate-then-delete#setup#2, route53-record-geoproximity-location-refusals#task#1, route53-record-routing-policy-change-batch-refusals#task#1. owned_by: [] — stub_path: "".
The announced port (35595) is not the port the replay reaches the emulator on (45785), so the URI is unreachable from the client that received it.

Cause 2 — key-signing-key-deactivate-then-delete#task#3, CreateKeySigningKey, expected 201 / actual 201, verdict mismatch, divergence_key `service=route53|CreateKeySigningKey|status=201->201|keys=$headers.location`:
  $headers.location: shape_mismatch (expected '<shaped-not-asserted>', got 'https://localhost:35595/2013-04-01/keysigningkey/Z1JTMWPDPR3MGL0/ksk_9edf792ac3')
  affected_count 1. owned_by: [] — stub_path: "".

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): CreateHostedZone output {HostedZone @required, ChangeInfo @required, DelegationSet @required, VPC, Location -> ResourceURI @required @httpHeader("Location") @length 0..1024}, http {POST /2013-04-01/hostedzone, code 201}; CreateKeySigningKey output {ChangeInfo @required, KeySigningKey @required, Location -> ResourceURI @required @httpHeader("Location")}, http {POST /2013-04-01/keysigningkey, code 201}; ResourceURI = string @length 0..1024.

## Steps to Reproduce
1. git_clone the project repository and boot the emulator built from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus) and note the address the data listener is actually reached on.
3. Cause 1: fixture key-signing-key-deactivate-then-delete, step setup#2 — POST /2013-04-01/hostedzone and inspect the 201 response's Location header: its scheme+authority must be the endpoint the request was sent to, and a GET of that URI by the same client must return the created zone. (Same cluster: route53-record-geoproximity-location-refusals#task#1, route53-record-routing-policy-change-batch-refusals#task#1.)
4. Cause 2: fixture key-signing-key-deactivate-then-delete, step task#3 — POST /2013-04-01/keysigningkey for that zone and apply the same check to its 201 Location header (path /2013-04-01/keysigningkey/<HostedZoneId>/<Name>).
5. Re-replay both fixtures to confirm neither step reports $headers.location any more.
