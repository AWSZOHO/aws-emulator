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
Issue-Commit: b54e9a0f315fd6950a45b62f29c1260e65b42187

# apigateway GetProductRestEndpointPage statusException message is emulator-authored prose instead of AWS's wording (REOPENS)

> _Note: this issue was identified against the code base at commit `b54e9a0f315fd6950a45b62f29c1260e65b42187`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProductRestEndpointPage

## Description
Cause 1 of 1: the StatusException.Message a FAILED product REST endpoint page reports is a sentence this crate invents, not the sentence API Gateway words that failure with. REOPENS 20261209T020246Z-apigateway-getproductrestendpointpage-reports-an-internal-unable-to-generate.md, which is in the resolved folder while this step still diverges; the still-open 20261217T132056Z-apigateway-getproductrestendpointpage-404-names-the-portal-product-instead.md is about the 404 NotFoundException wording of an unresolved page and does not carry this step's replay key or this member.

AWS: GetProductRestEndpointPage (GET /v2/portalproducts/{PortalProductId}/productrestendpointpages/{ProductRestEndpointPageId}, modeled 200) reports a page's Status (Smithy: com.amazonaws.apigatewayv2#Status, values AVAILABLE | IN_PROGRESS | FAILED) together with StatusException (Smithy: GetProductRestEndpointPageResponse$StatusException -> com.amazonaws.apigatewayv2#StatusException, members Exception = __stringMin1Max256 jsonName "exception" "The exception" and Message = __stringMin1Max2048 jsonName "message" "The error message"). The model fixes the member and its bound but not the text, so for the text this is recorded behavior only: at this step the recording answers 200 with the page settled on a terminal failure and a statusException whose message is API Gateway's own fixed wording for a restEndpointIdentifier that identifies no REST endpoint to document — the corpus asserts that value as a service-shaped value rather than literally, and the emulator's value is not of that kind. AWS's wording for this class names neither the API, the stage, nor the endpoint within it: the one AWS-recorded sentence this crate itself holds for an unresolvable restEndpointIdentifier is the fixed, variable-free "Invalid restEndpointIdentifier stage or restApiId" (services/service-com-amazonaws-apigatewayv2-apigatewayv2/src/state/rest_endpoint.rs, UNRESOLVED_REST_ENDPOINT_MESSAGE, documented there as having no variable parts because "API Gateway names neither the API nor the stage"). Hypothesis: that same fixed sentence is what the page's statusException.message carries, since API Gateway reports the page's unresolved endpoint reference with the same validation sentence it refuses a write carrying one with.

Emulator: answers 200 with the page FAILED and statusException.message built from a template of its own, 'Unable to generate the display content for restApiId <restApiId> stage <stage> endpoint <method> <path>'. The fixed text of that string is 'Unable to generate the display content for restApiId ', ' stage ', ' endpoint ' and the space between method and path; the variable parts (the REST API id, the stage name, the HTTP method and the resource path) are interpolated from the page's own stored IdentifierParts, i.e. from the request that created the page. Neither the fixed text nor the interpolation of request values appears in API Gateway's answer for this failure class.

Why: a client that reads a portal product's REST endpoint page holds nothing but the page, so statusException.message is the only thing telling it why the page is not serviceable and what to repair. Against this emulator it reads a sentence that exists nowhere in API Gateway, so any client that matches on the message vocabulary (to decide whether the endpoint reference is wrong, whether to retry, or what to surface to an operator) takes the wrong branch, and a client comparing the emulator's answer to a recorded AWS answer sees a field that can never agree.

Fix: the status-exception message this service renders for a page whose display-content generation has no REST endpoint to read — services/service-com-amazonaws-apigatewayv2-apigatewayv2/src/state/rest_endpoint.rs, generation_failure_message / generation_failure, which every reader of a page reaches through ProductRestEndpointPage::reported_status in services/service-com-amazonaws-apigatewayv2-apigatewayv2/src/state/portal_products.rs (so the listed-page summary carries the same text as the Get). Belongs in that state helper, not in the GetProductRestEndpointPage handler, which only projects what the record reports.

Traces: apigatewayv2-product-rest-endpoint-page-lifecycle#task#7 and #task#9 (one cluster, same cause).

## Evidence
Replay of fixture apigatewayv2-product-rest-endpoint-page-lifecycle, step task#7, operation GetProductRestEndpointPage, service apigateway. Expected status 200, actual status 200 — the only diverging key is $.statusException.message: value_mismatch, expected the recording's service-shaped message value, got 'Unable to generate the display content for restApiId mp67t4dbd4 stage sim2real-probe-apigatewayv2-prepstg-0c1247d8 endpoint GET /items'. $.status is NOT reported as diverging, so the recording likewise reports the page on its terminal failure status: the divergence is the message text alone, not the status. The cluster covers apigatewayv2-product-rest-endpoint-page-lifecycle#task#7 and #task#9 (affected_count 2). In the observed string, 'mp67t4dbd4', 'sim2real-probe-apigatewayv2-prepstg-0c1247d8', 'GET' and '/items' are per-run request values and are not part of any requirement; the requirement under test is the fixed text around them, which is the emulator's own. Source of the emulator value: services/service-com-amazonaws-apigatewayv2-apigatewayv2/src/state/rest_endpoint.rs:161-170 (generation_failure_message), reached from generation_failure (line 140) and reported by ProductRestEndpointPage::reported_status / to_wire (services/service-com-amazonaws-apigatewayv2-apigatewayv2/src/state/portal_products.rs:773-781, 837-852). The resolved issue 20261209T020246Z-apigateway-getproductrestendpointpage-reports-an-internal-unable-to-generate.md records the identical expected/actual pair for the same step, so the divergence survived its closure.

## Steps to Reproduce
1. Replay the wire fixture apigatewayv2-product-rest-endpoint-page-lifecycle against the emulator through step task#7 (GetProductRestEndpointPage); the same cause recurs at task#9.
2. Read the 200 response body's statusException object.
3. Expected: statusException.message is API Gateway's own fixed wording for a restEndpointIdentifier that identifies no REST endpoint to document, carrying no values taken from the request (no restApiId, stage, method or path interpolated).
4. Actual: statusException.message = 'Unable to generate the display content for restApiId <restApiId> stage <stage> endpoint <method> <path>' with the page's stored identifier values substituted in.
