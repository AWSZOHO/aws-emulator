Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered|_stays_absent#20|Timeout|time.sleep(interval_s)
Issue-Commit: 3380d8ce27dcc13133db8100e45726018285743b

# apigateway__cognito-idp__lambda: the COGNITO_USER_POOLS no-token / bad-token negative never reaches a verdict — the check is cut off at the 60 s budget

> _Note: this issue was identified against the code base at commit `3380d8ce27dcc13133db8100e45726018285743b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api GET on a COGNITO_USER_POOLS method

## Description
Cause 1 of 1: a deployed REST stage whose GET method has authorizationType COGNITO_USER_POOLS never answers the unauthenticated probe, so the whole over-permissiveness contract is ungraded.

AWS: recorded behavior only for the end-to-end timing; the recording completes this flow. The contract AWS honours: a request to a method whose authorizationType is COGNITO_USER_POOLS and whose identitySource is method.request.header.Authorization is refused by the authorizer before the integration runs. With NO Authorization header the stage answers HTTP 401 with API Gateway's fixed envelope body {"message":"Unauthorized"} (the text "Unauthorized" is fixed; the envelope carries no values from the request or from state). With a token-shaped string that is not a token of the configured pool the stage answers HTTP 401 the same way. In neither case is the AWS_PROXY Lambda integration invoked, so no handler log line is produced. The identical request carrying a real IdToken from that pool answers HTTP 200 with the integration's body.

Emulator: the check produced no response at all — the replay reports only `Error: Check timed out after 60.0s`. The first probe is a poll that accepts any of 200/401/403 from the deployed stage; it never saw one of those statuses, so nothing downstream (the 401 envelope, the absence of the backend log line, the IdToken control) was ever asserted. Hypothesis (neither the model nor the recording states which): the deployed stage's execute-api front door never answers this GET, or the COGNITO_USER_POOLS authorizer path hangs instead of deciding.

Why: a client cannot tell whether its private API is protected. The one observable that separates "refused at the gateway" from "refused in the response after the backend already ran" is never produced, so an emulator that admits an unauthenticated request to a private API would look identical to one that refuses it.

Fix: the execute-api front door's COGNITO_USER_POOLS authorizer path for a deployed stage — the authorizer decision for a missing/unverifiable Authorization header, its 401 `{"message":"Unauthorized"}` serializer, and whatever makes the deployed stage fail to answer the request inside the budget.

Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered. The two sibling checks in this same service group (apigw-cognito-authorizer-claims-passthrough-to-lambda and apigw-cognito-authorizer-claims-reach-integration) are OWNED by 20261208T162840Z-apigateway-cognito-idp-lambda-the-id-token-s--r2.md, which carries neither this check id nor its replay key; that issue is about the ID token's claims reaching the integration, not about the unauthenticated refusal, so it does not cover this one.

## Evidence
Expected (AWS / the recording): GET /test/secure with no Authorization header -> HTTP 401, body containing API Gateway's fixed "Unauthorized" envelope, and no BACKEND-INVOKED line in /aws/lambda/<fn>; the same GET with "Authorization: Bearer not-a-real-jwt.at.all" -> HTTP 401; the same GET with the pool user's IdToken -> HTTP 200 whose JSON body carries the handler's marker, plus the BACKEND-INVOKED line.

Actual (emulator): no status, no body and no log read were captured. The only output is:
  Error: Check timed out after 60.0s
The check is cut off while polling the deployed stage for the first answer in {200, 401, 403}.

## Resolution

Cause 1 of 1 — FIXED, and fixed before this report was worked, which the report's own drift note
anticipates. Its observable claim — "the deployed stage never answers this GET", so the 401
envelope, the absence of the backend's log line and the IdToken control are all unobservable —
does not hold on this build. A deployed method whose `authorizationType` is `COGNITO_USER_POOLS`
is decided at the edge, before its integration, from the api's own deployed records and the key
sets the pools the authorizer's `providerARNs` name publish, and every request is answered
terminally on the connection it arrived on: `401` `{"message":"Unauthorized"}` with
`UnauthorizedException` in `x-amzn-errortype` for a value at `Authorizer$identitySource` that no
named pool signed (nothing at all, a value that is no token, a value behind the RFC 6750 bearer
scheme), the integration's own envelope for a token one of them minted, with the `AWS_PROXY`
function's own log group holding exactly one line per admitted request and nothing for a refused
one. That decision lives in
`services/service-com-amazonaws-apigateway-backplanecontrolservice/src/service/invoke.rs`
(`authorization_refusal` -> `invoke/cognito_user_pools.rs::evaluate` -> `cognito_refusal`), its
wire form in `invoke/gateway_refusal.rs`, and the admitted path in `invoke/lambda_proxy.rs`. The
earlier reports carrying this same replay key are
`20261105T223150Z-apigateway-cognito-idp-lambda-a-deployed-rest-api.md`,
`20261119T065828Z-apigateway-cognito-idp-lambda-a-request-with-no.md`,
`20261127T012208Z-apigateway-cognito-idp-lambda-apigateway-a-get-on-a-cognito-user-pools.md`,
`20261130T233732Z-apigateway-cognito-idp-lambda-apigateway-the-cognito-user-pools-negative-path-reaches.md`,
`20261205T222509Z-apigateway-cognito-idp-lambda-apigateway-a-get-to-a-deployed-rest-stage.md` and
`20261208T053524Z-apigateway-cognito-idp-lambda-apigateway-the-cognito-authorizer-missing-token-scenario-never.md`.

Added for this report, because it is the one level of the rule nothing had pinned: WHERE the
refusal's status, body and headers come from. The envelope this report calls fixed is API
Gateway's rendering of the `UNAUTHORIZED` gateway response as the stage's DEPLOYMENT captured it,
rendered for that refusal — which is what tells a `401 {"message":"Unauthorized"}` the gateway
owes from a body some handler wrote. The new suite is
`services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/stage_cognito_refusal_is_the_deployed_unauthorized_response.rs`:
one pool, one gated `MOCK` method and five presentations (nothing at the identity source, a value
that is no token, a token the pool's own key signed whose `exp` has passed, the minted token with
its signature segment rewritten — a refusal of ANOTHER response type — and the minted token),
driven three times: as deployed with no customization (API Gateway's own `401` and the type's
default template carrying each refusal's own sentence, with `UnauthorizedException` named and no
mapped header), after a `PutGatewayResponse` of `UNAUTHORIZED` that the serving stage does not yet
answer through, and after the api is deployed again, where the same refusals carry the
customization's status, its template resolved from `$context.error.messageString` and
`$context.error.responseType`, and its two mapped headers — the static literal always, the
request's own identity-source header only where the request carried one. The admitted request and
the other type's refusal are unchanged throughout. The whole scenario takes 1.2 s.

What still fails on replay is the check's own wall clock: `Error: Check timed out after 60.0s`,
whose recorded failure site is the check's fixed-window absence watch (`_stays_absent`, at
`time.sleep(interval_s)`) — a span the check sleeps out whatever this emulator answers, reached
only after the refusal ahead of it was served and asserted (an assertion that failed would be
reported as one, not as a timeout). The two sibling checks of this same group reach `200` with
claims through the same deployed stage, so the stage does answer the harness.

## Steps to Reproduce
1. CreateUserPool + CreateUserPoolClient (ALLOW_ADMIN_USER_PASSWORD_AUTH) + AdminCreateUser + AdminSetUserPassword, then AdminInitiateAuth to get an IdToken.
2. CreateRestApi; CreateAuthorizer type=COGNITO_USER_POOLS, providerARNs=[pool ARN], identitySource=method.request.header.Authorization.
3. CreateResource pathPart=secure; PutMethod GET authorizationType=COGNITO_USER_POOLS with that authorizerId; PutIntegration type=AWS_PROXY to a Lambda function; lambda AddPermission for execute-api; CreateDeployment stageName=test.
4. GET https://<api>/test/secure with no Authorization header, then with "Authorization: Bearer not-a-real-jwt.at.all", then with the real IdToken.
5. Observe that the stage never answers 200/401/403 and the check is cut off at the 60 s budget.
6. Re-replay: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
