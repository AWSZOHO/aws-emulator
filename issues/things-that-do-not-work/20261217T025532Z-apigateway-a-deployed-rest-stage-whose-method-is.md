Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.deploy-authorizer-cfn-enforces-identity-source
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: 29ddff8dfa89bd65e7d9fc547cc9d42128fd9cc7

# apigateway: a deployed REST stage whose method is CUSTOM-authorized by a CloudFormation-created TOKEN authorizer reaches no verdict — the check is killed at the 60 s budget

> _Note: this issue was identified against the code base at commit `29ddff8dfa89bd65e7d9fc547cc9d42128fd9cc7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestInvokeMethod

## Description
Cause 1 of 1: a REST method added with PutMethod(authorizationType="CUSTOM", authorizerId=<CFN-created TOKEN authorizer>) and redeployed to a stage never produces a settled answer on the execute-api data plane, so the whole identity-source enforcement sequence (TestInvokeMethod bypass, then 401 / 403 / 200 through the stage) is consumed by the harness budget instead of being observed. Failing check: apigateway.deploy-authorizer-cfn-enforces-identity-source.

AWS: Smithy (com-amazonaws-apigateway-backplanecontrolservice): PutMethod takes authorizationType (required) + authorizerId and returns Method 201; TestInvokeMethod returns {status:Integer, body, headers, log, latency} 200 and is documented to exercise the integration directly — it BYPASSES the method's custom authorizer, so it answers status 200 with the integration response body both with and without the authorizer's identitySource header. On the DEPLOYED stage, AWS enforces the TOKEN authorizer end to end (developer guide, 'Use API Gateway Lambda authorizers'): a request missing the configured identitySource header (method.request.header.Authorization) is refused 401 with body {"message":"Unauthorized"} (fixed text, no variable part); a request whose authorizer policy returns Effect=Deny for the method ARN is refused 403 with body {"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"} (fixed text); a request whose authorizer returns Effect=Allow is served 200 with the integration's mapped response body. The authorizer here is created by CloudFormation (AWS::ApiGateway::Authorizer, Type TOKEN, IdentitySource method.request.header.Authorization, AuthorizerResultTtlInSeconds 0) and the method is attached afterwards with PutMethod + CreateDeployment, so the stage must honour an authorizer id that the stack, not the API call, minted.

Emulator: the check never returns a verdict at all — the replay reports 'the check timed out: its process outlived its 60s budget and was killed'. No assertion failed and no error code was returned: the emulator simply never answers any of the three legs with a status the sequence can settle on. The invoke leg polls the stage URL every 3 s and returns as soon as the status is one of 200/401/403, so the emulator must be answering something outside that set (or not answering at all) for the entire window; the preceding CloudFormation create-stack wait is the only other leg that can consume the budget, so the stall is in either the stack reaching CREATE_COMPLETE for this authorizer/permission/stage template or in the CUSTOM-authorized deployed method answering. Hypothesis: the execute-api front door has no enforcement path for a method whose authorizerId refers to a CloudFormation-created TOKEN authorizer, so the request hangs or returns a status outside {200,401,403}.

Why: a client that guards a REST method with a Lambda TOKEN authorizer gets no answer at all from the deployed stage — neither the 401 for a missing identity source, nor the explicit-deny 403, nor the authorized 200. Any application or test that waits on that request blocks until its own timeout, and no authorization decision is ever observable, so authorizer wiring cannot be validated against this emulator.

This is the same failure class as the authorizer-never-answers issues already filed and marked fixed for neighbouring buckets (e.g. 20261208T053524Z-apigateway-lambda-logs-apigateway-the-lambda-authorizer-deny-scenario-still-reaches.md, 20261130T221842Z-apigateway-lambda-logs-a-token-authorizer-s-deny.md, 20261205T191423Z-apigateway-lambda-logs-a-deployed-rest-stage-fronted.md) and to the still-open 20261213T014831Z-apigateway-lambda-logs-a-rest-stage-with-a.md, but none of those carries this check's replay key and none covers the CloudFormation-created-authorizer + PutMethod path: the failure is not a refusal with an error code, it is a complete absence of a response.

Fix: the execute-api data-plane authorizer gate for REST stages (the handler that resolves a method's authorizationType=CUSTOM / authorizerId to the authorizer record and invokes it, and the gateway-response layer that turns its decision into 401/403) — it must resolve authorizers created through the CloudFormation AWS::ApiGateway::Authorizer resource identically to API-created ones, and must always return a status rather than stalling. If the stall is in stack settlement instead, it belongs in the CloudFormation handlers for AWS::ApiGateway::Authorizer / AWS::Lambda::Permission / AWS::ApiGateway::Stage.

Traces: apigateway.deploy-authorizer-cfn-enforces-identity-source (verdict: mismatch, 'the check timed out: its process outlived its 60s budget and was killed').

## Evidence
Expected (AWS): TestInvokeMethod on the CUSTOM-authorized GET /echo returns status 200 and body {"message": "authorized"} with and without an Authorization header (the authorizer is bypassed); through the deployed stage, GET /echo with no Authorization header → HTTP 401 body {"message":"Unauthorized"}; with Authorization: <wrong token> (authorizer policy Effect=Deny) → HTTP 403 body {"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}; with the expected token (Effect=Allow) → HTTP 200 body {"message":"authorized"}. The fixed text of both refusal bodies is exactly as quoted; there are no request- or state-derived variable parts in them.

Actual (emulator): no verdict is ever produced. The replay reports for check apigateway.deploy-authorizer-cfn-enforces-identity-source: 'Error: the check timed out: its process outlived its 60s budget and was killed'. The stage-invoke poll only settles on 200/401/403, so for the full window the emulator returned a status outside that set or did not respond; no HTTP status, error code or body was obtained from any of the three legs.

## Steps to Reproduce
1. CreateStack with a template containing: an IAM role for Lambda, a python3.12 Lambda authorizer function that returns Effect=Allow only for the token 'sim2real-secret-token' and Deny otherwise, an AWS::ApiGateway::RestApi, an AWS::ApiGateway::Resource 'echo', an AWS::ApiGateway::Authorizer (Type TOKEN, IdentitySource method.request.header.Authorization, AuthorizerResultTtlInSeconds 0, AuthorizerUri naming the function), an AWS::Lambda::Permission for apigateway.amazonaws.com on the authorizer ARN, a MOCK root GET method, an AWS::ApiGateway::Deployment and an AWS::ApiGateway::Stage. Wait for CREATE_COMPLETE and read the RestApiId/ResourceId/AuthorizerId/StageName outputs.
2. PutMethod(restApiId, resourceId=<echo>, httpMethod=GET, authorizationType='CUSTOM', authorizerId=<AuthorizerId from the stack>).
3. PutIntegration(type='MOCK', requestTemplates={'application/json': '{"statusCode": 200}'}), PutMethodResponse(statusCode='200'), PutIntegrationResponse(statusCode='200', responseTemplates={'application/json': '{"message": "authorized"}'}).
4. CreateDeployment(restApiId, stageName=<StageName>).
5. TestInvokeMethod(restApiId, resourceId, httpMethod=GET) with no headers, then again with headers={'Authorization': 'sim2real-secret-token'} — both must answer status 200 / {"message": "authorized"}.
6. GET <stage-url>/echo with no Authorization header → expect 401 {"message":"Unauthorized"}; with Authorization: not-the-right-token → expect 403 {"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}; with Authorization: sim2real-secret-token → expect 200 {"message":"authorized"}. Observe that no leg settles and the process is killed at the harness budget.
