Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigatewayv2.http-api-multilevel-api-mapping-key-strips-prefix
Issue-Key: acm__apigatewayv2.http-api-multilevel-api-mapping-key-strips-prefix|run#27|AssertionError|assert json.loads(answer[1]) == {
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: ff553a102679b1a2c8102e2bf25688550f9c74c1

# acm__apigatewayv2: a mapped request through a REGIONAL custom domain is served with the API-mapping key left in the payload-2.0 event, and requestContext.domainName reports the execute-api host instead of the custom domain (2 causes)

> _Note: this issue was identified against the code base at commit `ff553a102679b1a2c8102e2bf25688550f9c74c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApiMapping

## Description
A REGIONAL custom domain with a multi-segment API mapping key now DOES serve a mapped request (this is new: the open issue 20261212T035710Z-acm-apigatewayv2-a-regional-custom-domain-s-mapped.md records the same check only ever timing out with no answer, and 20261209T133912Z-acm-apigatewayv2-the-custom-domain-s-published-apigatewaydomainname.md records the earlier published-address refusal; the suite did NOT mark this failure OWNED by either, because the observable has changed from 'no answer' to 'answered 200 with the wrong event'). Route selection itself is now correct — the request matched routeKey 'GET /items/{id}' and bound pathParameters {"id":"7"} — but the payload-2.0 event the emulator hands the integration does not reflect the custom-domain/mapping rewrite. Two distinct fields diverge.

Cause 1 of 2: the API mapping key is not stripped from the request path in the payload-2.0 event. Failing check id for this cause: acm__apigatewayv2.http-api-multilevel-api-mapping-key-strips-prefix.
AWS: Smithy (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json): CreateApiMapping POST /v2/domainnames/{DomainName}/apimappings -> 201, input ApiMappingKey (jsonName apiMappingKey, target SelectionKey) + ApiId + Stage; errors BadRequestException(400)/ConflictException(409)/NotFoundException(404)/TooManyRequestsException(429). The data-plane rule is recorded behavior only (docs.aws.amazon.com/apigateway/latest/developerguide/http-api-mappings.html): API Gateway resolves (Host, leading path segments) through the domain's API mappings to ApiId+Stage and strips the WHOLE mapping key — including a multi-segment one — from the path before route selection and before building the event, so for mapping key <key> and route 'GET /items/{id}' a GET /<key>/items/<id> answers 200 with event.rawPath and event.requestContext.http.path both equal to the path with the '/<key>' prefix removed ('/items/<id>'), routeKey the matched route and pathParameters bound from it. The key, the path segments and the id are request values filling that template; the requirement is that the mapped prefix never appears in rawPath or requestContext.http.path.
Emulator: the request is answered 200, but the event echoes rawPath '/orders/v1/items/7' and requestContext.http.path '/orders/v1/items/7' — i.e. the full client path with the mapping key still present — while routeKey and pathParameters are already computed from the stripped path. So the router strips the key for matching but the event builder does not.
Why: a client ported from AWS reads rawPath / requestContext.http.path to do its own sub-routing, path-based authorization, link generation or logging. Against this emulator every such value carries an extra '/<mapping key>' prefix, so sub-routers fall through to their 404 branch, generated self-links point at a doubled prefix, and request logs cannot be compared with AWS's.
Fix: the apigatewayv2 HTTP-API data-plane request-resolution path — the custom-domain mapping resolution step must rewrite the request path it hands downstream (not only the path it matches routes against), so the payload-2.0 event builder emits rawPath and requestContext.http.path from the key-stripped path. The payload-1.0 twin has the opposite requirement (event 'path' keeps the key, 'resource' is the matched route), so the stripped and unstripped paths must both be carried through resolution rather than one overwriting the other.
Traces: acm__apigatewayv2.http-api-multilevel-api-mapping-key-strips-prefix.

Cause 2 of 2: requestContext.domainName is the API's own execute-api host instead of the custom domain the request was addressed to. Failing check id for this cause: acm__apigatewayv2.http-api-multilevel-api-mapping-key-strips-prefix.
AWS: recorded behavior only (docs.aws.amazon.com/apigateway/latest/developerguide/http-api-develop-integrations-lambda.html, http-api-mappings.html): for a request that arrives through a custom domain name, the payload-2.0 event's requestContext.domainName is the custom domain the client used (the Host/SNI value, i.e. the DomainName passed to CreateDomainName/CreateApiMapping), and requestContext.domainPrefix is its first label; only a request to the API's own endpoint reports the execute-api host (the check's twin leg asserts exactly that for the API's own ApiEndpoint).
Emulator: for the custom-domain request the event reports domainName '<api-id>.execute-api.<region>.amazonaws.com' — the API's own execute-api host — rather than the custom domain name used by the client. The specific host string and api id are per-run values; the divergence is that the field reports the API's endpoint rather than the custom domain the request was addressed to.
Why: multi-tenant and white-label backends key off requestContext.domainName to select a tenant, build absolute URLs/redirects and emit OAuth/cookie domains. Against this emulator every request through any custom domain reports the same execute-api host, so tenants collapse into one and redirects/cookies are issued for a host the client never used.
Fix: the apigatewayv2 HTTP-API data-plane event builder (requestContext population) in the custom-domain resolution path — it must carry the resolved custom domain name (and its first label as domainPrefix) into the event instead of defaulting to the API's execute-api host.
Traces: acm__apigatewayv2.http-api-multilevel-api-mapping-key-strips-prefix.

## Evidence
Check acm__apigatewayv2.http-api-multilevel-api-mapping-key-strips-prefix (verdict: mismatch).

Setup: HTTP API with route 'GET /items/{id}' -> AWS_PROXY Lambda, PayloadFormatVersion 2.0, $default stage (AutoDeploy); ACM ImportCertificate of a self-signed leaf for <domain>; CreateDomainName(<domain>, REGIONAL, TLS_1_2); CreateApiMapping(DomainName=<domain>, ApiId=<api>, Stage='$default', ApiMappingKey='orders/v1'); GetDomainName polled to DomainNameStatus=AVAILABLE; one GET https://<ApiGatewayDomainName>/orders/v1/items/7 with SNI and Host = <domain>.

Expected (AWS) — 200 with body:
{"rawPath": "/items/7", "routeKey": "GET /items/{id}", "httpPath": "/items/7", "domainName": "<custom domain>", "pathParameters": {"id": "7"}}

Actual (emulator) — 200 with body:
{"rawPath": "/orders/v1/items/7", "routeKey": "GET /items/{id}", "httpPath": "/orders/v1/items/7", "domainName": "mp67t4dbd4.execute-api.us-west-2.amazonaws.com", "pathParameters": {"id": "7"}}

AssertionError: the mapped request must reach the route with the key stripped, got '{"rawPath": "/orders/v1/items/7", "routeKey": "GET /items/{id}", "httpPath": "/orders/v1/items/7", "domainName": "mp67t4dbd4.execute-api.us-west-2.amazonaws.com", "pathParameters": {"id": "7"}}'

Cause 1 is the rawPath/httpPath fields: fixed requirement = the mapping key prefix is absent; the variable parts ('orders/v1', '/items/7', the id 7) come from the request. Cause 2 is the domainName field: fixed requirement = it is the Host/SNI custom domain from the request; 'mp67t4dbd4.execute-api.us-west-2.amazonaws.com' and the generated <domain> label are per-run values and are not themselves the requirement. routeKey and pathParameters already match AWS, so route selection is not implicated.

The check's later legs (403 {"message":"Forbidden"} for an unmapped path, 404 {"message":"Not Found"} for a route miss or an extended key segment, and the API's own-endpoint twin) were never reached because this assertion failed first, so they are not asserted here.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite() and read the failure under '### acm__apigatewayv2'.
2. lambda: create an echo function that returns event.rawPath, event.routeKey, event.requestContext.http.path, event.requestContext.domainName and event.pathParameters as JSON.
3. apigatewayv2: CreateApi(ProtocolType='HTTP'); CreateIntegration(IntegrationType='AWS_PROXY', IntegrationUri=<fn arn>, PayloadFormatVersion='2.0'); CreateRoute(RouteKey='GET /items/{id}', Target=integrations/<id>); CreateStage(StageName='$default', AutoDeploy=true); lambda AddPermission for apigateway.amazonaws.com.
4. acm: ImportCertificate a self-signed leaf for <domain>.
5. apigatewayv2: CreateDomainName(DomainName=<domain>, DomainNameConfigurations=[{CertificateArn:<arn>, EndpointType:'REGIONAL', SecurityPolicy:'TLS_1_2'}]) then CreateApiMapping(DomainName=<domain>, ApiId=<api>, Stage='$default', ApiMappingKey='orders/v1').
6. Poll GetDomainName until DomainNameConfigurations[0].DomainNameStatus=='AVAILABLE' and read ApiGatewayDomainName.
7. Open a TLS connection to that published host with server_hostname=<domain> and send 'GET /orders/v1/items/7 HTTP/1.1' with Host: <domain>.
8. Observe the 200 body: rawPath and requestContext.http.path still carry the '/orders/v1' mapping-key prefix (Cause 1) and requestContext.domainName is '<api-id>.execute-api.<region>.amazonaws.com' rather than <domain> (Cause 2).
9. Re-replay acm__apigatewayv2.http-api-multilevel-api-mapping-key-strips-prefix.
