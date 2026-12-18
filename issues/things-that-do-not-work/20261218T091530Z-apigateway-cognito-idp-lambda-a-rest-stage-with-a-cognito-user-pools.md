Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered|_stays_absent#20|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: dacf09ad68c6b98f9b3d8c8379a05e895e1d5f96

# A REST stage with a COGNITO_USER_POOLS authorizer never reaches a verdict: the unauthenticated-rejection check runs out its whole budget without an observable outcome

> _Note: this issue was identified against the code base at commit `dacf09ad68c6b98f9b3d8c8379a05e895e1d5f96`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
ONE root cause, grounded in one failing behavioral check of simparity-behavioral-aws-v1 reported under the `### apigateway__cognito-idp__lambda` heading. The check is blocked by no unimplemented scaffold stub and the replay reports it owned by no open issue. It is the only failure in that service (42/43 pass), so the surrounding machinery — user pool, app client, admin auth, REST API, authorizer creation, deployment — is largely in place and the stall is specific to this scenario's data plane.

Cause 1 of 1: the COGNITO_USER_POOLS-protected method never produces an observable outcome; the check consumed its entire budget and was terminated with "Check timed out after 60.0s" instead of reaching any assertion.

AWS: there is no modelled error for this path — API Gateway's authorizer verdict is data-plane behaviour, so this is recorded behavior only. The recording is: a GET on a method declared with authorizationType COGNITO_USER_POOLS and an authorizer whose identitySource is method.request.header.Authorization answers HTTP 401 with API Gateway's Unauthorized envelope (a JSON body whose message is 'Unauthorized') when the request carries NO Authorization header, and the same 401 when it carries a token-shaped string that is not a pool token; in NEITHER case is the AWS_PROXY integration invoked (the backend emits no log line). The control leg — the identical request carrying a real IdToken from AdminInitiateAuth (ADMIN_USER_PASSWORD_AUTH) — answers HTTP 200 with the backend's body and the backend does log its invocation. Every one of those answers arrives promptly; nothing in this scenario waits on a long-running resource.

Emulator: no verdict at all. The replay reports only `Check timed out after 60.0s` with no traceback, i.e. the check was still blocked when its budget expired, so not one of the three legs (no-token 401, bad-token 401, valid-token 200) was ever recorded. The check's first data-plane action is a polled GET of the deployed stage URL that accepts any of 200/401/403, so a stall there means the invoke URL of the deployed REST stage answers none of those statuses for a Cognito-authorized method. Hypothesis (neither the model nor the recording states this): the Cognito authorizer leaves the request hanging or the stage's invoke address never answers for a method whose authorizationType is COGNITO_USER_POOLS. Sixty-eight further checks in this replay die the same way and are each owned by an open issue, so a budget-expiring check is this suite's normal shape for "the emulator never answered"; this one is the only such failure with no owner.

Why: a client relying on AWS's behavior puts a Cognito user-pool authorizer in front of a private REST API and expects an unauthenticated caller to be turned away with 401 and the backend never to run. Against this emulator the request neither succeeds nor is refused, so the protection is unverifiable: callers hang until their own timeouts, and a test suite cannot distinguish "rejected at the gateway" from "let through to the backend" — the exact over-permissiveness this check exists to catch.

Fix: the API Gateway data-plane request path for a deployed REST stage whose method carries authorizationType COGNITO_USER_POOLS — the authorizer evaluation step that must resolve the identitySource header, reject a missing/unverifiable token with 401 and the Unauthorized envelope WITHOUT calling the AWS_PROXY integration, and admit a valid pool IdToken. It must answer rather than block.

Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 3553/4305 passed (82.5%), 546 mismatched, 206 errored, 0 skipped, bootstrap_signal false. apigateway__cognito-idp__lambda: 42/43 (98%), this being the single failure.

[mismatch] apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
  Error: Check timed out after 60.0s
  (no traceback, no assertion reached — the check was still blocked when its budget expired)

What the check would have asserted, in order, had it got an answer:
  1. GET <stage-url>/secure with no Authorization header -> HTTP 401 and a body containing API Gateway's 'Unauthorized' envelope. A 2xx here would mean an unauthenticated request reached the backend.
  2. GET with Authorization: 'Bearer <not-a-real-jwt>' -> HTTP 401. A 2xx would mean an arbitrary string was admitted as a pool token.
  3. No 'BACKEND-INVOKED <marker>' line in /aws/lambda/<function> for either rejected request.
  4. Control: GET with the user's real IdToken -> HTTP 200 whose JSON body carries the backend marker, and the backend's log line does appear.
None of these was observed: the emulator produced no response the check could classify.

The generated pool/API/function names, the marker value and the 60.0s budget itself are per-run values; the requirement is that a COGNITO_USER_POOLS-protected GET is ANSWERED — 401 without a valid token, 200 with one — and that the integration is not invoked for the refused requests.

Model grounding: none available — the authorizer verdict and the Unauthorized envelope are data-plane behaviour of a deployed stage, not a modelled operation shape, so this is recorded behavior only. The control-plane calls the check makes beforehand (apigateway CreateAuthorizer type=COGNITO_USER_POOLS with providerARNs and identitySource=method.request.header.Authorization, PutMethod authorizationType=COGNITO_USER_POOLS, PutIntegration type=AWS_PROXY, CreateDeployment; cognito-idp CreateUserPool/CreateUserPoolClient/AdminCreateUser/AdminSetUserPassword/AdminInitiateAuth) all returned, since the check got as far as its data-plane leg.

## Steps to Reproduce
1. git_clone the repo, build and boot the emulator from the checkout, then replay simparity-behavioral-aws-v1 (or run the single check apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered).
2. cognito-idp CreateUserPool, CreateUserPoolClient(ExplicitAuthFlows=[ALLOW_ADMIN_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH]), AdminCreateUser(MessageAction=SUPPRESS), AdminSetUserPassword(Permanent=true), then AdminInitiateAuth(AuthFlow=ADMIN_USER_PASSWORD_AUTH) and keep AuthenticationResult.IdToken.
3. lambda CreateFunction for a python3.12 handler that prints 'BACKEND-INVOKED <marker>' and returns {"statusCode":200, body: {"marker": <marker>}}.
4. apigateway CreateRestApi; CreateAuthorizer(type="COGNITO_USER_POOLS", providerARNs=[<pool arn>], identitySource="method.request.header.Authorization"); CreateResource(pathPart="secure"); PutMethod(httpMethod="GET", authorizationType="COGNITO_USER_POOLS", authorizerId=<id>); PutIntegration(type="AWS_PROXY", integrationHttpMethod="POST", uri=<function invoke uri>); lambda AddPermission for execute-api; CreateDeployment(stageName="test").
5. GET <invoke-url>/secure with no Authorization header. Expect HTTP 401 promptly with API Gateway's Unauthorized envelope. Observed: no answer the check can classify — it blocks until the 60s budget expires.
6. Repeat with Authorization: 'Bearer not-a-real-jwt.at.all' (expect 401) and with the real IdToken (expect 200 and the backend marker), and confirm no 'BACKEND-INVOKED' line is written for the two refused requests while the control request does write one.
7. Re-replay apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered and confirm it completes with a verdict rather than expiring.
