Issue-Source: trace-sweep-divergence
Issue-Trace: iotwireless-gateway-resource-position-overwrite-and-read
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iotwireless-gateway-resource-position-overwrite-and-read wireless-gateway-position-round-trip
Issue-Shape-Id: com.amazonaws.iotwireless#iotwireless
Issue-Key: iotwireless|GetResourcePosition|2xx->4xx|$
Issue-Key: iotwireless|GetResourcePosition|2xx->4xx|status
Issue-Key: iotwireless|GetResourcePosition|2xx->2xx|$.properties.horizontalAccuracy
Issue-Key: iotwireless|GetResourcePosition|2xx->2xx|$.properties.timestamp
Issue-Key: iotwireless|GetResourcePosition|2xx->2xx|$.properties.verticalAccuracy
Issue-Key: iotwireless|GetResourcePosition|2xx->2xx|$headers.content-type
Issue-Key: iotwireless|GetResourcePosition|2xx->4xx|$headers.content-length
Issue-Key: iotwireless|GetResourcePosition|2xx->2xx|$.properties
Issue-Finder-Service: com.amazonaws.iotwireless#iotwireless
Issue-Trace-Services: com.amazonaws.iotwireless#iotwireless
Issue-Commit: b68b44f8776c6c980f73bdfded705ce8f60fdeca

# iotwireless GetResourcePosition returns 404 before first update and mis-serializes the GeoJSON payload

> _Note: this issue was identified against the code base at commit `b68b44f8776c6c980f73bdfded705ce8f60fdeca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourcePosition

## Description
GetResourcePosition in the iotwireless emulator diverges from AWS in four distinct ways, all on the resource-position read path. This bundle contains 4 causes; all four must be closed.

Cause 1 of 4: GetResourcePosition on an existing WirelessGateway whose position has never been set returns ResourceNotFoundException instead of an empty 200. Fixture iotwireless-gateway-resource-position-overwrite-and-read, step task#2.
  AWS: Smithy: GetResourcePosition GET /resource-positions/{ResourceIdentifier}?resourceType=, http code 200, output GetResourcePositionResponse.GeoJsonPayload (@httpPayload blob, not required); ResourceNotFoundException is modeled at httpError 404 and is reserved for a resource identifier that does not name an existing WirelessDevice/WirelessGateway. Recorded behavior: for a gateway that exists but carries no stored position, AWS answers 200 with an empty payload (no GeoJSON body).
  Emulator: answers 404 with body {"__type": "ResourceNotFoundException", "Message": "Resource not found.", "ResourceId": "<the requested ResourceIdentifier>", "ResourceType": "WirelessGateway"} — i.e. it treats "no position record stored" as "resource does not exist". The ResourceId/ResourceType values are taken from the request; "Resource not found." is the fixed text.
  Why: a client that reads a position before writing one (the normal read-before-write / "has a position been set?" probe) gets a hard 404 and an exception instead of an empty 200, so position-management code aborts or retries resource creation that already succeeded.
  Fix: the GetResourcePosition handler in the iotwireless service crate — the not-found decision must be driven by existence of the WirelessGateway/WirelessDevice in state, not by presence of a position record; a missing position record must serve 200 with no payload.
  Traces: iotwireless-gateway-resource-position-overwrite-and-read#task#2.

Cause 2 of 4: the same empty-position read on a second fixture, confirming the fault is not fixture-specific. Fixture wireless-gateway-position-round-trip, step task#2.
  AWS: as Cause 1 — 200 with an empty payload for a gateway that exists and has no position.
  Emulator: 404 with __type ResourceNotFoundException and Message "Resource not found.", ResourceId set to the requested gateway id, ResourceType "WirelessGateway".
  Why: same client impact as Cause 1; listed separately because it is a separate recorded cluster a fixer must re-replay.
  Fix: same handler path as Cause 1.
  Traces: wireless-gateway-position-round-trip#task#2.

Cause 3 of 4: after UpdateResourcePosition, the read-back GeoJSON payload drops the accuracy properties, renders the timestamp in the wrong format, and is served with the wrong Content-Type. Fixture iotwireless-gateway-resource-position-overwrite-and-read, step task#4 (also task#6, and wireless-gateway-position-round-trip#task#4).
  AWS: Smithy: GetResourcePosition.GeoJsonPayload is an @httpPayload blob carrying a GeoJSON document; the model states no mediaType, so content-type and property rendering are recorded behavior only. Recorded behavior: the response carries header content-type: application/json; the GeoJSON Feature's properties object contains verticalAccuracy and horizontalAccuracy (0 in the recording, i.e. the accuracy values carried in the stored position) and a timestamp rendered in AWS's Java-Date form "EEE MMM dd HH:mm:ss zzz yyyy" (recorded example "Fri Nov 30 18:35:24 UTC 2018" — the weekday/month/time/zone/year are values from the stored position, the layout is the fixed part).
  Emulator: serves content-type: application/octet-stream (the default blob content type), omits $.properties.verticalAccuracy and $.properties.horizontalAccuracy entirely, and renders $.properties.timestamp as ISO-8601 ("2018-11-30T18:35:24Z" for the same stored instant) instead of AWS's Date form.
  Why: a client that parses the response as JSON on content-type, or reads horizontalAccuracy/verticalAccuracy, or parses the timestamp with AWS's documented GeoJSON format, fails: the body is announced as a binary blob, two modeled properties are absent (indistinguishable from "no accuracy recorded"), and the timestamp string does not parse.
  Fix: the GetResourcePosition response serializer in the iotwireless service crate — set the payload's content type to application/json, emit the accuracy properties the stored position carries, and format the position timestamp with AWS's Date layout rather than RFC3339.
  Traces: iotwireless-gateway-resource-position-overwrite-and-read#task#4, iotwireless-gateway-resource-position-overwrite-and-read#task#6, wireless-gateway-position-round-trip#task#4.

Cause 4 of 4: after a position overwrite, the read-back payload loses the whole properties object. Fixture wireless-gateway-position-round-trip, step task#6.
  AWS: recorded behavior — the GeoJSON document returned after an UpdateResourcePosition overwrite still carries a properties object holding verticalAccuracy, horizontalAccuracy and timestamp; content-type is application/json.
  Emulator: $.properties is absent from the returned document altogether (not merely missing members), and content-type is application/octet-stream.
  Why: a client reading back an overwritten position gets a GeoJSON Feature with no properties at all, so accuracy and timestamp are unrecoverable and strict GeoJSON consumers reject the document.
  Fix: the UpdateResourcePosition state write plus the GetResourcePosition serializer in the iotwireless service crate — the overwrite path must preserve/rebuild the position's properties so the read-back document is complete.
  Traces: wireless-gateway-position-round-trip#task#6.

None of these are covered by the open iotwireless issues: 20261209T082312Z-iotwireless-read-responses-omit-modeled-members-and-confuse.md covers JSON read responses on other operations (it owns the ListQueuedMessages / GetWirelessGateway / GetResourceLogLevel / GetWirelessGatewayTask clusters, not the resource-position payload), 20261213T124346Z-iotwireless-resourcenotfoundexception-omits-resourceid-and-resourcetype-on-getwirelessdevice.md is about missing ResourceId/ResourceType on GetWirelessDevice (here they are present but the 404 itself is wrong), and 20261215T061303Z-iotwireless-associatewirelessgatewaywiththing-decides-conflict-and-not-found-from-the.md covers AssociateWirelessGatewayWithThing.

## Evidence
Cause 1 — iotwireless-gateway-resource-position-overwrite-and-read#task#2, GetResourcePosition:
  expected: status 200, body {} (no GeoJSON payload)
  actual:   status 404, body {"__type": "ResourceNotFoundException", "Message": "Resource not found.", "ResourceId": "3109cb73-ea01-49f2-9a83-96b4d02493ae", "ResourceType": "WirelessGateway"}

Cause 2 — wireless-gateway-position-round-trip#task#2, GetResourcePosition:
  expected: status 200, body {}
  actual:   status 404, body {"__type": "ResourceNotFoundException", "Message": "Resource not found.", "ResourceId": "7cb6226d-466c-48b2-b5f4-bfa93c170727", "ResourceType": "WirelessGateway"}, content-length 155

Cause 3 — iotwireless-gateway-resource-position-overwrite-and-read#task#4 (status 200 both sides):
  $.properties.verticalAccuracy: missing (expected 0, got None)
  $.properties.horizontalAccuracy: missing (expected 0, got None)
  $.properties.timestamp: expected 'Fri Nov 30 18:35:24 UTC 2018', got '2018-11-30T18:35:24Z'
  $headers.content-type: expected 'application/json', got 'application/octet-stream'
  Same cluster also at iotwireless-gateway-resource-position-overwrite-and-read#task#6 and wireless-gateway-position-round-trip#task#4.

Cause 4 — wireless-gateway-position-round-trip#task#6 (status 200 both sides):
  $.properties: missing (expected {'verticalAccuracy': 0, 'horizontalAccuracy': 0, 'timestamp': <shaped>}, got None)
  $headers.content-type: expected 'application/json', got 'application/octet-stream'

Model reference (services/service-com-amazonaws-iotwireless-iotwireless/smithy-model/com-amazonaws-iotwireless-iotwireless.json): GetResourcePosition GET /resource-positions/{ResourceIdentifier}, success code 200, output member GeoJsonPayload is an @httpPayload blob; ResourceNotFoundException httpError 404; UpdateResourcePosition PATCH on the same URI, success code 204.

## Steps to Reproduce
1. Create a WirelessGateway (CreateWirelessGateway) and note its Id.
2. GET /resource-positions/<id>?resourceType=WirelessGateway before any position is written. Expect 200 with an empty payload; the emulator returns 404 ResourceNotFoundException "Resource not found." (Causes 1 and 2).
3. PATCH /resource-positions/<id>?resourceType=WirelessGateway with a GeoJSON Feature carrying properties.horizontalAccuracy, properties.verticalAccuracy and properties.timestamp (expect 204).
4. GET the same resource position again. Expect content-type: application/json and a properties object containing horizontalAccuracy, verticalAccuracy and a timestamp in AWS's "EEE MMM dd HH:mm:ss zzz yyyy" form; the emulator serves application/octet-stream, omits both accuracy members and renders the timestamp as RFC3339 (Cause 3).
5. PATCH the position a second time (overwrite), then GET it again. Expect the properties object to still be present; the emulator returns the document with $.properties absent entirely (Cause 4).
6. Replay: replay_wire_corpus() — fixtures iotwireless-gateway-resource-position-overwrite-and-read (task#2, task#4, task#6) and wireless-gateway-position-round-trip (task#2, task#4, task#6).
