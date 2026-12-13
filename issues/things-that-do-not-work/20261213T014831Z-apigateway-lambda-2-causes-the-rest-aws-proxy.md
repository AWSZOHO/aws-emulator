Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda.deep-apigw-integration-rest-aws-proxy-event-carries-the-v1-structure apigateway__lambda.streamed-reply-header-maps-merge-listing-a-repeated-pair-once
Issue-Key: apigateway__lambda.deep-apigw-integration-rest-aws-proxy-event-carries-the-v1-structure|run#26|AssertionError|assert mvh.get("X-Multi") == ["one", "two"], (
Issue-Key: apigateway__lambda.streamed-reply-header-maps-merge-listing-a-repeated-pair-once|run#27|AssertionError|assert (headers.get("transfer-encoding") or "").lower() == "chunked", (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 0d95e0d5a13d0c0f973fb89b60d222926c05f3e3

# apigateway__lambda: 2 causes — the REST AWS_PROXY event drops repeated headers from multiValueHeaders, and a reply with no Content-Length is buffered and given one instead of being sent chunked

> _Note: this issue was identified against the code base at commit `0d95e0d5a13d0c0f973fb89b60d222926c05f3e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Two net-new causes in the API Gateway REST -> Lambda data plane. The open issue 20261208T053524Z-apigateway-lambda-apigateway-rest-lambda-authorizer-refusals-carry-the-wrong.md and 20261130T034312Z-apigateway-lambda-a-deployed-rest-stage-whose-aws.md are adjacent but carry neither replay key below.

Cause 1 of 2: the AWS_PROXY (payload format 1.0) event's multiValueHeaders omits repeated request headers.
AWS: recorded behavior only for the event envelope (API Gateway's proxy event is not a Smithy shape). A REST API with an AWS_PROXY Lambda integration delivers a v1 proxy event carrying both `headers` (last value wins, original header casing preserved) and `multiValueHeaders`, a map from the header name — in the casing the client sent — to the ordered list of every value sent for it. A request sending `X-Multi: one` and `X-Multi: two` must arrive with `multiValueHeaders["X-Multi"] == ["one", "two"]`.
Emulator: `multiValueHeaders` has no entry for the repeated header at all — the map it delivers contains only the lowercased names `['accept', 'host', 'user-agent', 'x-multi']` and looking up `X-Multi` yields None, so both the repeated-value list and the sent header casing are lost.
Why: a handler that reads repeated headers (Cookie, Accept, X-Forwarded-For, any multi-valued custom header) through multiValueHeaders — the only place the v1 event exposes them — sees nothing, and any handler keying on the header's sent casing misses it.
Fix: the REST AWS_PROXY event builder's header mapping (populate multiValueHeaders with the original-cased name and the full ordered value list).
Traces: apigateway__lambda.deep-apigw-integration-rest-aws-proxy-event-carries-the-v1-structure.

Cause 2 of 2: a reply that declares neither Content-Length nor Transfer-Encoding is buffered and answered with a Content-Length instead of being sent chunked.
AWS: recorded behavior only. When the integration's reply names neither Content-Length nor Transfer-Encoding, API Gateway streams it to the client with `Transfer-Encoding: chunked` and no Content-Length; the repeated header pair in the reply's header maps is merged and listed once.
Emulator: the response arrives with `transfer-encoding` absent and `content-length: <n>` set, i.e. the whole reply was buffered to completion and re-framed with a length.
Why: a client that relies on chunked framing to begin consuming a reply before it is complete — and any client asserting on the framing API Gateway promises — sees a different transfer encoding, and streaming behaviour collapses into buffering.
Fix: the API Gateway front door's response framing for integration replies that declare no body length.
Traces: apigateway__lambda.streamed-reply-header-maps-merge-listing-a-repeated-pair-once.

## Evidence
Cause 1 — `AssertionError: a repeated header must arrive as a list in multiValueHeaders, got None (all: ['accept', 'host', 'user-agent', 'x-multi'])`; expected `multiValueHeaders["X-Multi"] == ["one", "two"]`.

Cause 2 — `AssertionError: a reply naming neither Content-Length nor Transfer-Encoding must be sent chunked; got transfer-encoding=None content-length='14'`.

## Steps to Reproduce
1. Deploy a REST API with an AWS_PROXY Lambda integration whose handler echoes its event.
2. Send a request repeating one header (`X-Multi: one`, `X-Multi: two`) and inspect the event -> multiValueHeaders has no `X-Multi` entry.
3. Have the integration reply without Content-Length or Transfer-Encoding and inspect the response headers at the client -> `content-length` is present and `transfer-encoding: chunked` is absent.
