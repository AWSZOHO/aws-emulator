Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.deploy-api-mapping-cfn-behaves
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.deploy-api-mapping-cfn-behaves|_invoke#21|PublishedUrlRejected|raw_sock = socket.create_connection(ctx.endpoint_host(gw_host, 443), timeout=10)
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 93bd08d24361267240476dd158af51b9a5040506

# apigatewayv2: a CloudFormation-deployed AWS::ApiGatewayV2::ApiMapping cannot be exercised — the domain's published ApiGatewayDomainName has no address the emulator serves

> _Note: this issue was identified against the code base at commit `93bd08d24361267240476dd158af51b9a5040506`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomainName

## Description
Cause 1 of 1: after a CloudFormation stack creates an AWS::ApiGatewayV2::DomainName, an AWS::ApiGatewayV2::Api (quick-create HTTP_PROXY target, RouteKey 'ANY /') and an AWS::ApiGatewayV2::ApiMapping, the mapping reads back correctly through GetApiMapping and the domain reaches DomainNameStatus AVAILABLE, but the ApiGatewayDomainName the domain publishes is not one of the emulator's own serving hosts, so the emulator refuses to resolve it to a host:port and the mapping's actual routing effect can never be observed. Open issues describing the same publication seam for OTHER checks — 20261209T020246Z-apigatewayv2-getdomainname-publishes-apigatewaydomainname-as-an-unserved-localhost.md, 20261115T205932Z-apigatewayv2-a-custom-domain-s-apigatewaydomainname-is-announced.md and 20261208T202905Z-acm-apigateway-apigatewayv2-cloudformati-...-getdomainname-publishes-apigatewaydomainname-as.md — do NOT carry this check's replay key; this CFN-deployed ApiMapping check is a further consumer of it and is covered by none of them.
AWS: Smithy (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json): GetDomainName GET /v2/domainnames/{DomainName} -> 200 returns DomainNameConfigurations whose ApiGatewayDomainName (jsonName apiGatewayDomainName) is the regional host a customer CNAMEs the custom domain at; CreateApiMapping POST /v2/domainnames/{DomainName}/apimappings -> 201 with apiId/stage/apiMappingKey, and GetApiMapping reports apiId/stage back. The data plane is recorded behavior only (docs.aws.amazon.com/apigateway/latest/developerguide/http-api-mappings.html): the published host answers TLS for the custom name, and a request whose SNI and Host header name the CUSTOM DOMAIN (not the literal regional host) is resolved through that domain's API mappings to the mapped stage — so GET / over TLS to <ApiGatewayDomainName> with Host: <domain> reaches the $default stage's HTTP_PROXY target and answers 200 with the upstream's body. On AWS the published name has the shape d-<id>.execute-api.<region>.amazonaws.com; the id label, address and port are per-environment, so the requirement is only that the published name be a host the emulator answers on.
Emulator: CloudFormation reports CREATE_COMPLETE, the stack outputs ApiId/ApiEndpoint/ApiMappingId, GetApiMapping returns the right ApiId and Stage '$default', and GetDomainName reaches DomainNameStatus AVAILABLE — but asking the emulator for the published host's address is refused: 'simparity.published.PublishedUrlRejected: endpoint_host was given d-<id>.execute-api.<region>.localhost:443 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address' (this run: d-22ftwv00cl.execute-api.us-west-2.localhost:443; the id label and the .localhost suffix are per-run/per-environment values). No socket is opened, so the emulator yields no HTTP status, no error code and no body through the custom domain.
Why: the ApiMapping resource is only meaningful at the domain's own endpoint — the API's default execute-api endpoint would answer identically even if the mapping routed nowhere. A client ported from AWS therefore cannot verify that a CFN-deployed ApiMapping actually routes, and cannot reach the mapped stage at all, while CloudFormation and the control plane both report success.
Fix: the apigatewayv2 CreateDomainName/UpdateDomainName/GetDomainName handlers' publication of DomainNameConfigurations[].ApiGatewayDomainName plus the per-resource listener registration that must make the announced name one of the emulator's own hosts; then the custom-domain front door that keys on (SNI/Host, leading path segments) and dispatches through the domain's API mappings to the mapped stage's integration.
Traces: apigatewayv2.deploy-api-mapping-cfn-behaves (mismatch).

## Evidence
Expected (AWS): a stack containing AWS::ApiGatewayV2::DomainName (REGIONAL, TLS_1_2, imported self-signed cert), AWS::ApiGatewayV2::Api (ProtocolType HTTP, Target=<upstream URL>, RouteKey 'ANY /') and AWS::ApiGatewayV2::ApiMapping (Stage '$default') reaches CREATE_COMPLETE; GetApiMapping(ApiMappingId, DomainName) returns ApiId == the stack's ApiId and Stage == '$default'; GetDomainName polls to DomainNameStatus 'AVAILABLE'; and connecting to <ApiGatewayDomainName>:443, with TLS SNI and the Host header both set to <domain>, GET / answers 200 with the upstream MOCK stage's body (the run-unique token).
Actual (emulator): the connection is never attempted —
  File "context.py", line 772, in endpoint_host
    self._published_target(f"{published_host}:{port}", "endpoint_host")
  File "context.py", line 724, in _published_target
    raise PublishedUrlRejected(...)
  simparity.published.PublishedUrlRejected: endpoint_host was given d-22ftwv00cl.execute-api.us-west-2.localhost:443 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address
Verdict: mismatch. 'd-22ftwv00cl', the '.localhost' suffix and the run-unique upstream token are per-run environment values; the divergence is that the ApiGatewayDomainName published for an AVAILABLE REGIONAL custom domain is not a host the emulator serves, so a CFN-deployed ApiMapping's routing effect is unobservable.

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the behavioral suite (service heading: apigatewayv2).
2. acm: ImportCertificate a self-signed leaf for <domain> = <unique>.example.com.
3. apigateway: create a REST API with a MOCK integration on GET / that returns a run-unique token, deploy it to stage 'backend', and use its invoke URL as the upstream.
4. cloudformation: CreateStack with AWS::ApiGatewayV2::DomainName (DomainNameConfigurations: EndpointType REGIONAL, CertificateArn=<arn>, SecurityPolicy TLS_1_2), AWS::ApiGatewayV2::Api (ProtocolType HTTP, Target=<upstream>, RouteKey 'ANY /') and AWS::ApiGatewayV2::ApiMapping (DomainName=<domain>, ApiId=!Ref Api, Stage '$default'); wait for stack_create_complete and read outputs ApiId, ApiEndpoint, ApiMappingId.
5. apigatewayv2: GetApiMapping(ApiMappingId=<output>, DomainName=<domain>) — ApiId and Stage read back correctly.
6. Poll GetDomainName until DomainNameConfigurations[0].DomainNameStatus == 'AVAILABLE' and read ApiGatewayDomainName — observe a portless d-<id>.execute-api.<region>.localhost name.
7. Ask the emulator for host:port for that name (ctx.endpoint_host(<host>, 443)); observe PublishedUrlRejected. On AWS that address accepts a TLS connection for <domain>.
8. Once the published name is a host the emulator serves, verify GET / over TLS with SNI and Host set to <domain> answers 200 with the upstream token, proving the ApiMapping routes to the $default stage.
9. Re-replay apigatewayv2.deploy-api-mapping-cfn-behaves.
