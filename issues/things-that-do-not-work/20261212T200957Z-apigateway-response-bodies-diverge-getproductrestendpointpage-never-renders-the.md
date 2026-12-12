Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-product-rest-endpoint-page-lifecycle
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-product-rest-endpoint-page-lifecycle http-api-created-date-utc-iso8601-millis
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|GetProductRestEndpointPage|2xx->2xx|$.statusException.message
Issue-Key: apigateway|GetApis|2xx->2xx|$.items[name="sim2real-probe-apigwv2-ts-cd4a672d"].createdDate
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: cabe2d7e99383b21c72b2e4202c81ba57d580e7f

# apigateway response bodies diverge: GetProductRestEndpointPage never renders the page and GetApis timestamps carry microseconds (2 causes)

> _Note: this issue was identified against the code base at commit `cabe2d7e99383b21c72b2e4202c81ba57d580e7f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProductRestEndpointPage

## Description
Two net-new ApiGatewayV2 (service token `apigateway`) response-body divergences found in this replay. Both answer the modeled HTTP status; the body content diverges. A fixer must close BOTH causes before submitting.

Cause 1 of 2 — GetProductRestEndpointPage reports its own inability to render in statusException.message instead of returning the rendered page (fixture apigatewayv2-product-rest-endpoint-page-lifecycle, step task#7; same cluster also covers task#9).
AWS: Smithy (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json) — GetProductRestEndpointPage is GET /v2/portalproducts/{PortalProductId}/productrestendpointpages/{ProductRestEndpointPageId}, modeled HTTP 200. Its output carries DisplayContent (jsonName displayContent) targeting EndpointDisplayContentResponse { Endpoint (required, __stringMin1Max1024), Body (__stringMin1Max32768, 'The API documentation'), OperationName (__stringMin1Max255) }, RawDisplayContent, Status targeting the Status enum (AVAILABLE | IN_PROGRESS | FAILED) and StatusException { Exception __stringMin1Max256, Message __stringMin1Max2048, 'The error message' }. The model does not fix the statusException text, so: recorded behavior only — the recording asserts this member as a service-shaped value (the corpus shows it as '<shaped-not-asserted>'), i.e. a page that AWS generated successfully, with statusException used only to report a genuine service-side generation failure. Status 200 in both recording and emulator.
Emulator: answers 200 but fills $.statusException.message with its own internal sentence. Its fixed text is 'Unable to generate the display content for restApiId <restApiId> stage <stageName> endpoint <httpMethod> <resourcePath>'; the variable parts (restApiId, stage name, HTTP method, resource path) are taken from the request/state and are NOT part of any requirement — the fixed sentence is the divergence. No rendered display content is produced.
Hypothesis: the portal-product REST endpoint-page renderer is unimplemented, so the handler short-circuits into statusException rather than producing displayContent/rawDisplayContent with Status AVAILABLE.
Why: a client reading a portal product's REST endpoint page never receives the page AWS returns, and a client that branches on the exception/message vocabulary (retry vs surface) sees wording that exists nowhere in API Gateway, so it cannot distinguish 'page not ready' from 'emulator cannot render'.
Fix: the GetProductRestEndpointPage handler and the portal-product display-content generation it depends on, plus the status/statusException fields it emits instead.
Related open issues that do NOT cover this cluster (the replay reports it with owned_by []): 20261209T133528Z-apigateway-getproductrestendpointpage-renders-only-the-endpoint-the-method.md (behavioral, page rendered but missing Body/OperationName) and 20261212T034528Z-apigateway-apigatewayv2-apigatewayv2-getproductrestendpointpage-returns-an-empty-rawdisplaycontent-when-includerawdisplaycontent.md (empty RawDisplayContent). The earlier wire issue on this exact field is no longer open, so this is a recurrence with no owner.
Traces: apigatewayv2-product-rest-endpoint-page-lifecycle#task#7 (and #task#9, same cluster).

Cause 2 of 2 — GetApis serializes items[].createdDate with microsecond precision (fixture http-api-created-date-utc-iso8601-millis, step task#3).
AWS: Smithy — GetApis is GET /v2/apis, HTTP 200; output member Items (jsonName items) targets __listOfApi, and Api$CreatedDate (jsonName createdDate) targets com.amazonaws.apigatewayv2#__timestampIso8601, which carries @timestampFormat("date-time"). On the wire AWS emits an RFC3339/ISO-8601 UTC instant whose fractional-second field is exactly three digits followed by 'Z': YYYY-MM-DDTHH:MM:SS.mmmZ. The requirement is that fixed layout (three fractional digits, 'Z' offset); the instant itself is a per-run clock value taken from the emulator's state and is never a requirement — the corpus asserts the member's shape, not the value.
Emulator: answers 200 with the right item set, but each item's createdDate carries SIX fractional digits (this run: a value of the form '<date>T<time>.710617Z'). The three extra fractional digits are the divergence.
Why: a client parsing this field with AWS's documented date-time format — strict RFC3339-millisecond parsers and several SDK/shape validators do — rejects or mis-parses the listing, and any consumer comparing a createdDate from CreateApi/GetApi or a real AWS recording against the listing sees an inequality that is purely formatting.
Fix: the apigatewayv2 response serializer's shared __timestampIso8601 / date-time formatting helper used when encoding list items for the GetApis handler's output — truncate/round the fractional second to exactly three digits and always keep the trailing 'Z'. Not a per-operation special case.
Related open issues that do NOT cover this cluster: 20261211T172804Z-apigateway-http-api-date-members-are-serialized-with.md and 20261211T192015Z-apigateway-getapis-serializes-items-createddate-with-microsecond-precision.md both record a GetApis replay key that embeds a per-run generated API name ($.items[name="...-680ce396"] / $.items[name="...-afe40cca"]), so this run's key ($.items[name="sim2real-probe-apigwv2-ts-cd4a672d"].createdDate) is unowned and the step is replayed by no filed issue. Fixing the shared serializer is expected to close all of them.
Traces: http-api-created-date-utc-iso8601-millis#task#3 (GetApis).

## Evidence
Cause 1 of 2 — replay cluster service=apigateway|GetProductRestEndpointPage|status=200->200|keys=$.statusException.message, verdict mismatch, stub_path '', owned_by [] (no open issue carries this replay key). Affected: apigatewayv2-product-rest-endpoint-page-lifecycle#task#7 and #task#9.
  Expected: HTTP 200 with the rendered page — displayContent { endpoint, body, operationName } (and rawDisplayContent when requested), status AVAILABLE, and no emulator-authored statusException; the recording asserts statusException.message as a service-shaped value ('<shaped-not-asserted>').
  Actual: HTTP 200, $.statusException.message = 'Unable to generate the display content for restApiId mp67t4dbd4 stage sim2real-probe-apigatewayv2-prepstg-0c1247d8 endpoint GET /items'. Fixed text (the defect): 'Unable to generate the display content for restApiId ... stage ... endpoint ...'. Variable parts taken from request/state and not requirements: the api id 'mp67t4dbd4', the stage name, and 'GET /items'.

Cause 2 of 2 — replay cluster service=apigateway|GetApis|status=200->200|keys=$.items[name="sim2real-probe-apigwv2-ts-cd4a672d"].createdDate, verdict mismatch, stub_path '', owned_by [].
  Expected: HTTP 200, $.items[<the API created in this fixture>].createdDate as ISO-8601 UTC with exactly three fractional-second digits and a 'Z' offset (e.g. 2026-12-12T20:05:14.710Z) — shape asserted, instant not.
  Actual: HTTP 200, $.items[...].createdDate = '2026-12-12T20:05:14.710617Z' — six fractional-second digits. Fixed part of the requirement: the YYYY-MM-DDTHH:MM:SS.mmmZ layout; variable part: the instant, from the emulator's clock/state. Status and body structure otherwise match.

## Steps to Reproduce
Cause 1 of 2:
1. git_clone(), then replay_wire_corpus().
2. Replay fixture apigatewayv2-product-rest-endpoint-page-lifecycle through task#7 — GET /v2/portalproducts/{portalProductId}/productrestendpointpages/{pageId} for a REST endpoint published from a deployed stage — and again at task#9.
3. Inspect the 200 body: expect displayContent (endpoint/body/operationName) with status AVAILABLE and no statusException; observe statusException.message = 'Unable to generate the display content for restApiId <id> stage <stage> endpoint <method> <path>' and no rendered content.

Cause 2 of 2:
1. Replay fixture http-api-created-date-utc-iso8601-millis.
2. task#1 creates an HTTP API (CreateApi).
3. task#3 calls GetApis (GET /v2/apis) and inspects $.items[].createdDate for that API.
4. The timestamp comes back with 6 fractional-second digits ('...T20:05:14.710617Z'); AWS returns 3 ('...T20:05:14.710Z').
