Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted
Issue-Key: apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted|_get#21|Timeout|r = requests.get(url, headers={"x-caller": "probe"}, timeout=20, verify=ctx.http_verify)
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: edb18e5b7c80270222d90a477c19f6849ccc23d6

# apigatewayv2__iam__lambda: an HTTP API route behind a REQUEST Lambda authorizer carrying AuthorizerCredentialsArn reaches no verdict — the whole 60 s budget is consumed with no response (1 cause)

> _Note: this issue was identified against the code base at commit `edb18e5b7c80270222d90a477c19f6849ccc23d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke (execute-api HTTP data plane, REQUEST Lambda authorizer with AuthorizerCredentialsArn)

## Description
One net-new root cause (Cause 1 of 1). This check is reported by the replay as neither ALREADY FILED nor OWNED by any open issue, so it is filed here.

Cause 1 of 1 — a route of an auto-deployed HTTP API $default stage whose authorization is a REQUEST Lambda authorizer with an AuthorizerCredentialsArn never produces any response at all, so neither the admitted leg nor the refused leg of the credentials-role gate is observable.
AWS: Smithy (com.amazonaws.apigatewayv2#ApiGatewayV2) models CreateAuthorizer with AuthorizerCredentialsArn (target Arn, jsonName authorizerCredentialsArn), AuthorizerType REQUEST, AuthorizerPayloadFormatVersion, EnableSimpleResponses and IdentitySource, and GetAuthorizer echoes AuthorizerCredentialsArn back; the model says nothing about the data-plane consequence, so for the invoke behaviour this is recorded behavior only. The recording shows: API Gateway assumes the authorizer's AuthorizerCredentialsArn role to invoke the authorizer function. When that role is one API Gateway may assume and it holds lambda:InvokeFunction on the function, the simple-response authorizer answers {"isAuthorized": true} and the route runs its AWS_PROXY integration, answering HTTP 200 with the function's body (fixed text here is only the body the backend returns; the body is a value from the test's own handler, not part of the contract). When the authorizer is configured with a role API Gateway cannot assume, the authorizer invocation fails and the route answers HTTP 500 with body {"message":"Internal Server Error"} — the fixed text is exactly the JSON object {"message":"Internal Server Error"}, with no variable part — and the request is never silently admitted. A sibling route with no authorizer keeps serving throughout. Each leg answers within seconds of the stage auto-deploying.
Emulator: the check is cut off with `Check timed out after 60.0s`. No status line, body or header is ever observed for the authorized route, so the emulator produced neither the 200 nor the 500 within the harness budget; the scenario cannot be graded at all. The check's own polling helper retries only while the answer differs from the expected one, so the timeout means the emulator kept answering something other than the expected pair (or nothing) for the whole budget.
Why: a client relying on AWS's behaviour cannot distinguish "authorizer invoked through a trusted credentials role, request admitted" (200) from "authorizer invocation refused, request rejected" (500 {"message":"Internal Server Error"}). Instead of either, a caller hangs: requests to the route never complete. That hides a security-relevant decision — whether the credentials role is actually enforced before the authorizer runs — and makes any SDK/HTTP client of this route block rather than fail.
Fix: the execute-api HTTP data plane's authorizer invocation path — the component that resolves a route's REQUEST authorizer, picks up its AuthorizerCredentialsArn, assumes that role to invoke the authorizer function, interprets the simple-response payload (EnableSimpleResponses with AuthorizerPayloadFormatVersion 2.0), and maps an authorizer-invocation failure onto a 500 {"message":"Internal Server Error"} — together with the stage/endpoint binding that must make an auto-deployed $default route answer at all.
Related but NOT covering (the replay reports this check as unowned, so none of these carries its replay key): open issues 20261209T095639Z-apigatewayv2-iam-lambda-http-api-lambda-authorizer-with-authorizercredentialsarn-never-answers.md, 20261210T074931Z-apigatewayv2-iam-lambda-apigatewayv2-http-api-a-route-behind-a-request.md and 20261213T184451Z-apigatewayv2-iam-lambda-the-http-api-lambda-authorizer.md describe the same scenario; 20261121T045409Z-apigatewayv2-iam-lambda-apigatewayv2-http-api-the-invoke-address-published-for.md owns the other two failures under this heading and is excluded here.
Traces: apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 404/446 passed (90.6%), 40 mismatched + 2 errored. Service heading `### apigatewayv2__iam__lambda`: 2/5 (40%), 3 failed — the other two failures are reported OWNED by 20261121T045409Z-apigatewayv2-iam-lambda-apigatewayv2-http-api-the-invoke-address-published-for.md and are excluded.

[mismatch] apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted
  Error: Check timed out after 60.0s

What the check drives: one python3.12 function serving as both authorizer (returns {"isAuthorized": True} when event["type"] == "REQUEST") and backend (returns a 200 proxy envelope whose body is "admitted"); an HTTP API with two REQUEST authorizers (AuthorizerPayloadFormatVersion "2.0", EnableSimpleResponses=True, IdentitySource ["$request.header.x-caller"], AuthorizerResultTtlInSeconds 0) differing only in AuthorizerCredentialsArn — one role trusted by apigateway.amazonaws.com, one trusted only by lambda.amazonaws.com — an AWS_PROXY integration on the same function, routes GET /trusted, GET /untrusted and an unauthorized GET /open, and a $default stage with AutoDeploy=True.

Expected (AWS, per the recording):
  GET /open      -> 200, body "admitted"
  GET /trusted   -> 200, body "admitted"
  GET /untrusted -> 500, body {"message":"Internal Server Error"}
  GetAuthorizer(trusted) -> AuthorizerCredentialsArn equal to the role ARN supplied to CreateAuthorizer
Actual (emulator): no response the check accepts inside the 60 s budget — the run is killed before any of the three statuses is recorded, so no status, error code or body is produced for comparison.

Smithy support cited: CreateAuthorizer input/output both carry AuthorizerCredentialsArn (target Arn, jsonName authorizerCredentialsArn); POST /v2/apis/{ApiId}/authorizers, success 201; errors BadRequestException(400), ConflictException(409), NotFoundException(404), TooManyRequestsException(429). The data-plane 200/500 outcome is recorded behavior only.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral check apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted.

By hand:
1. Create a Lambda function that returns {"isAuthorized": true} when the event's `type` is "REQUEST" and otherwise returns a {"statusCode": 200, "headers": {"content-type": "text/plain"}, "body": "admitted"} proxy envelope.
2. iam.create_role for a role whose trust policy allows sts:AssumeRole by apigateway.amazonaws.com, with an inline policy granting lambda:InvokeFunction on that function (the "trusted" role); create a second identical role whose trust policy names lambda.amazonaws.com instead (the "untrusted" role).
3. apigatewayv2.create_api(ProtocolType="HTTP"); for each role, create_authorizer(AuthorizerType="REQUEST", AuthorizerUri=<arn:aws:apigateway:<region>:lambda:path/2015-03-31/functions/<fn arn>/invocations>, AuthorizerCredentialsArn=<role arn>, AuthorizerPayloadFormatVersion="2.0", EnableSimpleResponses=True, IdentitySource=["$request.header.x-caller"], AuthorizerResultTtlInSeconds=0).
4. create_integration(IntegrationType="AWS_PROXY", IntegrationUri=<fn arn>, PayloadFormatVersion="2.0"); create_route for "GET /trusted" and "GET /untrusted" with AuthorizationType="CUSTOM" and the matching AuthorizerId, plus an unauthorized "GET /open"; lambda.add_permission granting apigateway.amazonaws.com invoke on the function for SourceArn arn:aws:execute-api:<region>:<account>:<api id>/*/*/* only; create_stage(StageName="$default", AutoDeploy=True).
5. GET <invoke url>/open with header x-caller: probe.
   Expected: 200, body "admitted". Actual: no response inside the budget.
6. GET <invoke url>/trusted with the same header.
   Expected: 200, body "admitted". Actual: no response inside the budget.
7. GET <invoke url>/untrusted with the same header.
   Expected: 500, body {"message":"Internal Server Error"}. Actual: no response inside the budget.
8. get_authorizer on the trusted authorizer.
   Expected: AuthorizerCredentialsArn is the trusted role's ARN.
