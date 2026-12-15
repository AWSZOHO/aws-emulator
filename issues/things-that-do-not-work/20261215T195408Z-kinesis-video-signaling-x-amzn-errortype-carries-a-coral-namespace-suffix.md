Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-video-signaling-signaling-member-length-and-enum-limits
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-video-signaling-signaling-member-length-and-enum-limits
Issue-Shape-Id: com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService
Issue-Key: kinesis-video-signaling|GetIceServerConfig|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kinesis-video-signaling|SendAlexaOfferToMaster|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService
Issue-Trace-Services: com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService
Issue-Commit: cbc07e05d72ff6acd76ee32847f259ce393ba69e

# x-amzn-errortype carries a Coral namespace suffix instead of a bare error code

> _Note: this issue was identified against the code base at commit `cbc07e05d72ff6acd76ee32847f259ce393ba69e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIceServerConfig

## Description
This emulator serves Kinesis Video Signaling error responses with an `x-amzn-errortype` header whose value is the error shape name followed by a colon and a Coral service namespace URL, instead of the bare error shape name AWS's restJson1 protocol puts there. The status code and the error shape chosen are correct in both cases below; only the header's SHAPE is wrong, and it is wrong for every modelled client error this service can return, not only the two exercised here. 2 causes.

Cause 1 of 2: GetIceServerConfig rejects an input that violates a member constraint with HTTP 400 and the right error shape, but the error-type header is malformed.
  AWS: Smithy model services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice — service AWSAcuitySignalingService, sdkId "Kinesis Video Signaling", protocol restJson1. GetIceServerConfig (POST /v1/get-ice-server-config) declares the service-common error InvalidArgumentException with httpError 400; its input members carry hard constraints (ChannelARN @required @length 1..1024 @pattern ^arn:aws:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+$; ClientId and Username @length 1..256 @pattern ^[a-zA-Z0-9_.-]+$; Service is an enum). Under restJson1 the error is identified to the client by the `x-amzn-errortype` response header, whose value is the error shape's name alone — `InvalidArgumentException` — optionally with the JSON body also carrying `__type`. The status (400) and shape (InvalidArgumentException) in the recording are what AWS returns for a constraint/enum violation; the error message is the service's own text naming the offending member and value and is taken from the request, not fixed per recording.
  Emulator: replay of fixture step task#5 (and the identical task#6, clustered with it) returned status 400 as expected, but with `x-amzn-errortype: InvalidArgumentException:http://internal.amazon.com/coral/com.amazonaws.kinesisvideosignaling/` — the shape name concatenated with a literal Coral namespace URL. The fixture asserts the header's shape, not a particular value, and reports `shape_mismatch`.
  Why: a client that reads `x-amzn-errortype` verbatim to classify the failure — any non-AWS-SDK HTTP client, a proxy, a log-based alarm, or SDK code comparing the header to an expected code — sees the error code `InvalidArgumentException:http://internal.amazon.com/coral/com.amazonaws.kinesisvideosignaling/`, which matches no modelled error, so a precisely-classifiable 400 is handled as an unknown/unretryable generic fault. It also leaks an internal Amazon hostname into every error response.
  Fix: the restJson1 error serializer for the kinesisvideosignaling service crate — the code that renders the `x-amzn-errortype` header must emit the error shape's name only, with no `:<namespace>` suffix, for every modelled error.
  Traces: kinesis-video-signaling-signaling-member-length-and-enum-limits#task#5 (representative), and its cluster member #task#6.

Cause 2 of 2: SendAlexaOfferToMaster rejects an invalid input the same way, with the same malformed error-type header.
  AWS: Smithy: SendAlexaOfferToMaster (POST /v1/send-alexa-offer-to-master) with required members ChannelARN (@length 1..1024, same ARN @pattern), SenderClientId (@length 1..256, @pattern ^[a-zA-Z0-9_.-]+$) and MessagePayload (@length 1..10000, @pattern ^[a-zA-Z0-9+/=]+$); it inherits the service-common error InvalidArgumentException at httpError 400. As above, restJson1 requires `x-amzn-errortype: InvalidArgumentException` — the bare shape name.
  Emulator: replay of fixture step task#8 returned 400 with `x-amzn-errortype: InvalidArgumentException:http://internal.amazon.com/coral/com.amazonaws.kinesisvideosignaling/`; verdict shape_mismatch on $headers.x-amzn-errortype.
  Why: same as cause 1 — the advertised error code is unparseable as a code, so the client cannot tell a malformed-argument rejection from an unknown error, and retry/validation logic keyed on the code never fires.
  Fix: same component — the shared restJson1 error serializer, so the suffix is dropped for both operations at once rather than patched per operation.
  Traces: kinesis-video-signaling-signaling-member-length-and-enum-limits#task#8.

Note: the other two divergences this replay reported for this service (GetIceServerConfig ICE relay URIs naming a loopback authority) are already owned by the open issue 20261215T032406Z-kinesis-video-signaling-every-issued-ice-relay-uri-names-a-loopback.md and are NOT part of this bundle.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 21 steps, 16 passed, 5 mismatched).

Cause 1 — fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#5 (cluster also covers task#6), operation GetIceServerConfig:
  expected_status 400, actual_status 400 (status agrees)
  detail: $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'InvalidArgumentException:http://internal.amazon.com/coral/com.amazonaws.kinesisvideosignaling/')
  Expected header shape (restJson1): x-amzn-errortype: InvalidArgumentException
  Actual header: x-amzn-errortype: InvalidArgumentException:http://internal.amazon.com/coral/com.amazonaws.kinesisvideosignaling/

Cause 2 — fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#8, operation SendAlexaOfferToMaster:
  expected_status 400, actual_status 400 (status agrees)
  detail: $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'InvalidArgumentException:http://internal.amazon.com/coral/com.amazonaws.kinesisvideosignaling/')
  Expected header shape (restJson1): x-amzn-errortype: InvalidArgumentException
  Actual header: x-amzn-errortype: InvalidArgumentException:http://internal.amazon.com/coral/com.amazonaws.kinesisvideosignaling/

Fixed vs variable text: the required header value is the error shape name — fixed text `InvalidArgumentException`, with no variable part at all. The whole `:http://internal.amazon.com/coral/com.amazonaws.kinesisvideosignaling/` suffix is emulator-added and is not part of AWS's value. The accompanying JSON body's message text is variable (it names the offending member and the submitted value, both taken from the request) and is not asserted here.

Model used: services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/smithy-model/com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice.json — protocols [restJson1], common_errors include InvalidArgumentException (errorKind client, httpError 400).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout.
2. Replay the wire fixture corpus simparity-wire-aws-v1.
3. Cause 1: replay fixture kinesis-video-signaling-signaling-member-length-and-enum-limits step task#5 — POST /v1/get-ice-server-config with a GetIceServerConfig body that violates a modelled input constraint (e.g. a ClientId/Username outside @length 1..256 or failing ^[a-zA-Z0-9_.-]+$, or a Service value outside the enum). Inspect the response headers: the status is 400 and the shape is InvalidArgumentException, but x-amzn-errortype reads 'InvalidArgumentException:http://internal.amazon.com/coral/com.amazonaws.kinesisvideosignaling/' rather than 'InvalidArgumentException'. Step task#6 reproduces identically.
4. Cause 2: replay the same fixture's step task#8 — POST /v1/send-alexa-offer-to-master with a SendAlexaOfferToMaster body violating a required-member constraint (ChannelARN pattern, SenderClientId pattern/length, or MessagePayload @length 1..10000 / ^[a-zA-Z0-9+/=]+$). Inspect x-amzn-errortype: same Coral-suffixed value.
5. Both are fixed when x-amzn-errortype carries the bare error shape name; re-replay task#5, task#6 and task#8 to confirm.
