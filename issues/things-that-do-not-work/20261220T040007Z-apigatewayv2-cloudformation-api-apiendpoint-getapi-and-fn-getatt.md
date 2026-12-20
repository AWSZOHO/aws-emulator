Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin
Issue-Key: apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin|run#12|AssertionError|assert not bad, f"{key} {endpoint!r}: {bad}"
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.cloudformation#CloudFormation
Issue-Commit: ef59846ac0efd4b2586d9bbf191792ee08b20353

# apigatewayv2__cloudformation: Api$ApiEndpoint (GetApi and Fn::GetAtt ApiEndpoint) is still the bare listener authority, carrying none of the {api-id}.execute-api.{region} labels

> _Note: this issue was identified against the code base at commit `ef59846ac0efd4b2586d9bbf191792ee08b20353`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApi

## Description
One net-new cause (Cause 1 of 1): the apigatewayv2 Api-view endpoint derivation publishes `ApiEndpoint` as the emulator's bare listener authority, so the published endpoint identifies no API. The same string is served by GetApi and by the CloudFormation AWS::ApiGatewayV2::Api `Fn::GetAtt ApiEndpoint` attribute (the check asserts they are equal and that assertion PASSES, which localizes the fault to the one shared derivation rather than to the CFN attribute mapping).

Cause 1 of 1 — ApiEndpoint carries no api id, no `execute-api` label and no region, in host or path, for a plain HTTP API and a plain WEBSOCKET API alike.

AWS: Smithy apigatewayv2, member doc on Api$ApiEndpoint — "The URI of the API, of the form {api-id}.execute-api.{region}.amazonaws.com. The stage name is typically appended to this URI to form a complete path to a deployed API stage." The requirement is structural: an absolute URI with EMPTY path, query and fragment whose hostname's leading dot-separated labels are, in order, (1) the API's own id — the value returned in `ApiId` and the value CloudFormation returns for `Ref` — (2) the literal label `execute-api`, and (3) the region; the stage and route are appended as path segments by the caller afterwards. GetApi is HTTP GET /v2/apis/{ApiId}, success 200; the recorded status agrees (200) and no error is involved — only the member's value diverges. A WEBSOCKET API's endpoint has the same label structure under the wss scheme. The concrete api id, DNS suffix, host, port and region of any one run are per-run environment values and are NOT the requirement; the label identity and ORDER, and the empty path, are.

Emulator: GetApi answers 200 and publishes the bare listener origin — e.g. `https://127.0.0.1:42519` — for both the HTTP and the WEBSOCKET API created by the stack, and the stack's Fn::GetAtt ApiEndpoint outputs the identical string. Splitting that URI's hostname on '.' yields the dotted-quad octets instead of (<api-id>, 'execute-api', <region>), and the path is empty too, so none of the three labels appears anywhere in the URI. The harness reports: "AssertionError: HttpEndpoint 'https://127.0.0.1:42519': the published endpoint's path '' has no run of whole segments matching ''" — i.e. after finding none of the expected labels in the host it looked for them as whole path segments and found no path either. The host `127.0.0.1` and port `42519` in that message are per-run values.

Why: a client cannot address the API at all. One loopback authority is shared by every API in the account, so the two APIs the same stack creates are indistinguishable by their published endpoints and a request built from ApiEndpoint cannot be routed to a particular API; a client cannot derive the SigV4 signing service (`execute-api`) or the region from the endpoint host, so execute-api requests cannot be signed; and a client that uses ApiEndpoint as a CORS origin (as this check does via UpdateApi CorsConfiguration.AllowOrigins) registers an origin that names no API.

Fix: the single apigatewayv2 Api-view endpoint derivation — the helper feeding the Create/Get/Update/List/Import/Reimport Api response serializers and, through it, the CloudFormation AWS::ApiGatewayV2::Api ApiEndpoint attribute — must emit a URI whose leading host labels are <api-id>, `execute-api`, <region> on a suffix the emulator's execute-api data plane actually answers on, with no path, query or fragment, instead of the listener authority.

Not covered by what is already filed: fixed issues 20261213T184451Z-apigatewayv2-cloudformation-4-causes-a-quick-created-api.md and 20261216T174757Z-apigatewayv2-cloudformation-3-net-new-causes-a-quick.md both claimed this exact cause on this exact check, yet the replay reproduces the identical assertion and the identical bare-authority endpoint, so the derivation is unchanged and the check is reported unowned. Open issue 20261127T014922Z-apigatewayv2-cloudcontrol-cloudformation-apigatewayv2-getapi-publishes-apiendpoint-as-a-path-style.md describes a DIFFERENT form (`https://<host>:<port>/_aws/execute-api/<api-id>`, which at least carries the api id in the path) under another service heading, and open issue 20261125T063702Z-apigateway-createapi-and-reimportapi-publish-apiendpoint-as-a.md is the apigateway (v1) token; neither covers this.

Traces: behavioral check apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin (assertion at line 249 of the check file, `assert not bad, f"{key} {endpoint!r}: {bad}"`).

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 444/496 passed (89.5%). Service heading `### apigatewayv2__cloudformation`: 32/37 (86%), 5 failed — four of the five are marked OWNED by open issues (20261129T063400Z-… and 20261217T015435Z-…) and are excluded; this one is the only unowned failure in the whole report.

[mismatch] apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin
  File "check_apigatewayv2__cloudformation_deploy_http_and_websocket_api_endpoint_outputs_equal_getapi_and_serve_as_a_cors_origin.py", line 249, in run
    assert not bad, f"{key} {endpoint!r}: {bad}"
  AssertionError: HttpEndpoint 'https://127.0.0.1:42519': the published endpoint's path '' has no run of whole segments matching ''

Assertions that PASSED before it localize the fault:
  - the stack reached CREATE_COMPLETE;
  - a paginated GetApis matched by the declared names returned ids equal to the stack's Ref outputs for both the HTTP and the WEBSOCKET API;
  - GetApi(ApiId=<Ref>) answered (ProtocolType, ApiEndpoint) == ("HTTP", the stack's Fn::GetAtt ApiEndpoint output) — so GetApi and CloudFormation serve the SAME endpoint string from one derivation.

Expected (AWS): urlsplit(ApiEndpoint) has an empty path/query/fragment and hostname.split('.')[:3] == (<ApiId>, 'execute-api', <region>) — e.g. host `<api-id>.execute-api.<region>.amazonaws.com`.
Actual (emulator): `https://127.0.0.1:42519` — the bare listener host:port, with the api id, the `execute-api` label and the region absent from both host and path; the WEBSOCKET API's SocketEndpoint is derived the same way.

Status/error: nothing diverges in status or error code — every control-plane call answered 200 as recorded (GetApi 200, GetApis 200, CreateStack/DescribeStacks as recorded). The divergence is confined to the value of Api$ApiEndpoint. The IP `127.0.0.1`, the port `42519` and the generated api ids/stack name are per-run values, not requirements.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral check apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin.

Or by hand:
1. cloudformation.create_stack with a template containing two resources — AWS::ApiGatewayV2::Api {Name: <http-name>, ProtocolType: "HTTP"} and AWS::ApiGatewayV2::Api {Name: <ws-name>, ProtocolType: "WEBSOCKET", RouteSelectionExpression: "$request.body.action"} — with Outputs {"HttpId": {"Ref": "HttpApi"}, "HttpEndpoint": {"Fn::GetAtt": ["HttpApi","ApiEndpoint"]}, "SocketId": {"Ref": "SocketApi"}, "SocketEndpoint": {"Fn::GetAtt": ["SocketApi","ApiEndpoint"]}}; wait for CREATE_COMPLETE.
2. Read the stack outputs, then call apigatewayv2.get_api(ApiId=<HttpId>) and apigatewayv2.get_api(ApiId=<SocketId>). Each ApiEndpoint equals the matching Fn::GetAtt output (this agrees today).
3. Evaluate urllib.parse.urlsplit(endpoint) for each.
   Expected: hostname.split('.')[:3] == (<ApiId>, "execute-api", <region>) and (path, query, fragment) == ("", "", "").
   Actual: the hostname is the emulator's bare listener address (e.g. 127.0.0.1) with its port, the path is empty, and neither the api id nor the literal `execute-api` label nor the region appears anywhere in the URI — the HTTP and the WEBSOCKET API publish the same string.
4. apigatewayv2.update_api(ApiId=<HttpId>, CorsConfiguration={"AllowOrigins": [<HttpEndpoint>]}) then get_api — the stored origin names no API, because the endpoint it came from identifies none.
