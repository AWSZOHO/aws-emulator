Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway__apigatewayv2.rest-custom-domain-routing-rules-header-priority-then-base-path-mapping
Issue-Key: acm__apigateway__apigatewayv2.rest-custom-domain-routing-rules-header-priority-then-base-path-mapping|_rules_live#21|Timeout|seen = (_which_api(ctx, gateway_host, domain, {"x-version": "alpha"}),
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.apigateway#BackplaneControlService com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 1cb2494f9fc8c35785e35722c27bb0d961f31731

# acm__apigateway__apigatewayv2: a REST custom domain in ROUTING_RULE_THEN_BASE_PATH_MAPPING mode still answers no request — the routing-rule data plane hangs and the header-priority/base-path-fallback check reaches no verdict in the 60 s budget

> _Note: this issue was identified against the code base at commit `1cb2494f9fc8c35785e35722c27bb0d961f31731`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRoutingRule

## Description
Cause 1 of 1: after the control plane accepts a REGIONAL REST custom domain with routingMode=ROUTING_RULE_THEN_BASE_PATH_MAPPING, a '(none)' base path mapping and two apigatewayv2 routing rules, no request sent to the published custom-domain host is ever answered, so the whole header-priority / base-path-fallback scenario produces no verdict and is killed at the harness budget.

Why this is not covered by an already-filed issue: the replay report did NOT mark this check ALREADY FILED and did NOT mark it OWNED by any open issue, so no filed issue carries this replay key. Two open issues are in the same area and are named here so the fixer can read them, but neither covers this failure: (a) issues/things-that-do-not-work/20261213T015153Z-acm-apigateway-apigatewayv2-2-net-new-causes-a.md lists this check id, but its key for it is a PublishedUrlRejected at the FIRST dial (regionalDomainName published as an unserved 'd-<id>.execute-api.<region>.localhost'); its cause is the published host, not the data plane behind it. (b) issues/things-that-do-not-work/20261214T185508Z-acm-apigateway-apigatewayv2-a-rest-custom-domain-in.md describes the same scenario hanging with its key at the _rules_live read-until-served wait; this replay's failure does not carry that key (the report would have marked the check OWNED), so the hang has moved to a different point of the same scenario and is being re-reported here rather than assumed closed. (c) 20261212T034528Z-...-the-cfn-declared-apigatewayv2.md is the CloudFormation-declared RoutingRule estate, a different check and service token.

AWS: Smithy (apigatewayv2) CreateRoutingRule — POST /v2/domainnames/{DomainName}/routingrules, success code 201, required members Priority (RoutingRulePriority, @range min 1 max 1000000), Conditions (__listOfRoutingRuleCondition, e.g. MatchHeaders.AnyOf[{Header, ValueGlob}]) and Actions (__listOfRoutingRuleAction, InvokeApi{ApiId, Stage}); modeled errors BadRequestException (400), ConflictException (409), NotFoundException (404), TooManyRequestsException (429). ListRoutingRules — GET /v2/domainnames/{DomainName}/routingrules, 200, returns RoutingRules. apigateway CreateDomainName/GetDomainName carry routingMode and publish regionalDomainName. Beyond the model this is recorded behavior (references the check cites: https://docs.aws.amazon.com/apigateway/latest/developerguide/rest-api-routing-rules.html and https://docs.aws.amazon.com/apigateway/latest/developerguide/rest-api-routing-mode.html): once the rules exist and the domain reports domainNameStatus=AVAILABLE, a GET to the domain is answered 200 by the stage the matching rule names — the LOWEST Priority number wins when two rules match, the header NAME matches case-insensitively, the ValueGlob matches case-sensitively, and a request no rule matches falls through to the base path mapping's API.

Emulator: every control-plane leg is accepted — CreateDomainName echoes routingMode=ROUTING_RULE_THEN_BASE_PATH_MAPPING, CreateBasePathMapping succeeds, both CreateRoutingRule calls return their RoutingRuleId, and GetDomainName reaches domainNameStatus=AVAILABLE — and then not one request to the published regional custom-domain host is answered: the check is killed by the harness with 'Check timed out after 60.0s' and no frame, having graded nothing. The scenario's own read-until-served loops are bounded at 900 s, far past the 60 s harness cap, so a data plane that never completes an answer consumes the entire budget. Hypothesis (the replay reports only the budget kill, so the exact frame is not given): either the routing-rule dispatcher is not wired into the custom-domain front door at all, or the front door accepts the TLS connection and never completes an HTTP response.

Why: routing rules are the supported way to put several REST APIs behind one production domain. A client that builds exactly the AWS configuration gets a control plane reporting success and a data plane that answers nothing — requests hang instead of being answered or refused, so a caller cannot distinguish a misconfiguration from an emulator gap, and no timeout/retry behavior ported from AWS is reproducible. Nothing about priority ordering, header-name case-insensitivity, value-glob case-sensitivity or the base-path fallback can be observed.

Fix: the custom-domain data plane for apigateway domains whose routingMode uses routing rules — the front door serving the published regional custom-domain host must evaluate that domain's routing rules (ascending Priority, case-insensitive header name, case-sensitive ValueGlob), invoke the named ApiId/Stage, fall back to the domain's base path mapping when no rule matches, and in every case complete an HTTP response instead of leaving the connection open. The apigatewayv2 routing-rule store and the apigateway domain record must be joined by the dispatcher, not only by the control-plane handlers.

Blocked assertions of this check (ungraded — re-replay, do not assume they pass): x-version 'beta' (both rules match) -> the Priority 100 API; 'alpha', 'X-VERSION: gamma' and 'Beta' -> the Priority 200 glob '*a' API; 'bet' and no header -> the base path mapping's API; and ListRoutingRules holding exactly the two rules with priorities 100 and 200 pointing at those two ApiIds.

Traces: acm__apigateway__apigatewayv2.rest-custom-domain-routing-rules-header-priority-then-base-path-mapping (mismatch, 'Check timed out after 60.0s').

## Evidence
Check acm__apigateway__apigatewayv2.rest-custom-domain-routing-rules-header-priority-then-base-path-mapping [mismatch]:

  Error: Check timed out after 60.0s

Expected (AWS): with routingMode='ROUTING_RULE_THEN_BASE_PATH_MAPPING', a '(none)' base path mapping to the fallback API, and rules (Priority 100, header x-version glob 'beta*' -> API 'beta'; Priority 200, header x-version glob '*a' -> API 'suffix'), each GET /x sent to the custom domain is answered HTTP 200 with the mock body naming the API the gateway selected: 'beta' -> beta (lowest priority number wins when both rules match), 'alpha' -> suffix, 'X-VERSION: gamma' -> suffix (header name case-insensitive), 'Beta' -> suffix (value glob case-sensitive, so 'beta*' does not match), 'bet' -> fallback, no header -> fallback. ListRoutingRules then returns exactly [(100, <beta api>), (200, <suffix api>)].

Actual (emulator): all control-plane calls before the first dial succeed (CreateRestApi/PutIntegration/CreateDeployment x3, acm ImportCertificate, apigateway CreateDomainName echoing routingMode, CreateBasePathMapping, two apigatewayv2 CreateRoutingRule calls, GetDomainName reaching AVAILABLE). No GET /x to the published regional custom-domain host is ever answered 200; the check produces no verdict and is killed at the 60 s harness budget. No HTTP status, error code or error message is produced at all — the divergence is the absence of any completed response, not its wording.

The same check previously failed in two other ways: with simparity.published.PublishedUrlRejected on a 'd-<id>.execute-api.<region>.localhost' regionalDomainName (open issue 20261213T015153Z, cause 1) and with a timeout keyed at the _rules_live wait (open issue 20261214T185508Z). This replay's failure carries neither of those keys — the report marked the check neither ALREADY FILED nor OWNED — so the hang sits at a different point of the same scenario and the data plane is still not serving. Hosts, ports, generated API ids and certificate ARNs are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout, point the SDKs at it, and replay the check id in trace_ids.
2. Create three REGIONAL REST APIs labelled 'fallback', 'beta' and 'suffix', each with a MOCK GET /x integration returning 200 and the body '{"api": "<label>"}', deployed to stage 'live' (apigateway: CreateRestApi, CreateResource, PutMethod, PutIntegration, PutMethodResponse, PutIntegrationResponse, CreateDeployment).
3. acm:ImportCertificate a self-signed RSA-2048 certificate/key for '<name>.example.com'.
4. apigateway:CreateDomainName(domainName='<name>.example.com', regionalCertificateArn=<that arn>, securityPolicy='TLS_1_2', endpointConfiguration={types:[REGIONAL]}, routingMode='ROUTING_RULE_THEN_BASE_PATH_MAPPING') — the echoed routingMode assertion passes today.
5. apigateway:CreateBasePathMapping(domainName=<domain>, restApiId=<fallback>, stage='live').
6. apigatewayv2:CreateRoutingRule(DomainName=<domain>, Priority=100, Conditions=[{MatchHeaders:{AnyOf:[{Header:'x-version', ValueGlob:'beta*'}]}}], Actions=[{InvokeApi:{ApiId:<beta>, Stage:'live'}}]) and the same with Priority=200, ValueGlob='*a', ApiId=<suffix>.
7. Poll apigateway:GetDomainName until domainNameStatus='AVAILABLE' and take regionalDomainName.
8. Open a TLS connection to that host with SNI and Host set to <domain> and send 'GET /x' with header 'x-version: alpha', then with 'x-version: beta'. EXPECT each to be answered HTTP 200 with the selected API's body. Observed: no response ever completes, and the scenario is killed at the 60 s harness budget with no verdict.
9. With the data plane answering, grade the full matrix in the description ('beta'->beta, 'alpha'/'X-VERSION: gamma'/'Beta'->suffix, 'bet'/no header->fallback) and apigatewayv2:ListRoutingRules holding exactly the Priority 100 and Priority 200 rules.
