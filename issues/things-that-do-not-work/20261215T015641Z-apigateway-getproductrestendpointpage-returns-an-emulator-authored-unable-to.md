Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-product-rest-endpoint-page-lifecycle
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-product-rest-endpoint-page-lifecycle
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|GetProductRestEndpointPage|2xx->2xx|$.statusException.message
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: af219b406ae2e88f72a33d90f111e0cc4c0489f2

# apigateway GetProductRestEndpointPage returns an emulator-authored 'Unable to generate the display content' statusException instead of the rendered page

> _Note: this issue was identified against the code base at commit `af219b406ae2e88f72a33d90f111e0cc4c0489f2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProductRestEndpointPage

## Description
One net-new apigateway divergence in this replay (1 cause). NOTE: this is a REGRESSION — the resolved issue 20261209T020246Z-apigateway-getproductrestendpointpage-reports-an-internal-unable-to-generate.md (status: fixed) describes the same cluster, and the replay reports it unowned (owned_by []) and still diverging, so the fix did not land or did not hold. A resolved issue does not cover a live failure, hence this re-file.

Cause 1 of 1: GetProductRestEndpointPage reports its own internal rendering failure in statusException.message instead of returning the rendered endpoint page (fixture apigatewayv2-product-rest-endpoint-page-lifecycle, step task#7; same cluster also at task#9).

AWS: Smithy (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json) — GetProductRestEndpointPage is GET /v2/portalproducts/{PortalProductId}/productrestendpointpages/{ProductRestEndpointPageId} with modeled HTTP code 200. Its output carries DisplayContent (jsonName displayContent, EndpointDisplayContentResponse), RawDisplayContent (jsonName rawDisplayContent), Status (jsonName status, enum Status = AVAILABLE | IN_PROGRESS | FAILED), and StatusException (jsonName statusException) whose members are Exception (jsonName exception, __stringMin1Max256, doc 'The exception') and Message (jsonName message, __stringMin1Max2048, doc 'The error message'). Modeled errors: AccessDeniedException 403, BadRequestException 400, NotFoundException 404, TooManyRequestsException 429. statusException is the field AWS uses to describe a SERVICE-SIDE page-generation failure; for a page that generated normally the service returns the rendered content with status AVAILABLE and no emulator-authored failure sentence. The model does not fix the text of that message: recorded behavior only — the recording asserts this member as a service-shaped value, and the emulator's value is not of that kind.

Emulator: answers the modeled 200, but populates $.statusException.message with its own internal failure sentence. Its fixed text is 'Unable to generate the display content for restApiId <restApiId> stage <stageName> endpoint <httpMethod> <resourcePath>'; the variable parts (restApiId, stage name, HTTP method, resource path) are taken from the request and from the emulator's state. In the recorded run those values were restApiId mp67t4dbd4, stage sim2real-probe-apigatewayv2-prepstg-0c1247d8, endpoint 'GET /items' — per-run request/state values that fill the template and are NOT part of the requirement. The requirement is that no such emulator-authored sentence appears at all: a page that resolves is returned with its display content, not with a generation-failure report. Hypothesis: the portal-product REST endpoint-page renderer is still not implemented, so the handler short-circuits into the statusException branch instead of producing displayContent.

Why: a client reading a portal product's REST endpoint page is told the page failed, with wording that exists nowhere in API Gateway. It never receives the display content AWS returns, and any client that branches on the status/statusException vocabulary (retry on IN_PROGRESS, surface on FAILED, render on AVAILABLE) takes the error path for a page AWS serves successfully.

Fix: the GetProductRestEndpointPage handler in the apigatewayv2 service crate and the portal-product display-content generation it depends on — it must render displayContent (and rawDisplayContent when requested), report status AVAILABLE, and omit statusException entirely once content is produced, rather than emitting its own 'Unable to generate the display content ...' sentence in a field reserved for service-side generation errors.

Traces: apigatewayv2-product-rest-endpoint-page-lifecycle#task#7 (cluster representative) and apigatewayv2-product-rest-endpoint-page-lifecycle#task#9 (same cluster, same cause).

## Evidence
Replay cluster: service=apigateway | GetProductRestEndpointPage | status=200->200 | keys=$.statusException.message; verdict mismatch; stub_path ''; owned_by [] (unowned — no OPEN issue carries this replay key). affected_count 2: apigatewayv2-product-rest-endpoint-page-lifecycle#task#7 and #task#9.

Expected (recorded AWS behavior): HTTP 200 with the rendered endpoint page; $.statusException.message carries a service-shaped value ('<shaped-not-asserted>'), i.e. not an emulator-authored rendering-failure sentence.

Actual (emulator): HTTP 200 with $.statusException.message = 'Unable to generate the display content for restApiId mp67t4dbd4 stage sim2real-probe-apigatewayv2-prepstg-0c1247d8 endpoint GET /items'. Replay detail verbatim: "$.statusException.message: value_mismatch (expected '<shaped-not-asserted>', got 'Unable to generate the display content for restApiId mp67t4dbd4 stage sim2real-probe-apigatewayv2-prepstg-0c1247d8 endpoint GET /items')".

Fixed text vs per-run values: 'Unable to generate the display content for restApiId ... stage ... endpoint ...' is the emulator's own fixed template; mp67t4dbd4, sim2real-probe-apigatewayv2-prepstg-0c1247d8 and 'GET /items' are request/state values from this run and are not part of any requirement. The status code (200) is correct; the divergence is entirely in the body field.

Regression evidence: identical replay key to the resolved issue 20261209T020246Z-apigateway-getproductrestendpointpage-reports-an-internal-unable-to-generate.md (Issue-Key: apigateway|GetProductRestEndpointPage|2xx->2xx|$.statusException.message), which is listed as fixed yet the step still diverges with the same message template.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus().
2. Replay fixture apigatewayv2-product-rest-endpoint-page-lifecycle. Steps task#1..task#6 (create API/stage/portal product/endpoint page) pass.
3. At task#7 the fixture calls GetProductRestEndpointPage — GET /v2/portalproducts/{portalProductId}/productrestendpointpages/{productRestEndpointPageId} — for a page that exists on a live stage; it is called again at task#9.
4. Inspect the 200 body: expect the rendered displayContent (and rawDisplayContent when includeRawDisplayContent is set), status AVAILABLE, and no statusException.
5. Observe instead statusException.message = 'Unable to generate the display content for restApiId <restApiId> stage <stageName> endpoint <method> <path>'.
