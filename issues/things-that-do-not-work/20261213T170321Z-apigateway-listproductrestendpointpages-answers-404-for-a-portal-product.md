Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-product-rest-endpoint-page-errors
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-product-rest-endpoint-page-errors
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|ListProductRestEndpointPages|2xx->4xx|$.items
Issue-Key: apigateway|ListProductRestEndpointPages|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 81514800255c49f0dd15dd55c4f17bb0f6668269

# apigateway ListProductRestEndpointPages answers 404 for a portal product with no endpoint pages instead of 200 with an empty items list

> _Note: this issue was identified against the code base at commit `81514800255c49f0dd15dd55c4f17bb0f6668269`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProductRestEndpointPages

## Description
One net-new ApiGatewayV2 (service token `apigateway`) divergence found in this replay: a ListProductRestEndpointPages request that AWS answers successfully with an empty collection is refused by the emulator as a missing resource.

Cause 1 of 1: ListProductRestEndpointPages returns HTTP 404 where AWS returns HTTP 200 with `items: []` (fixture apigatewayv2-product-rest-endpoint-page-errors, step task#5).

AWS: Smithy (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json) — ListProductRestEndpointPages is `GET /v2/portalproducts/{PortalProductId}/productrestendpointpages` with modeled HTTP code 200. Input: PortalProductId (@httpLabel, required), MaxResults/NextToken/ResourceOwnerAccountId (@httpQuery). Output: Items (jsonName `items`, target __listOfProductRestEndpointPageSummaryNoBody) and NextToken (jsonName `nextToken`). Modeled errors: AccessDeniedException (403), BadRequestException (400), NotFoundException (404), TooManyRequestsException (429). NotFoundException is the error for a portal product that does not exist; it is NOT the answer for an existing portal product that currently has no REST endpoint pages, and it is not the answer for a list that resolves to zero members. A collection operation whose resource resolves is a 200 whose `items` is the empty list — and that is exactly what the recording shows for this step: expected status 200 and expected `$.items` == []. The error wording is not at issue here because AWS does not answer this request with an error at all.

Emulator: answers HTTP 404 for the same request. The response carries no `items` member at all ($.items expected [], got None), i.e. the handler takes the NotFoundException (404) path instead of serializing an empty ProductRestEndpointPage summary list. Earlier steps of the same fixture (task#1..task#4, the deliberate error probes) pass, so the emulator's 404 here is not a mis-shaped error body but a wrong decision on the success path. Hypothesis: the list handler resolves the collection rather than the parent portal product and treats "no pages found" (or an unmatched owner/pagination filter) as "portal product not found", so an empty result is reported as a missing resource.

Why: a client enumerating a portal product's REST endpoint pages is told the portal product does not exist. Every AWS SDK maps a 404/NotFoundException to a terminal exception rather than an empty page, so paginators abort and callers that branch on "resource missing" vs "nothing published yet" delete or re-create state that is in fact present. Code written against AWS, where the empty collection is the normal first-call answer for a freshly created portal product, cannot run against the emulator at all.

Fix: the ListProductRestEndpointPages handler in the apigatewayv2 service crate — its existence check must be on the parent portal product named by the {PortalProductId} path label (404 only when that portal product is absent), and when the portal product resolves it must return the modeled 200 with `items` serialized as an empty JSON array (and `nextToken` omitted) rather than falling through to the not-found branch.

Traces: apigatewayv2-product-rest-endpoint-page-errors#task#5 (replay cluster service=apigateway|ListProductRestEndpointPages|status=200->404|keys=$.items,status; stub_path '', owned_by [] — no open issue carries this replay key).

Related open issues that do NOT cover this cluster: 20261030T153728Z-apigateway-portal-product-page-delete-and-list-responses-diverge.md (Content-Length and epoch lastModified on portal-product page delete/list), 20261212T200957Z-apigateway-response-bodies-diverge-getproductrestendpointpage-never-renders-the.md (GetProductRestEndpointPage statusException) and 20261209T133528Z-apigateway-getproductrestendpointpage-renders-only-the-endpoint-the-method.md — all concern body content of other portal-product operations that answer their modeled status; none concerns ListProductRestEndpointPages answering the wrong status.

## Evidence
Replay cluster: service=apigateway | ListProductRestEndpointPages | status=200->404 | keys=$.items,status; verdict mismatch; stub_path ''; owned_by [] (unowned). affected_count 1: apigatewayv2-product-rest-endpoint-page-errors#task#5.

Expected (recorded AWS behavior): HTTP 200 with body `{"items": []}` — the modeled success code for GET /v2/portalproducts/{PortalProductId}/productrestendpointpages, with Items (jsonName `items`) present and empty and no nextToken.

Actual (emulator): HTTP 404 — the NotFoundException httpError code — and no `items` member in the body ($.items: missing, expected [], got None). Replay detail verbatim: "status: expected 200, got 404\n$.items: missing (expected [], got None)".

Requirement vs per-run values: the requirement is the status (200) and the presence of `items` as an empty array for a portal product that resolves; the portal product id and page ids used by the fixture are per-run generated values and are not part of the requirement.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus().
2. Replay fixture apigatewayv2-product-rest-endpoint-page-errors. Steps task#1..task#4 (the error probes against a portal product / page) pass.
3. At task#5 the fixture calls ListProductRestEndpointPages — GET /v2/portalproducts/{portalProductId}/productrestendpointpages — for a portal product that exists but whose REST endpoint pages have been removed/never created, i.e. a list that resolves to zero members.
4. Observe HTTP 404 with no `items` member. AWS answers HTTP 200 with `{"items": []}`.
