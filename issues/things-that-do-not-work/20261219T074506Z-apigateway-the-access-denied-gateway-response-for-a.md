Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke|run#31|AssertionError|assert headers.get("x-amzn-ErrorType") == "AccessDeniedException", (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: e29e92c1e3ae04ed770d198c869260f06648c64d

# apigateway: the ACCESS_DENIED gateway response for a resource-policy refusal carries no x-amzn-ErrorType header

> _Note: this issue was identified against the code base at commit `e29e92c1e3ae04ed770d198c869260f06648c64d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
One net-new cause on the REST execute-api data plane.

Cause 1 of 1: a resource-policy refusal is returned without the `x-amzn-ErrorType: AccessDeniedException` response header.

AWS: Smithy (com.amazonaws.apigateway#BackplaneControlService): GatewayResponseType enumerates ACCESS_DENIED, the gateway response a REST API's resource policy produces; the header itself is recorded behavior only. An anonymous call to a NONE-authorization method on an API whose resource policy admits only the account's own principal is refused with HTTP 403, the response header `x-amzn-ErrorType: AccessDeniedException`, and a body whose ONLY key is `Message`. The message is a template: the fixed text `User: anonymous is not authorized to perform: execute-api:Invoke on resource: ` + the denied resource + ` because no resource-based policy allows the execute-api:Invoke action`. The variable middle is the invoked stage method's ARN taken from the request and the API's state — `arn:aws:execute-api:<region>:<account masked to its last four digits>:<rest-api-id>/<stage>/<HTTP-METHOD>/<path>`. No literal region, account, api id or path from any single run is part of the requirement; only that shape is.

Emulator: the status and the body are already right — the replay's assertions on the 403, on the body carrying only `Message`, on the fixed head and tail of the message, and on the masked method ARN all passed. The refusal is then sent with NO `x-amzn-ErrorType` header at all: the check read `x-amzn-ErrorType` as `None` and failed with `AssertionError: refusal x-amzn-ErrorType was None`.

Why: clients and SDKs classify an execute-api refusal from `x-amzn-ErrorType`, not from the body prose. With the header absent, an AccessDeniedException is indistinguishable from any other 403 a stage can emit (an authorizer denial, an invalid API key), so retry/branching logic keyed on the error type never recognises the resource-policy refusal and either retries a permanently-refused call or surfaces an unclassified 403.

Fix: the execute-api gateway-response serializer for the ACCESS_DENIED gateway response — emit `x-amzn-ErrorType` alongside the 403 and the Message body, in the same place the other gateway-response types are framed. Related but NOT covering: open issue 20261127T214652Z-apigateway-7-net-new-execute-api-causes-sigv4.md, whose Cause 1 is the same missing header on the UNSUPPORTED_MEDIA_TYPE (415) gateway response and whose Cause 4 is the resource-policy deny evaluation; neither carries this check, and ACCESS_DENIED is a separate gateway-response type.

Traces: apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke

## Evidence
Check apigateway.rest-api-policy-set-at-create-refuses-anonymous-invoke, [mismatch]:

  File "check_apigateway_rest_api_policy_set_at_create_refuses_anonymous_invoke.py", line 134, in run
    assert headers.get("x-amzn-ErrorType") == "AccessDeniedException", (
  AssertionError: refusal x-amzn-ErrorType was None

Expected on the anonymous GET of the NONE-auth method: HTTP 403, header `x-amzn-ErrorType: AccessDeniedException`, body `{"Message": "User: anonymous is not authorized to perform: execute-api:Invoke on resource: <arn:aws:execute-api:<region>:********<last4>:<api-id>/live/GET/probe> because no resource-based policy allows the execute-api:Invoke action"}`.
Actual: HTTP 403 with that body (every body assertion passed, including the masked-ARN shape), and no `x-amzn-ErrorType` header on the response (read back as None).

The assertions that ran BEFORE the failing one and passed establish that only the header diverges: `list(document) == ["Message"]`, `message.startswith(...)`/`endswith(...)`, and the masked-ARN regex `arn:aws:execute-api:[a-z]{2}(-[a-z]+)+-\d:\*{8}\d{4}:[a-z0-9]{10}/live/GET/probe`.

## Steps to Reproduce
1. CreateRestApi with endpointConfiguration types=[REGIONAL] and a `policy` document that allows only `execute-api:Invoke` for Principal AWS `arn:aws:iam::<account>:root` on Resource `execute-api:/*`.
2. CreateResource pathPart=probe under the root resource; PutMethod httpMethod=GET authorizationType=NONE; PutIntegration type=MOCK with requestTemplates {"application/json": "{\"statusCode\": 200}"}; PutMethodResponse/PutIntegrationResponse statusCode=200 with a JSON response template.
3. CreateDeployment stageName=live.
4. GET `<invoke-url>/live/probe` anonymously (no SigV4, no Authorization header).
5. Inspect the response headers: the refusal is 403 with the resource-policy Message body, but `x-amzn-ErrorType` is absent. AWS sends `x-amzn-ErrorType: AccessDeniedException`.
