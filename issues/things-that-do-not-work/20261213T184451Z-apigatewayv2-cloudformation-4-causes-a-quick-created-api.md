Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-iam-route-refuses-unsigned-then-stack-delete apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-payload-version-reaches-the-lambda-event apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-read-back-then-integration-defaults-restored apigatewayv2__cloudformation.deploy-cors-origin-from-an-api-attribute-the-apigatewayv2-api-does-not-declare-rejected
Issue-Key: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-iam-route-refuses-unsigned-then-stack-delete|_unsigned_get#37|EgressRefused|with urllib.request.urlopen(url, timeout=20, context=_tls(verify)) as resp:
Issue-Key: apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin|run#12|AssertionError|assert not bad, f"{key} {endpoint!r}: {bad}"
Issue-Key: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-payload-version-reaches-the-lambda-event|until#43|Timeout|result = fn()
Issue-Key: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-read-back-then-integration-defaults-restored|until#46|Timeout|time.sleep(2)
Issue-Key: apigatewayv2__cloudformation.deploy-cors-origin-from-an-api-attribute-the-apigatewayv2-api-does-not-declare-rejected|run#21|AssertionError|assert backend_rows == [("BackendApi", "CREATE_FAILED"), ("BackendApi", "DELETE_COMPLETE")], (
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 5f5b88748cc2de2378ec2f69dc8f95f87089086e

# apigatewayv2__cloudformation: 4 causes — a quick-created API's ApiEndpoint resolves to its integration target host, ApiEndpoint carries none of the {api-id}.execute-api.{region} labels, managed-override stacks never settle, and rollback emits no DELETE_COMPLETE for a CREATE_FAILED resource

> _Note: this issue was identified against the code base at commit `5f5b88748cc2de2378ec2f69dc8f95f87089086e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApi (and Fn::GetAtt ApiEndpoint of AWS::ApiGatewayV2::Api)

## Description
REOPENS 20261209T124555Z-apigatewayv2-cloudformation-path-style-apiendpoint-unreachable-http-integration.md: its fix left the call refused. The managed-overrides IAM-route scenario it claimed (its Cause 2) still ends in an egress refusal of `backend.example.com`, and its Causes 1 and 3 still fail (differently shaped for the endpoint one). Four root causes survive in this surface; Cause 4 is net-new (that issue's Cause 5 — the control stack rolling back — is fixed, and the failure has moved to a later assertion in the same check).

Cause 1 of 4 — the ApiEndpoint published for a quick-created HTTP API (AWS::ApiGatewayV2::Api with `Target`) is not an address of the emulator: dereferencing it is refused.
AWS: Smithy apigatewayv2, member doc Api$ApiEndpoint — "The URI of the API, of the form {api-id}.execute-api.{region}.amazonaws.com. The stage name is typically appended to this URI to form a complete path to a deployed API stage." A quick-create `Target` sets the HTTP_PROXY integration's IntegrationUri; it has no effect on ApiEndpoint, which stays the API's own execute-api URI. GetApi is 200 and the stack's Fn::GetAtt ApiEndpoint output equals it.
Emulator: the only URL this check dereferences is built from the stack's `GatewayEndpoint` output (Fn::GetAtt ApiEndpoint) via ctx.stage_url(...)+"/probe", and the egress hook in the check process refuses it with `CapabilityNotOffered: the target serves no address for backend.example.com` / `simparity.egress.EgressRefused: egress refused: 'backend.example.com' is not the endpoint under test (127.0.0.1)`. Hypothesis: the published ApiEndpoint for a quick-created API is the integration target URL (the template's `Target`) rather than the API's own endpoint — that is the only place `backend.example.com` exists in the scenario, and it is the host the check was sent to. Either way the emulator announces an address other than the endpoint it is reached on.
Why: every data-plane call a client makes against the published endpoint leaves the emulator (or fails to resolve), so the AWS_IAM route override cannot be exercised: the 403 {"message":"Forbidden"} for an unsigned caller and the twin API's 500 {"message":"Internal Server Error"} are both unobservable.
Fix: the apigatewayv2 ApiEndpoint derivation used by the Api view serializer and by the CloudFormation AWS::ApiGatewayV2::Api `ApiEndpoint` attribute — it must publish the API's own endpoint on a host the emulator answers on, never the quick-create `Target`/IntegrationUri.
Traces: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-iam-route-refuses-unsigned-then-stack-delete.

Cause 2 of 4 — the published ApiEndpoint is a bare loopback authority that identifies no API: it carries neither the api id, nor the literal `execute-api`, nor the region, in its host labels or in its path.
AWS: same Smithy member doc as above — the api id, `execute-api` and the region are the leading dot-separated labels of the HOST and the URI has no path, query or fragment; the WebSocket twin's ApiEndpoint has the same structure (wss scheme). The stack's Fn::GetAtt ApiEndpoint output equals GetApi's value (that assertion passes here).
Emulator: publishes `https://127.0.0.1:<port>` — an authority with no identifying labels and an empty path, so neither the api id nor `execute-api` nor the region appears anywhere in the URI. The check's published-URL comparison reports: "HttpEndpoint 'https://127.0.0.1:34915': the published endpoint's path '' has no run of whole segments matching ''". (In the previously filed shape the id did at least appear as a `/_aws/execute-api/<api-id>` path prefix; it is now absent entirely.) The host, the port and the api id in any one run are per-run values — the requirement is that the three labels be present and ordered.
Why: a client derives from ApiEndpoint its SigV4 signing service and region, the Host header, a CORS origin and a certificate name. With a bare IP authority there is no `execute-api` label and no region to derive, two different APIs are indistinguishable from their endpoints, and the value accepted as a CORS origin names no API.
Fix: the same single ApiEndpoint derivation as Cause 1 (the Api-view serializer feeding Get/Create/Update/List/Import and the CFN attribute) — put the api id, `execute-api` and the region in the published host's leading labels on a suffix the emulator's execute-api data plane answers on.
Related but NOT covering: open issue 20261127T014922Z-apigatewayv2-cloudcontrol-cloudformation-apigatewayv2-getapi-publishes-apiendpoint-as-a-path-style.md reports the path-style form under the apigatewayv2__cloudcontrol__cloudformation heading; the replay reports this check as unowned.
Traces: apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin (assertion at line 249 of the check).

Cause 3 of 4 — a stack containing AWS::ApiGatewayV2::ApiGatewayManagedOverrides never reaches a terminal status, so the overrides are never graded.
AWS: recorded behavior only. The stack reaches CREATE_COMPLETE; the overridden route (AuthorizationType AWS_IAM, OperationName, ApiGatewayManaged=true), integration (Description, TimeoutInMillis, IntegrationMethod) and $default stage (Description, StageVariables, DefaultRouteSettings, AutoDeploy, ApiGatewayManaged) read back through apigatewayv2; the overridden PayloadFormatVersion reaches the Lambda event; and removing the override restores the integration defaults.
Emulator: both checks are cut off with `Check timed out after 60.0s` while polling for the terminal stack status / the override to take effect — the managed-overrides resource never completes.
Why: a client deploying managed overrides hangs: CloudFormation waiters never return, the stack is stuck non-terminal, and no override is observable.
Fix: the AWS::ApiGatewayV2::ApiGatewayManagedOverrides resource provider's create/update completion signalling and the propagation of its Route/Integration/Stage overrides into the apigatewayv2 state.
Traces: apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-payload-version-reaches-the-lambda-event, apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-read-back-then-integration-defaults-restored.

Cause 4 of 4 — during rollback, no DELETE_COMPLETE resource event is emitted for the resource whose CREATE failed.
AWS: recorded behavior only. A stack whose `BackendApi` fails property validation (its CorsConfiguration AllowOrigins reads `Fn::GetAtt [SiteApi, ApiUrl]`, an attribute AWS::ApiGatewayV2::Api does not declare) rolls back to ROLLBACK_COMPLETE, and DescribeStackEvents shows, for that logical id, `CREATE_FAILED` followed by `DELETE_COMPLETE` — CloudFormation cleans the failed resource up during rollback and reports the terminal delete event for it, exactly as it does for the successfully created `SiteApi` (CREATE_COMPLETE then DELETE_COMPLETE, which the emulator does emit).
Emulator: the stack does reach ROLLBACK_COMPLETE and SiteApi's rows are correct, but the only decisive row for the failed resource is `('BackendApi','CREATE_FAILED')` — the `('BackendApi','DELETE_COMPLETE')` row never appears.
Why: a client that reads DescribeStackEvents to decide whether a rolled-back stack was fully cleaned (a very common CI gate) cannot tell a cleaned-up failed resource from one still left behind, and any tool that waits for each logical id's terminal delete event during rollback waits forever.
Fix: the CloudFormation rollback engine's resource-event emission — a resource in CREATE_FAILED must be taken through the rollback delete and emit its DELETE_COMPLETE event like any other rolled-back resource.
Traces: apigatewayv2__cloudformation.deploy-cors-origin-from-an-api-attribute-the-apigatewayv2-api-does-not-declare-rejected (assertion at line 234 of the check).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, 402/446 passed (90.1%). Service heading `### apigatewayv2__cloudformation`: 27/33 (82%), 6 failed; the sixth failure is reported OWNED by 20261129T063400Z-apigatewayv2-cloudformation-a-cfn-deployed-websocket-api-still.md and is excluded here.

Cause 1 — [mismatch] apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-iam-route-refuses-unsigned-then-stack-delete
  Error: CapabilityNotOffered: the target serves no address for backend.example.com
    File "egress.py", line 317, in refuse
  simparity.egress.EgressRefused: egress refused: 'backend.example.com' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on
The check dereferences exactly one host: ctx.stage_url(out["GatewayEndpoint"], "$default") + "/probe", where GatewayEndpoint is the stack's Fn::GetAtt [Gateway, ApiEndpoint] and the template's quick-create Target is https://backend.example.com.
Expected: 403 {"message":"Forbidden"} for the unsigned GET on the AWS_IAM-overridden route, and 500 {"message":"Internal Server Error"} for the same GET on the twin API that has no override. Actual: the published endpoint is not an emulator address, so neither is reached.

Cause 2 — [mismatch] apigatewayv2__cloudformation.deploy-http-and-websocket-api-endpoint-outputs-equal-getapi-and-serve-as-a-cors-origin
    File "...deploy_http_and_websocket_api_endpoint_outputs_equal_getapi_and_serve_as_a_cors_origin.py", line 249, in run
      assert not bad, f"{key} {endpoint!r}: {bad}"
  AssertionError: HttpEndpoint 'https://127.0.0.1:34915': the published endpoint's path '' has no run of whole segments matching ''
The preceding assertions passed: the stack reached CREATE_COMPLETE, Ref matched GetApis, and GetApi's (ProtocolType, ApiEndpoint) equalled the stack output — so GetApi and the CFN attribute share one derivation.
Expected: a URI whose leading host labels are (<ApiId>, 'execute-api', <region>). Actual: a bare loopback authority with no path and none of those labels. `127.0.0.1`, `34915` and the api id are per-run values.

Cause 3 — identical error on two checks:
  [mismatch] apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-payload-version-reaches-the-lambda-event — Error: Check timed out after 60.0s
  [mismatch] apigatewayv2__cloudformation.deploy-apigatewayv2-managed-overrides-read-back-then-integration-defaults-restored — Error: Check timed out after 60.0s

Cause 4 — [mismatch] apigatewayv2__cloudformation.deploy-cors-origin-from-an-api-attribute-the-apigatewayv2-api-does-not-declare-rejected
    File "...deploy_cors_origin_from_an_api_attribute_the_apigatewayv2_api_does_not_declare_rejected.py", line 234, in run
      assert backend_rows == [("BackendApi", "CREATE_FAILED"), ("BackendApi", "DELETE_COMPLETE")], (
  AssertionError: BackendApi rows [('BackendApi', 'CREATE_FAILED')], expected it to fail before it was ever created
Earlier assertions passed: the positive control stack (Fn::GetAtt SiteApi.ApiEndpoint as the CORS origin) reached CREATE_COMPLETE — the previously filed Cause 5 of 20261209T124555Z — and the bad stack reached ROLLBACK_COMPLETE with SiteApi rows CREATE_COMPLETE then DELETE_COMPLETE. Only the failed resource's DELETE_COMPLETE event is missing.

## Steps to Reproduce
1. Build and boot the emulator, then replay the five checks listed in trace_ids.

Cause 1 by hand:
1. create_stack with an AWS::ApiGatewayV2::Api whose Properties are {Name, ProtocolType: HTTP, Target: "https://backend.example.com"} and an Output {"GatewayEndpoint": {"Fn::GetAtt": ["Gateway", "ApiEndpoint"]}}; wait for CREATE_COMPLETE.
2. Read the GatewayEndpoint output (and apigatewayv2.get_api(ApiId=<Ref>)["ApiEndpoint"]).
   Expected: the API's own execute-api URI on a host the emulator serves.
   Actual: a URI on the quick-create Target host (backend.example.com), which is not an emulator address — dereferencing it is refused.

Cause 2 by hand:
1. create_stack with one HTTP and one WEBSOCKET AWS::ApiGatewayV2::Api and Outputs carrying Fn::GetAtt ApiEndpoint for each.
2. For each, check urlsplit(endpoint).hostname.split('.')[:3] == (<ApiId>, 'execute-api', <region>) and that path/query/fragment are empty.
   Expected: the three labels lead the host. Actual: `https://127.0.0.1:<port>` — no labels anywhere.

Cause 3 by hand:
1. create_stack with a quick-created AWS::ApiGatewayV2::Api (Target set) plus an AWS::ApiGatewayV2::ApiGatewayManagedOverrides declaring Route/Integration/Stage overrides; poll DescribeStacks for a terminal status.
   Expected: CREATE_COMPLETE, then the overrides read back through GetRoutes/GetIntegrations/GetStage. Actual: no terminal status inside the budget.

Cause 4 by hand:
1. create_stack with two AWS::ApiGatewayV2::Api resources where the second's CorsConfiguration.AllowOrigins is [{"Fn::GetAtt": ["SiteApi", "ApiUrl"]}] (ApiUrl is not an attribute of AWS::ApiGatewayV2::Api); wait for ROLLBACK_COMPLETE.
2. Read DescribeStackEvents and filter the second API's logical id.
   Expected: CREATE_FAILED followed by DELETE_COMPLETE. Actual: CREATE_FAILED only.
