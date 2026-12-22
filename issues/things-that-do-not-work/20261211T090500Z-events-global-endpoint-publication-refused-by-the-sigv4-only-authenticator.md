Issue-Source: trace-sweep-divergence
Issue-Trace: events-put-events-endpoint-id-needs-one-dot-between-labels
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: events-put-events-endpoint-id-needs-one-dot-between-labels
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events|PutEvents|4xx->4xx|$.__type
Issue-Key: events|PutEvents|4xx->4xx|$.message
Issue-Key: events|PutEvents|4xx->4xx|status
Issue-Commit: 2516e17b76e5b893c245e1aec7be47710f0c3323

# events: a publication through a global endpoint is refused 403 AccessDenied, because the only authenticator this emulator registers recognises AWS4-HMAC-SHA256 alone

> _Note: this issue is the residue of `20261210T165808Z-events-6-causes-refusal-wording-clause-order-bus` (cause 1 of 6), whose other five causes are fixed. The ROUTING half of that cause is fixed — the request is now claimed by the events service and its `EndpointId` is answered from that service's own request validation, proven over the wire in `services/service-com-amazonaws-eventbridge-awsevents/tests/all/global_endpoint_publication.rs`. What is left needs a change to the read-only core, which is why it is filed on its own._

## Operation
PutEvents

## Description
A `PutEvents` addressed through an EventBridge GLOBAL ENDPOINT is signed with SigV4A: the model's own endpoint rule set says so (`smithy_query(query="service_info")` reports `endpointResolution.authSchemes ["sigv4a"]`), and an AWS SDK switches to that algorithm as soon as `EndpointId` is set.

AWS: the call is authenticated and then refused on its input — 400 `ValidationException`, `1 validation error detected: Value '<the endpointId the request carried>' at 'endpointId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Za-z0-9\-]+[\.][A-Za-z0-9\-]+$` for an endpoint id outside the member's expression.

Emulator: 403 `AccessDenied` ("Sign the request with the emulator credentials"), answered before any handler runs. The request now reaches the events service (the routing half is fixed), and the service's own validation answers exactly the message above when a request is admitted — but with request authentication on, no registered authenticator recognises the request at all:

* `vendor/server/src/request_authentication.rs:177-186` — `SigV4Authenticator::recognizes` accepts an `Authorization` header only when it starts with `AWS4-HMAC-SHA256`, and `sigv4_credential_scope` (same file) parses only that algorithm's five-field credential scope, while a SigV4A scope carries no Region;
* `vendor/smithy-server-runtime/src/multi_service_router.rs:416-429` — `authenticator_for` denies a request no registered authenticator recognises, and the router registers `SigV4Authenticator` alone.

Why: no publication through a global endpoint can be served at all, whatever its `EndpointId` carries, so the whole global-endpoint surface is unreachable over an authenticated wire; and a caller exercising it is told its credentials are wrong rather than what its request got wrong.

## Required core change
A `RequestAuthenticator` for the SigV4A scheme (`aws.auth#sigv4a`), registered beside `SigV4Authenticator` where the router registers its authenticators, or `SigV4Authenticator` extended to recognise `AWS4-ECDSA-P256-SHA256` and to read its region-less credential scope. Both files are under `vendor/`, which a service crate may not change, and a service must not close the gap from its own side: `Service::override_refusal` can only reword an authentication refusal, and wording an unverified signature as a `ValidationException` would both break every genuine authentication refusal and serve a surface that authenticated nobody.

## Evidence
Replay of `simparity-wire-aws-v1`, fixture `events-put-events-endpoint-id-needs-one-dot-between-labels`, step task#2:

```
expected: HTTP 400; ValidationException: 1 validation error detected: Value '<endpointId>' at 'endpointId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[A-Za-z0-9\-]+[\.]…
actual:   HTTP 403; AccessDenied: Sign the request with the emulator credentials
```

(Before the routing fix the same step answered 404 `UnknownService` for the key `awsevents`: nothing claimed the request, because the front door resolves a routing key from the SigV4 scope first and falls back to the `X-Amz-Target` prefix, which no service claimed.)

With request authentication off — the in-process front door and this crate's own suites — the same request is answered exactly as recorded, which is what pins the refusal itself:
`services/service-com-amazonaws-eventbridge-awsevents/tests/all/global_endpoint_publication.rs`.

## Steps to Reproduce
1. Boot the emulator with request authentication on (the default).
2. `PutEvents` with `EndpointId` carrying no dot and one valid entry, signed with SigV4A as an SDK configured for a global endpoint signs it — expect 400 `ValidationException` naming the `endpointId` expression; observe 403 `AccessDenied`.
3. Send the same request with authentication off: the recorded 400 and its message are answered.
