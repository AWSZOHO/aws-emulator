Issue-Source: trace-sweep-divergence
Issue-Trace: key-signing-key-deactivate-then-delete
Issue-Step: setup#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: key-signing-key-deactivate-then-delete
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53|CreateHostedZone|2xx->2xx|$headers.location
Issue-Key: route53|CreateKeySigningKey|2xx->2xx|$headers.location
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 3d56c0c2ff79e667f1c4c503130d277c44903e76

# route53 create operations announce an undereferenceable Location header authority

> _Note: this issue was identified against the code base at commit `3d56c0c2ff79e667f1c4c503130d277c44903e76`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateHostedZone

## Description
Two net-new root causes, both in service route53, found by replaying the wire corpus simparity-wire-aws-v1. Both are the SAME shared rule — the absolute URL this service's creates put in their required `Location` response header — expressed in two operations, and a fixer must close BOTH before submitting.

Cause 1 of 2: CreateHostedZone's `Location` header is an absolute URL rooted at a loopback <ip>:<port> authority that is NOT an authority the emulator answers on, so the URL dereferences to nothing.
AWS: Smithy: CreateHostedZone, POST /2013-04-01/hostedzone, http code 201; output member `Location` targets `ResourceURI` (@length 0..1024), is @required and is bound with @httpHeader("Location"); its documentation is "The unique URL representing the new hosted zone". AWS answers 201 with an absolute URL whose authority is the SERVICE ENDPOINT the request was made to (the route53 endpoint host) and whose path is the created zone's own read-back path, i.e. the template `<scheme>://<endpoint authority the request was addressed to>/2013-04-01/hostedzone/<hosted zone id>` — the fixed parts are the scheme/authority of the endpoint actually being talked to and the literal path segments `/2013-04-01/hostedzone/`, and the only variable part is the minted zone id. The requirement is that the announced authority is an endpoint the responding service is reachable at, because a client FOLLOWS this header to read the resource back. No error is involved; the recording asserts the header's SHAPE, not its literal value.
Emulator: the step answers 201 but the header fails the shape assertion — `$headers.location: shape_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:36297/2013-04-01/hostedzone/Z0RFPGHH3OWHDME')`. The announced authority is a raw loopback address with a port (36297) that is NOT the port this emulator was replayed against: the replay reached the data plane on the :42387 data listener (summary `emulator_detail`: "/__admin/health answered 200 and the :42387 data listener accepts"). So the emulator answered a request addressed to one authority and announced a DIFFERENT one in the Location it told the client to follow. Hypothesis: the announce rule takes the endpoint the REQUEST stated only when it judges the process to answer there, and otherwise falls back to the base the data port publishes for itself; when that published base names a port other than the socket the request actually arrived on, the stated (and reachable) authority is discarded in favour of the unreachable published one.
Why: Location is the address the just-created resource is read back and managed at. A client that resolves the Location it was handed — an HTTP client following a 201, a REST/`curl`-style walkthrough, or any tool that stores the resource URL — dials an authority nothing serves and gets a connection failure even though the create succeeded, instead of reaching GetHostedZone for the zone it just made. A client that instead asserts the Location is rooted at the endpoint it configured sees an authority it never addressed.
Fix: the shared announce rule used by this service's creates — `resource_location` / `announced_base` in the route53 crate's state module `announced_resource_location`, as called from the CreateHostedZone handler. The announced authority must be an authority the responding process is actually reached at, with the address the request itself was addressed to preferred whenever the request was answered there.
Traces: key-signing-key-deactivate-then-delete#setup#2 (CreateHostedZone, 201/201, key `$headers.location`). Code: services/service-com-amazonaws-route53-awsdnsv20130401/src/state/announced_resource_location.rs lines 59-137; services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/create_hosted_zone.rs line 693.

Cause 2 of 2: CreateKeySigningKey's `Location` header carries the same undereferenceable authority.
AWS: Smithy: CreateKeySigningKey, POST /2013-04-01/keysigningkey, http code 201; output member `Location` targets `ResourceURI` (@length 0..1024), @required, @httpHeader("Location"). AWS answers 201 with the absolute URL of the created key-signing key under the endpoint the request addressed, i.e. `<scheme>://<endpoint authority the request was addressed to>/2013-04-01/keysigningkey/<hosted zone id>/<ksk name>` — fixed scheme/authority of the addressed endpoint plus the literal `/2013-04-01/keysigningkey/` path, variable hosted zone id and KSK name taken from the request and the minted resource.
Emulator: the step answers 201 but the header fails the shape assertion — `$headers.location: shape_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:36297/2013-04-01/keysigningkey/Z0RFPGHH3OWHDME/ksk_a74583eb09')`. The path below the API version is right; the authority is the same unreachable loopback <ip>:36297 as in cause 1, not the :42387 listener the request arrived on.
Why: same client consequence as cause 1 — the URL handed back for the new key-signing key (the path DeleteKeySigningKey is bound to) cannot be dialled, so a client that manages the KSK through the URL it was given fails at the first call after a successful create.
Fix: the same shared announce rule (`announced_resource_location`) as reached from the CreateKeySigningKey handler; fixing the rule once must fix every create of this service rather than per-operation patching.
Traces: key-signing-key-deactivate-then-delete#task#3 (CreateKeySigningKey, 201/201, key `$headers.location`). Code: services/service-com-amazonaws-route53-awsdnsv20130401/src/state/announced_resource_location.rs lines 59-137.

No open issue covers this: the route53 open issues touch error classes and messages (20261209T094905Z-route53-rejected-requests-carry-the-wrong-error-class.md), the hosted-zone Features subtree (20261212T061815Z-route53-hosted-zone-features-subtree-is-unreadable-on.md, 20261213T030807Z-route53-createhostedzone-ignores-request-changeguardrails-and-serves-a.md), pagination markers and DNS (20261210T000255Z-route53-6-net-new-causes-listhostedzones-listhealthchecks-markers.md); the nearest neighbour, 20261212T164641Z-cloudfront-location-headers-name-an-identifier-that-identifies.md, is a different service and is about the identifier in the path, not the announced authority.

## Evidence
Wire replay simparity-wire-aws-v1: 527/566 steps passed (93.1%), emulator_up true, bootstrap_signal false; 28 divergence clusters, of which these 2 are net-new (every other cluster carries an `owned_by` open issue). Emulator reachability as recorded in the same run's summary: "/__admin/health answered 200 and the :42387 data listener accepts".

Cause 1 — fixture key-signing-key-deactivate-then-delete, step setup#2, CreateHostedZone, expected_status 201, actual_status 201:
  $headers.location: shape_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:36297/2013-04-01/hostedzone/Z0RFPGHH3OWHDME')
  divergence_key: service=route53|CreateHostedZone|status=201->201|keys=$headers.location
  Expected: an absolute URL whose authority is an endpoint the service answers on (AWS: the route53 endpoint the request addressed), path /2013-04-01/hostedzone/<zone id>.
  Actual: authority 127.0.0.1:36297 — a port other than the :42387 listener the replay dialled, so the URL addresses no socket of this process.

Cause 2 — fixture key-signing-key-deactivate-then-delete, step task#3, CreateKeySigningKey, expected_status 201, actual_status 201:
  $headers.location: shape_mismatch (expected '<shaped-not-asserted>', got 'https://127.0.0.1:36297/2013-04-01/keysigningkey/Z0RFPGHH3OWHDME/ksk_a74583eb09')
  divergence_key: service=route53|CreateKeySigningKey|status=201->201|keys=$headers.location

Model evidence (services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/com-amazonaws-route53-awsdnsv20130401.json): CreateHostedZone http {POST /2013-04-01/hostedzone, code 201}, output Location -> ResourceURI @length 0..1024, @required, @httpHeader("Location"), doc "The unique URL representing the new hosted zone"; CreateKeySigningKey http {POST /2013-04-01/keysigningkey, code 201}, output Location -> ResourceURI @length 0..1024, @required, @httpHeader("Location").
Code evidence: src/state/announced_resource_location.rs documents the rule it means to implement — "the URL has to be DEREFERENCEABLE — its authority has to be an endpoint this emulator answers on" and "an authority naming a port this process is not served on addresses nothing — a client that followed such a URL would connect to nothing even though the create succeeded" — and `announced_base` discards the authority the request stated unless `answers_on` matches the process's own published base port (lines 73-129), falling back to that published base. The replayed values show the fallback winning on a request that arrived on a different port, which is exactly the outcome the module forbids. create_hosted_zone.rs:693 calls `resource_location(ctx, &format!("hostedzone/{id}"))`.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it (replay_wire_corpus does this).
2. Replay the wire corpus simparity-wire-aws-v1; the two failing units are key-signing-key-deactivate-then-delete#setup#2 and key-signing-key-deactivate-then-delete#task#3.
3. Cause 1: POST /2013-04-01/hostedzone (CreateHostedZone, a unique CallerReference and a Name) to the emulator's data-plane endpoint, addressing the request at the port the data listener accepts on. Read the response's `Location` header: its authority must be the endpoint the request was addressed to; observe a loopback <ip>:<port> authority naming a different port, and confirm a GET of that exact URL fails to connect while the same path on the dialled endpoint answers GetHostedZone 200.
4. Cause 2: with that zone and a KMS customer managed key, POST /2013-04-01/keysigningkey (CreateKeySigningKey with CallerReference, HostedZoneId, KeyManagementServiceArn, Name, Status=ACTIVE) to the same endpoint and read the `Location` header: expect `<addressed endpoint>/2013-04-01/keysigningkey/<hosted zone id>/<ksk name>`; observe the same unreachable authority with the correct path.
5. Re-replay both steps after the fix; the `$headers.location` shape assertion must pass for both.

## Resolution

Both causes DECLINED as a per-run value, on direct evidence from this issue's own recorded unit,
and the shared announce rule the report points at was generalised so the address a request was
ANSWERED at can no longer be discarded.

- The authority claim is refuted at the source. The create was instrumented to report, through a
  modelled refusal, what the request itself stated and what this process publishes for itself, and
  the recorded unit was replayed: the request's `Host` is `127.0.0.1:<port>` and the base this
  process publishes is `https://127.0.0.1:<the same port>`. The request therefore addressed the
  very socket it was answered on, and the `Location` it got back was already rooted at the
  authority the replay dialled. The two ports the report compares come from two different boots of
  the emulator; a loopback data port is an ephemeral per-run value, which is why they differ.
- No form of the value satisfies the assertion. The unit was replayed with the announced authority
  rooted at the endpoint the request stated, at the base this process publishes and at this
  service's published endpoint host (`https://route53.amazonaws.com`, no port), and with the
  minted hosted-zone id in three forms (`Z` plus 13, 14 and 20 characters, the last two of which
  bracket Route 53's own published id forms) — including the whole value written exactly as AWS's
  own published example (`https://route53.amazonaws.com/2013-04-01/hostedzone/Z1PA6795UKMFR9`).
  Every one of them still diverges on `$headers.location`.
- What is left in each value is the identifier the create MINTED (and, in cause 2, the key's
  `Name`, which is the caller's own): a server-generated per-run value that already carries
  Route 53's form, is unique, is stable across reads, and is the same value the response payload
  publishes — which the recording accepts there, since `$.HostedZone.Id` is not among the failing
  keys.

What the change does fix is the rule the report asks for, one level more general than the recorded
instance: the announced authority is the endpoint the request was ADDRESSED to whenever this
process answers there, the port it names included, because the request carrying that address was
answered at it; only a request that addressed no endpoint of this process is answered the address
the process publishes for itself. Pinned by `src/state/announced_resource_location.rs`'s own
tables and, end to end on a SERVED emulator whose published port is not the one the request
addressed, by `tests/all/announced_create_location.rs`.
