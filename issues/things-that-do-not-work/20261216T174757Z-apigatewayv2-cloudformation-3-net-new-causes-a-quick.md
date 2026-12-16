Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-iam-route-refuses-unsigned-then-stack-delete apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-payload-version-reaches-the-lambda-event apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-read-back-then-integration-defaults-restored apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin
Issue-Key: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-iam-route-refuses-unsigned-then-stack-delete|_unsigned_get#37|EgressRefused|with urllib.request.urlopen(url, timeout=20, context=_tls(verify)) as resp:
Issue-Key: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-payload-version-reaches-the-lambda-event|run#45|AssertionError|assert restored == [want_restored], (
Issue-Key: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-read-back-then-integration-defaults-restored|until#46|Timeout|time.sleep(2)
Issue-Key: apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin|run#12|AssertionError|assert not bad, f"{key} {endpoint!r}: {bad}"
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 56249c20612f1e860345a1b72ce0786f67ee295b

# apigatewayv2__cloudformation: 3 net-new causes — a quick-create API publishes the integration Target as its ApiEndpoint, a plain API publishes ApiEndpoint with no {api-id}.execute-api.{region} host labels, and dropping ApiGatewayManagedOverrides.Integration never restores TimeoutInMillis to the HTTP default

> _Note: this issue was identified against the code base at commit `56249c20612f1e860345a1b72ce0786f67ee295b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApi

## Description
Three net-new root causes in the apigatewayv2 surface exercised through CloudFormation (AWS::ApiGatewayV2::Api and AWS::ApiGatewayV2::ApiGatewayManagedOverrides). Causes 1 and 3 are both in the Api view's ApiEndpoint derivation but are distinct derivations (quick-create vs. plain create); cause 2 is in the managed-overrides update path.

Cause 1 of 3 — a quick-created HTTP API (AWS::ApiGatewayV2::Api with the `Target` property) publishes the integration BACKEND URL as its own ApiEndpoint.
AWS: Smithy apigatewayv2, member doc on Api$ApiEndpoint — "The URI of the API, of the form {api-id}.execute-api.{region}.amazonaws.com. The stage name is typically appended to this URI to form a complete path to a deployed API stage." The requirement is structural and independent of `Target`: quick-create sets up an HTTP_PROXY integration whose IntegrationUri is the Target, but the API's OWN ApiEndpoint is still the API id's execute-api host — never the upstream the integration forwards to. GetApi is GET /v2/apis/{ApiId}, 200; no error is involved, only the member's value diverges.
Emulator: for a quick-create API the Api view's ApiEndpoint is the Target value itself. The check reads GetApi's ApiEndpoint, finds it equal to the stack's Fn::GetAtt ApiEndpoint (so both come from one derivation — that assertion PASSES), then builds the stage URL from it and issues an unsigned GET; the harness's egress guard aborts the check because that URL's host is the template's upstream rather than the endpoint under test: "simparity.egress.EgressRefused: egress refused: 'backend.example.com' is not the endpoint under test (127.0.0.1) ... If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on". The upstream hostname in the template is a per-run/test-fixture value; the requirement is that ApiEndpoint never equals IntegrationUri.
Why: every client of a quick-created API takes ApiEndpoint as the base URL to call the API through API Gateway. Against the emulator it is handed the raw upstream instead, so (a) the request bypasses the gateway entirely (no route selection, no authorizer — here the AWS_IAM route override can never refuse anything), and (b) SigV4 signing for execute-api cannot be derived, since the host carries no `execute-api` and no region label.
Fix: the apigatewayv2 quick-create path (CreateApi with Target, and the CloudFormation AWS::ApiGatewayV2::Api handler that uses it) must store the Target only as the managed integration's IntegrationUri and derive ApiEndpoint from the same Api-view endpoint derivation every other API uses.
Traces: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-iam-route-refuses-unsigned-then-stack-delete.

Cause 2 of 3 — dropping the `Integration` block of AWS::ApiGatewayV2::ApiGatewayManagedOverrides in a stack update does not restore the managed integration's DEFAULT TimeoutInMillis.
AWS: Smithy apigatewayv2, member doc on Integration$TimeoutInMillis — "Custom timeout between 50 and 29,000 milliseconds for WebSocket APIs and between 50 and 30,000 milliseconds for HTTP APIs. The default timeout is 29 seconds for WebSocket APIs and 30 seconds for HTTP APIs." An ApiGatewayManagedOverrides resource that no longer declares `Integration` leaves the managed integration with NO override, so each overridden member returns to the managed default: Description becomes absent and TimeoutInMillis becomes the protocol default (30000 for an HTTP API). PayloadFormatVersion is not restored — once raised it stays. GetIntegration/GetIntegrations answer 200 throughout; only the member values diverge.
Emulator: the update completes (UPDATE_COMPLETE) and Description IS cleared to absent, but TimeoutInMillis keeps the value the dropped override had set. Observed: "AssertionError: after dropping IntegrationOverrides the integrations read [{'ApiGatewayManaged': True, 'IntegrationType': 'AWS_PROXY', 'IntegrationUri': 'arn:aws:lambda:...:function:...', 'PayloadFormatVersion': '1.0', 'TimeoutInMillis': 9000, 'Description': None}]" where TimeoutInMillis was expected to read 30000. The second check of this cause polls GetIntegration until TimeoutInMillis returns to 30000 and is therefore killed at its 60 s budget with nothing graded ("Check timed out after 60.0s"); its earlier control-plane assertions — managed stage, route, and the 12000 ms override read-back — are the same ones the first check passes, so the un-restored default is the blocker. The concrete override values (9000/12000 ms) and the function ARN are per-run; the requirement is that a dropped override returns the member to the protocol default.
Why: a stack that removes its IntegrationOverrides silently keeps the old timeout, so the deployed integration diverges from the template that describes it and later drift/read-back never converges; a client polling for the restored default hangs forever.
Fix: the AWS::ApiGatewayV2::ApiGatewayManagedOverrides update handler must, when a sub-block disappears from the template, reset every member that block had overridden to the managed default (TimeoutInMillis -> 30000 for HTTP / 29000 for WEBSOCKET, Description -> unset), not only the members it can null out.
Traces: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-payload-version-reaches-the-lambda-event; apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-read-back-then-integration-defaults-restored.

Cause 3 of 3 — the ApiEndpoint published for a plain AWS::ApiGatewayV2::Api (both Fn::GetAtt ApiEndpoint and GetApi, which agree) carries none of the documented host labels.
AWS: Smithy apigatewayv2, Api$ApiEndpoint (quoted above): an absolute URI whose hostname's leading dot-separated labels are, in order, the API's own id, the literal label `execute-api`, and the region, with no path, query or fragment. GetApi answers 200; only the member's value diverges.
Emulator: the endpoint is the bare listener authority — e.g. `https://127.0.0.1:34511` — so the api id, the `execute-api` label and the region are absent from the host and from the path alike; the harness reports "HttpEndpoint 'https://127.0.0.1:34511': the published endpoint's path '' has no run of whole segments matching ''" after finding none of the expected labels. The host and port of any one run are per-run environment values; the label identity and ORDER are the requirement.
Why: a client cannot address the API at all (one loopback authority is shared by every API, so nothing distinguishes two APIs in the same stack) and cannot derive the SigV4 signing service/region from the endpoint. Fn::GetAtt consumers and anything using ApiEndpoint as a CORS origin inherit the same value.
Fix: the single Api-view endpoint derivation feeding GetApi/CreateApi/UpdateApi/GetApis and the CloudFormation AWS::ApiGatewayV2::Api ApiEndpoint attribute must emit a host whose leading labels are <api-id>.execute-api.<region> on a suffix the emulator's execute-api data plane answers on.
Related but NOT covering: open issue 20261127T014922Z-apigatewayv2-cloudcontrol-cloudformation-apigatewayv2-getapi-publishes-apiendpoint-as-a-path-style.md describes the path-style form `https://<host>:<port>/_aws/execute-api/<api-id>` under the apigatewayv2__cloudcontrol__cloudformation heading and does not own this check; the form observed here carries no api id anywhere at all, and open issue 20261125T063702Z-apigateway-createapi-and-reimportapi-publish-apiendpoint-as-a.md is the apigateway (v1) service token.
Traces: apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 412/446 passed (92.4%). Service heading `### apigatewayv2__cloudformation`: 28/33 (85%), 5 failed — one of the five is OWNED by 20261129T063400Z-apigatewayv2-cloudformation-a-cfn-deployed-websocket-api-still.md and is excluded; the remaining four ground the three causes below.

Cause 1 — [mismatch] apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-iam-route-refuses-unsigned-then-stack-delete
  Error: CapabilityNotOffered: the target serves no address for backend.example.com
    File "egress.py", line 367, in _hook / refuse(host, endpoint_host)
    simparity.egress.EgressRefused: egress refused: 'backend.example.com' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on
  The check declares both APIs with Properties.Target = "https://backend.example.com" (quick create). Assertions that PASSED first localize the fault: stack CREATE_COMPLETE; overrides physical id == Ref == GetAtt Id == the API id; GetApi == (name, "HTTP", stack output GatewayEndpoint) — i.e. GetApi and Fn::GetAtt agree; routes == [("$default","AWS_IAM","signedOnly",True)]; integrations == [("HTTP_PROXY", "https://backend.example.com", "GET", 12000, "<note> integration", True)]; managed $default stage matched. The failure is the FIRST data-plane call, ctx.stage_url(GatewayEndpoint, "$default") + "/probe", whose host is the upstream — so ApiEndpoint == IntegrationUri.
  Expected (AWS): ApiEndpoint host = <api-id>.execute-api.<region>.amazonaws.com; the unsigned GET to the AWS_IAM route answers 403 {"message": "Forbidden"}, and the un-overridden twin answers 500 {"message": "Internal Server Error"} from the unreachable integration.
  Actual (emulator): ApiEndpoint is the Target URL, so the call never reaches the gateway.

Cause 2 — [mismatch] apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-payload-version-reaches-the-lambda-event
    File "check_..._deploy_apigatewayv2_managed_overrides_payload_version_reaches_the_lambda_event.py", line 411, in run / assert restored == [want_restored]
    AssertionError: after dropping IntegrationOverrides the integrations read [{'ApiGatewayManaged': True, 'IntegrationType': 'AWS_PROXY', 'IntegrationUri': 'arn:aws:lambda:us-west-2:000000000000:function:sim2real-xsvc-mopv-fn-ba9e480c1043', 'PayloadFormatVersion': '1.0', 'TimeoutInMillis': 9000, 'Description': None}]
  Expected (AWS): the same record with TimeoutInMillis 30000 (HTTP default) and Description absent; PayloadFormatVersion stays '1.0'.
  Actual (emulator): TimeoutInMillis still 9000 — the value the now-removed override had set. Everything before it passed: the overrides read back (TimeoutInMillis 9000, Description = the override text), the stage served the 1.0 payload envelope and stage variables, and the UpdateStack reached UPDATE_COMPLETE.
  [mismatch] apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-read-back-then-integration-defaults-restored
    Error: Check timed out after 60.0s
  That check is control-plane only; after the IntegrationOverrides-dropping update it calls until(integration_view, lambda v: v == {... 'Description': None, 'TimeoutInMillis': 30000}) on GetIntegration, i.e. it polls for exactly the default cause 2 never restores, so it is killed with nothing graded.

Cause 3 — [mismatch] apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin
    File "check_..._deploy_http_and_websocket_api_endpoint_outputs_equal_getapi_and_serve_as_a_cors_origin.py", line 249, in run / assert not bad
    AssertionError: HttpEndpoint 'https://127.0.0.1:34511': the published endpoint's path '' has no run of whole segments matching ''
  The check first asserted successfully that GetApis ids == the stack Refs and that GetApi's (ProtocolType, ApiEndpoint) == (protocol, the Fn::GetAtt output) — the control-plane values agree; the divergence is confined to the endpoint's shape.
  Expected (AWS): labels (api_id, "execute-api", region) as the leading host labels, empty path/query/fragment.
  Actual (emulator): `https://127.0.0.1:34511` — the bare listener authority, carrying none of the three labels in host or path. The IP and port are per-run values.

Status/error codes: none of the four failures involves a diverging HTTP status or error code — every control-plane call answered 200 as recorded. Causes 1 and 3 are wrong member VALUES (Api$ApiEndpoint); cause 2 is a wrong member value after an update (Integration$TimeoutInMillis).

## Steps to Reproduce
Cause 1:
1. cloudformation.create_stack with a template containing AWS::ApiGatewayV2::Api {Name: <name>, ProtocolType: HTTP, Target: "https://<some-upstream-host>"} and Outputs {"Endpoint": {"Fn::GetAtt": ["Gateway","ApiEndpoint"]}}; wait for CREATE_COMPLETE.
2. apigatewayv2.get_api(ApiId=<Ref>) and compare ApiEndpoint with get_integrations(ApiId=<Ref>)[0].IntegrationUri.
   Expected: ApiEndpoint host == <ApiId>.execute-api.<region>.amazonaws.com, IntegrationUri == the Target — two different values.
   Actual: ApiEndpoint == the Target, so a GET to <ApiEndpoint>/$default/probe leaves the emulator for the upstream host.

Cause 2:
1. Create a stack with a quick-create AWS::ApiGatewayV2::Api (Target, or an AWS_PROXY Lambda integration) plus AWS::ApiGatewayV2::ApiGatewayManagedOverrides whose Properties.Integration = {Description: "<text>", TimeoutInMillis: 12000} (and optionally PayloadFormatVersion: "1.0"); wait for CREATE_COMPLETE.
2. apigatewayv2.get_integrations(ApiId=<Ref>) — Description and TimeoutInMillis read back as declared (this works).
3. cloudformation.update_stack with the same template but with the whole `Integration` block REMOVED from the overrides resource; wait for UPDATE_COMPLETE.
4. apigatewayv2.get_integrations(ApiId=<Ref>) again.
   Expected: Description absent AND TimeoutInMillis == 30000 (the HTTP-API default; 29000 for WEBSOCKET); PayloadFormatVersion unchanged.
   Actual: Description absent but TimeoutInMillis still 12000 (the dropped override's value), forever.

Cause 3:
1. Create a stack with one AWS::ApiGatewayV2::Api {ProtocolType: HTTP} and one {ProtocolType: WEBSOCKET, RouteSelectionExpression: "$request.body.action"}, with Outputs for {"Ref"} and {"Fn::GetAtt": [<api>, "ApiEndpoint"]} of each; wait for CREATE_COMPLETE.
2. For each output endpoint, evaluate urlsplit(endpoint).hostname.split(".")[:3].
   Expected: (<ApiId>, "execute-api", <region>).
   Actual: the emulator's loopback listener authority (e.g. host '127.0.0.1', port 34511) with no api id, no `execute-api` label and no region anywhere in the host or path. apigatewayv2.get_api(ApiId=<Ref>) returns the identical string.
