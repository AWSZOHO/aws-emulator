Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway__apigatewayv2__iam__lambda__route53.rest-and-http-api-custom-domains-route-mapped-paths-to-iam-authorized-routes
Issue-Key: acm__apigateway__apigatewayv2__iam__lambda__route53.rest-and-http-api-custom-domains-route-mapped-paths-to-iam-authorized-routes|_zone_servers#44|AssertionError|assert soa and soa[0] != zone, (
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.apigateway#BackplaneControlService com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 3ae91e7f9591c368cb9830e75272e852e0215773

# acm__apigateway__apigatewayv2__iam__lambda__route53: a REGIONAL custom domain's regionalDomainName is published as an <ip>:<port> authority again, so it is in no DNS zone and cannot be pointed at

> _Note: this issue was identified against the code base at commit `3ae91e7f9591c368cb9830e75272e852e0215773`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomainName

## Description
Cause 1 of 1: apigateway GetDomainName publishes regionalDomainName as an address-and-port literal ('127.0.0.1:38537') instead of a DNS hostname, so the value is in no zone, cannot be looked up, and cannot be used as the CNAME/alias target the model instructs a caller to create.

Why this is not already covered: open issue issues/things-that-do-not-work/20261127T110935Z-acm-apigateway-apigatewayv2-iam-lambda-r-acm-apigateway-apigatewayv2-iam-lambda-route53-a-regional.md describes exactly this form for this very check, but its replay key is a TimeoutError raised inside the bounded poll ('the name servers of <host>'s zone: the run budget ended first'); this replay instead fails fast with an AssertionError out of the zone walk, so the report marked the check neither ALREADY FILED nor OWNED. Open issue 20261208T192241Z-acm-apigateway-apigatewayv2-iam-lambda-r-acm-apigateway-apigatewayv2-iam-lambda-route53-a-regional-416df6.md records the NEXT form the same member took (an unserved 'd-<id>.execute-api.<region>.localhost' name) and so does not describe an <ip>:<port> value. Note also that fixed issue 20261206T102059Z-acm-apigateway-apigatewayv2-iam-lambda-r-acm-apigateway-apigatewayv2-iam-lambda-route53-a-regional-0e7849.md claimed to fix precisely the '<ip>:<port> authority' form for this check and that form is back in this build; the failure is not a refusal of a modelled operation, so it is filed as a fresh finding rather than a REOPENS, but a fixer should treat the <ip>:<port> and '.localhost' variants as one oscillating defect and settle on a served DNS name.

AWS: Smithy (apigateway) DomainName$regionalDomainName — 'The domain name associated with the regional endpoint for this custom domain name. You set up this association by adding a DNS record that points the custom domain name to this regional domain name. The regional domain name is returned by API Gateway when you create a regional endpoint.' (apigatewayv2 DomainNameConfiguration$ApiGatewayDomainName, 'A domain name for the API', is the same kind of value, paired with regionalHostedZoneId / HostedZoneId.) The value is therefore a resolvable DNS HOSTNAME: no address literal, no port, living in a zone whose name servers answer it. AWS's form is 'd-<id>.execute-api.<region>.amazonaws.com' — the 'd-' prefix and the 'execute-api'/<region> labels are the template; the generated id and the region are per-run values. For this emulator the requirement is the same label shape over an authority the emulator's own DNS plane answers and the gateway actually serves.

Emulator: GetDomainName for an AVAILABLE REGIONAL REST custom domain reports regionalDomainName as '127.0.0.1:38537'. Splitting that at the first label yields the non-zone string '0.0.1:38537', and the recursive resolver answers it rcode 3 (NXDOMAIN) with no answer and no SOA to follow, so the zone walk cannot even name a parent zone to ask next: "AssertionError: no name servers found for the zone holding '127.0.0.1:38537': '0.0.1:38537' answered {'resolver': (3, False, [], [])}". The specific address and port are per-environment values; the divergence is that a member the model declares to be a domain name carries an address and a port and is in no zone.

Why: regionalDomainName is the one value AWS hands a caller to wire a custom domain up — a Route 53 alias or CNAME target may be neither an IP address nor carry a port, so the step the model documents is impossible to perform. A client, a CloudFormation/CDK stack or a DNS-driven test that waits for the regional endpoint to become resolvable before using the custom domain waits forever, and the whole REST + HTTP API custom-domain scenario (base-path/API mappings, SigV4-authorized routes behind them, the certificate presented for the custom names) is ungradeable.

Fix: the apigateway CreateDomainName/GetDomainName response composition for regionalDomainName (and apigatewayv2 GetDomainName's DomainNameConfigurations[].ApiGatewayDomainName) together with the emulator's DNS responder — publish a port-free hostname that the emulator's DNS plane answers authoritatively for the regional endpoint and that the gateway serves, carrying the listening port out of band rather than inside the domain-name member.

Blocked assertions of this check (ungraded; re-replay rather than assume they pass): a SigV4-signed GET through the REST '/v1/items' and HTTP API '/v2/items' mappings returning each route's marker over a certificate whose DNS SANs are exactly the two custom names; the same requests unsigned being refused with {"message": "Missing Authentication Token"} (REST) and {"message": "Forbidden"} (HTTP API).

Traces: acm__apigateway__apigatewayv2__iam__lambda__route53.rest-and-http-api-custom-domains-route-mapped-paths-to-iam-authorized-routes (mismatch).

## Evidence
Check acm__apigateway__apigatewayv2__iam__lambda__route53.rest-and-http-api-custom-domains-route-mapped-paths-to-iam-authorized-routes [mismatch]:

  File "check_...rest_and_http_api_custom_domains_route_mapped_paths_to_iam_authorized_routes.py", line 410, in <lambda>
    ctx, lambda: _zone_servers(lam, fn_name, host), lambda s: s is not None,
  File "check_...py", line 388, in _zone_servers
    assert soa and soa[0] != zone, (
  AssertionError: no name servers found for the zone holding '127.0.0.1:38537': '0.0.1:38537' answered {'resolver': (3, False, [], [])}

The rejected value is DomainName.regionalDomainName, read from apigateway.get_domain_name(domainName=<rest custom domain>) once domainNameStatus == 'AVAILABLE'.
Expected (AWS): a port-free, resolvable hostname of the form d-<id>.execute-api.<region>.<authority the emulator serves> (AWS: ...amazonaws.com) whose zone's name servers answer it authoritatively with an A or CNAME record; the same for apigatewayv2 DomainNameConfigurations[0].ApiGatewayDomainName.
Actual (emulator): '127.0.0.1:38537' — an address with a port, in no zone; the recursive NS query for its 'parent' returns rcode 3 with no answer and no SOA, so no zone can be identified and no A query can be formed.

Already matching (do not regress): the ACM certificate reached ISSUED, the REST API/stage, the HTTP API/stage, the IAM role and the DNS relay function, CreateDomainName (REST and v2), CreateBasePathMapping and CreateApiMapping all succeeded, and both domains reached AVAILABLE. The address and port are per-run values; the divergence is the <ip>:<port> authority itself.

## Steps to Reproduce
1. Build and boot the emulator from this checkout, point the SDKs at it, and replay the check id in trace_ids.
2. Establish the DNS baseline public hosted zone and pick <rest-name> and <http-name> under its apex; obtain an ISSUED ACM certificate naming both.
3. apigateway:CreateRestApi + resource '/items' with AWS_IAM authorization + deployment to stage 'live'; apigatewayv2:CreateApi(ProtocolType='HTTP') + route 'GET /items' with AWS_IAM + stage 'live'.
4. apigateway:CreateDomainName(domainName=<rest-name>, regionalCertificateArn=<issued arn>, endpointConfiguration={types:[REGIONAL]}) + CreateBasePathMapping(basePath='v1'); apigatewayv2:CreateDomainName(<http-name>, DomainNameConfigurations=[{CertificateArn:<issued arn>, EndpointType:'REGIONAL', SecurityPolicy:'TLS_1_2'}]) + CreateApiMapping(ApiMappingKey='v2').
5. Poll both until AVAILABLE and read apigateway GetDomainName(...)['regionalDomainName'] and apigatewayv2 GetDomainName(...)['DomainNameConfigurations'][0]['ApiGatewayDomainName'].
6. ASSERT each is a port-free DNS hostname. Observed for the REST domain: '127.0.0.1:38537'.
7. Ask the resolver for the NS set of the zone holding that host (query its parent, then follow the SOA). Observed: rcode 3 with no answer and no SOA — the value is in no zone, so it can be neither resolved nor used as a CNAME/Route 53 alias target as DomainName$regionalDomainName documents.
8. With a resolvable served host, grade the blocked legs: SigV4-signed GET /v1/items and /v2/items through the mappings return each route's marker over a certificate whose DNS SANs are exactly the two custom names, and the unsigned twins are refused with {"message": "Missing Authentication Token"} (REST) and {"message": "Forbidden"} (HTTP API).
