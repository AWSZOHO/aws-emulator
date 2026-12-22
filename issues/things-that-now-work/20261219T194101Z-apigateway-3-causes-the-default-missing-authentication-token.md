Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals apigateway.mock-when-no-templates-rejects-an-unmapped-content-type apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals|run#25|AssertionError|assert unsigned == (403, None, '{"message":"Missing Authentication Token"}\n'), (
Issue-Key: apigateway.mock-when-no-templates-rejects-an-unmapped-content-type|run#20|AssertionError|assert got == (201, "passed-through"), (
Issue-Key: apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected|_refused#14|Timeout|time.sleep(3)
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: cdbd9ca9281abf719ce2c7cff156083b5a742b08

# apigateway: 3 causes — the default MISSING_AUTHENTICATION_TOKEN gateway-response body omits its trailing newline, passthroughBehavior=WHEN_NO_MATCH never passes an unmapped content type through to a MOCK, and the TLS 1.3-only securityPolicy scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `cdbd9ca9281abf719ce2c7cff156083b5a742b08`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutIntegration

## Description
Three independent root causes in the apigateway execute-api data plane, all grounded in failing behavioral checks of this service. None of them is marked ALREADY FILED or OWNED in the replay report; where an open issue is adjacent it is named below.

Cause 1 of 3: the default gateway-response body for a request that matches no resource/method is served without its terminating newline.
AWS: recorded behavior only for the byte-level body (the Smithy model defines the gateway-response surface — PutGatewayResponse responseType targets GatewayResponseType, whose values include MISSING_AUTHENTICATION_TOKEN, and statusCode is constrained ^[1-5]\d\d$ — but not the default body bytes). The recording shows that an unsigned/unmatched request to a REST stage is answered 403 with header x-amzn-ErrorType: MissingAuthenticationTokenException and body '{"message":"Missing Authentication Token"}\n' — the JSON object is fixed text and it is terminated by a single LF. There is no variable part in this message at all; the only request-derived facts are the status and the ErrorType header.
Emulator: the same request is answered 403 with the same ErrorType but body '{"message":"Missing Authentication Token"}' — the trailing LF is absent. Replay output: 'an unsigned call to the AWS_IAM method answered (403, None, '{"message":"Missing Authentication Token"}')' where the check asserted (403, None, '{"message":"Missing Authentication Token"}\n').
Why: a client that compares the gateway-response body byte-for-byte, hashes it, or reads $context.responseLength / Content-Length for it computes a length one byte short of AWS's, and any fixture or contract test pinned to AWS's body fails against the emulator. This is the body AWS serves for every pre-integration refusal class, so the off-by-one newline is visible on the whole default gateway-response family, not just MISSING_AUTHENTICATION_TOKEN.
Fix: the gateway-response serializer in the apigateway crate's execute-api invoke path — the component that renders a default (non-customised) GatewayResponseType body must emit the JSON object followed by a single LF, and the responseLength/Content-Length it reports must count that byte.
Traces: apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals.

Cause 2 of 3: a MOCK integration configured with passthroughBehavior=WHEN_NO_MATCH applies its one declared request template to a request whose Content-Type that template does not map, instead of passing the body through unmapped.
AWS: Smithy: PutIntegration.passthroughBehavior is documented as 'Specifies the pass-through behavior for incoming requests based on the Content-Type header in the request, and the available mapping templates specified as the requestTemplates property on the Integration resource. There are three valid values: WHEN_NO_MATCH, WHEN_NO_TEMPLATES, and NEVER.' The recording shows the contrast directly: with requestTemplates={'application/json': '{"statusCode": 200}'} and passthroughBehavior=WHEN_NO_TEMPLATES, a POST with Content-Type text/plain is refused 415 with body {"message": "Unsupported Media Type"} (that leg passes in the emulator); with the identical integration under WHEN_NO_MATCH, the same text/plain request is passed through unmapped, so the MOCK reads the client's own body '{"statusCode": 201}' as its status selection and the 201 integration response is returned.
Emulator: under WHEN_NO_MATCH the text/plain request is answered 200 with the 200 integration response. Replay output: 'the same request under WHEN_NO_MATCH should reach the mock as passed through: (200, 'json-template')' where (201, 'passed-through') was asserted. The emulator therefore applied the application/json template to a text/plain request — i.e. passthroughBehavior is read as 'always map' and the Content-Type-to-template match is not consulted when choosing between mapping and passing through.
Why: WHEN_NO_MATCH is the behaviour every binary/opaque payload relies on — a caller posting a content type with no template expects its bytes to reach the backend verbatim. Here the body is silently replaced by the JSON template's output, so an integration receives a payload the client never sent and the status/response-template selection that depends on the real body is wrong. Worse, the emulator makes WHEN_NO_MATCH and the default/NEVER behaviour indistinguishable, so a configuration change that AWS honours has no observable effect.
Fix: the integration-request mapping stage of the execute-api invoke path in the apigateway crate — after selecting a request template by Content-Type, a miss must branch on the integration's passthroughBehavior (WHEN_NO_MATCH -> pass the raw body through; WHEN_NO_TEMPLATES -> pass through only when requestTemplates is empty, else 415; NEVER -> 415), rather than falling back to an arbitrary declared template.
Traces: apigateway.mock-when-no-templates-rejects-an-unmapped-content-type.

Cause 3 of 3: a REST API created under a TLS 1.3-only security policy produces no verdict at all — the scenario is consumed by the whole 60 s check budget.
AWS: Smithy: CreateRestApi accepts securityPolicy (target SecurityPolicy, an enum) and endpointAccessMode (EndpointAccessMode), and GetRestApi echoes securityPolicy back; the TLS handshake itself is not in the model, so this is recorded behavior only. The recording shows: a REGIONAL REST API on the default security policy serves a SigV4-signed GET over a TLS 1.2-only client and returns the MOCK integration body; a second API created with securityPolicy=SecurityPolicy_TLS13_1_3_2025_09 reports that value back from GetRestApi, serves the same signed GET over a TLS 1.3-only client, and refuses a TLS 1.2-only client at the TLS layer with an alert (no HTTP answer), after which TLS 1.3 is still served.
Emulator: no verdict is produced — 'Check timed out after 60.0s'. The check's first act after creating both APIs is to poll the default-policy stage for a 200 over TLS 1.2 (its own deadline is 420 s), so the budget is spent before any assertion is reached and neither the securityPolicy echo, the TLS 1.3 service, nor the TLS 1.2 refusal can be compared. Hypothesis (neither the model nor the recording states which leg stalls): either the freshly created REGIONAL stage never answers 200 to a signed GET over a version-pinned TLS client, or the front door does not complete a handshake pinned to a single TLS version, so the poll loop never exits. Both creations succeeded (a rejected securityPolicy/endpointAccessMode would have raised a ClientError rather than timing out), so the stall is in the data plane, not in CreateRestApi.
Why: a client gets no answer at all where AWS answers in seconds, and the entire security-policy contract is unobservable: an API declared TLS 1.3-only cannot be shown to refuse TLS 1.2, so a deployment that relies on the policy for compliance cannot be validated, and a hang is worse than a wrong status because the caller cannot even classify the failure.
Fix: the execute-api front door's TLS termination and the stage-serving path in the apigateway crate — a version-pinned client must complete (or be refused with a TLS alert according to the API's securityPolicy) rather than leaving the connection unanswered, and a newly deployed REGIONAL stage must serve its MOCK integration to a signed request promptly.
Traces: apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected.

## Evidence
Cause 1 — check apigateway.custom-gateway-responses-reshape-policy-and-signature-refusals:
  AssertionError: an unsigned call to the AWS_IAM method answered (403, None, '{"message":"Missing Authentication Token"}')
  Expected (real AWS): (403, None, '{"message":"Missing Authentication Token"}\n')
  Actual (emulator):   (403, None, '{"message":"Missing Authentication Token"}')
  Difference: the single trailing LF. Status 403 and the absent x-amzn-ErrorType on this leg match.

Cause 2 — check apigateway.mock-when-no-templates-rejects-an-unmapped-content-type:
  AssertionError: the same request under WHEN_NO_MATCH should reach the mock as passed through: (200, 'json-template')
  Setup: MOCK integration, requestTemplates={'application/json': '{"statusCode": 200}'}; integration responses 200 (selectionPattern '') -> 'json-template' and 201 (selectionPattern '201') -> 'passed-through'.
  Request: POST /lenient, Content-Type: text/plain, body {"statusCode": 201}
  Expected (real AWS, passthroughBehavior=WHEN_NO_MATCH): (201, 'passed-through') — the body reaches the mock unmapped.
  Actual (emulator): (200, 'json-template') — the application/json template was applied to a text/plain request.
  Control legs that DO pass: the same integration under WHEN_NO_TEMPLATES answers 415 {"message": "Unsupported Media Type"} for text/plain, and 200 'json-template' for application/json.

Cause 3 — check apigateway.rest-api-tls13-security-policy-tls12-handshake-rejected:
  Error: Check timed out after 60.0s
  No assertion was reached, so there is no status/body to compare: the divergence is the absence of any answer.
  Expected (real AWS): TLS1.2-only client against the default-policy stage -> negotiated 'TLSv1.2', 200, body {"served": "tls-policy-probe"}; GetRestApi(strict).securityPolicy == 'SecurityPolicy_TLS13_1_3_2025_09'; TLS1.3-only client against the strict stage -> 'TLSv1.3', 200, same body; TLS1.2-only client against the strict stage -> ssl.SSLError (TLS alert, no HTTP answer); TLS 1.3 still served immediately afterwards.
  Actual: none of the five — the process is killed at the 60 s budget while still polling the first (default-policy, TLS 1.2) leg.

## Steps to Reproduce
Cause 1:
1. CreateRestApi (REGIONAL), add a resource with PutMethod authorizationType=AWS_IAM and a MOCK integration, CreateDeployment + CreateStage.
2. GET the stage URL for a path/method that matches no method, or call the AWS_IAM method with no SigV4 signature.
3. AWS answers 403, x-amzn-ErrorType: MissingAuthenticationTokenException, body '{"message":"Missing Authentication Token"}' terminated by a single LF (42+1 bytes). The emulator answers the same status and header but omits the LF.

Cause 2:
1. CreateRestApi (REGIONAL); create two resources, /strict and /lenient.
2. On each: PutMethod POST authorizationType=NONE; PutIntegration type=MOCK requestTemplates={'application/json':'{"statusCode": 200}'} with passthroughBehavior=WHEN_NO_TEMPLATES on /strict and WHEN_NO_MATCH on /lenient; PutMethodResponse 200 and 201; PutIntegrationResponse 200 (selectionPattern '') -> responseTemplates {'application/json':'json-template'} and 201 (selectionPattern '201') -> {'application/json':'passed-through'}.
3. CreateDeployment + CreateStage 'pt'.
4. POST {stage}/strict with Content-Type: application/json and body {} -> 200 'json-template' (matches).
5. POST {stage}/strict with Content-Type: text/plain and body {"statusCode": 201} -> 415 {"message": "Unsupported Media Type"} (matches).
6. POST {stage}/lenient with Content-Type: text/plain and body {"statusCode": 201} -> AWS: 201 'passed-through'. Emulator: 200 'json-template'.

Cause 3:
1. CreateRestApi name=<n> endpointConfiguration={'types':['REGIONAL']} -> API A (default security policy).
2. CreateRestApi name=<n2> endpointConfiguration={'types':['REGIONAL']} securityPolicy='SecurityPolicy_TLS13_1_3_2025_09' endpointAccessMode='BASIC' -> API B.
3. On each: PutMethod GET on the root resource with authorizationType=AWS_IAM, PutIntegration type=MOCK requestTemplates={'application/json':'{"statusCode": 200}'}, PutMethodResponse 200, PutIntegrationResponse 200 responseTemplates={'application/json':'{"served": "tls-policy-probe"}'}, CreateDeployment stageName='probe'.
4. Issue a SigV4-signed GET of https://<A invoke host>/probe/ from a client whose min and max TLS version are both TLS 1.2 -> AWS: negotiated TLSv1.2, 200, the probe body. The emulator never returns 200 here, so the scenario is killed at its budget.
5. GetRestApi(B) -> AWS echoes securityPolicy='SecurityPolicy_TLS13_1_3_2025_09'.
6. Signed GET of B's stage pinned to TLS 1.3 -> AWS: TLSv1.3, 200. Pinned to TLS 1.2 -> AWS: a TLS alert (ssl.SSLError), no HTTP response; TLS 1.3 is served again right after.
