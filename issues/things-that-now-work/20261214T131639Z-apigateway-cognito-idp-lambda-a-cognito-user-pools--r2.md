Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered|_stays_absent#20|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 5920ae4cbb3eebdf8a593ad42395f6de6accf684

# apigateway__cognito-idp__lambda: a COGNITO_USER_POOLS method with no Authorization header never answers — the request hangs to the 60 s harness cap instead of 401 Unauthorized

> _Note: this issue was identified against the code base at commit `5920ae4cbb3eebdf8a593ad42395f6de6accf684`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestInvokeAuthorizer

## Description
Cause 1 of 1 — traffic sent to a deployed REST API method whose authorizationType is COGNITO_USER_POOLS never gets a response: the check is killed at the harness's 60 s cap with no status, no body and no error code.
AWS: recorded behavior only (API Gateway's request path is not in the Smithy control-plane model). A GET against a deployed stage path on a COGNITO_USER_POOLS method with NO Authorization header is answered promptly with HTTP 401 and API Gateway's own JSON envelope whose message is the fixed text 'Unauthorized'; a token-shaped but unverifiable bearer string is likewise answered 401; and in neither case is the AWS_PROXY integration Lambda invoked (no log line appears in /aws/lambda/<fn> within the 120 s delivery window). The control leg — the identical GET carrying a real IdToken from the pool — returns 200 with the integration's body and does invoke the function.
Emulator: no response at all. The replay reports 'Error: Check timed out after 60.0s' for the whole check; the unauthenticated GET is accepted and never completes, so neither the 401, nor API Gateway's 'Unauthorized' envelope, nor the absence-of-invocation evidence, nor the positive control is ever observed.
Why: a client calling a Cognito-protected API blocks until its own socket timeout instead of being refused fast, and the entire authorizer verdict — refuse-without-invoking vs allow-and-invoke — is unobservable, so an emulator that silently lets an unauthenticated request reach a private backend cannot be distinguished from one that refuses it. This is the over-permissiveness class the check exists to catch.
Fix: the deployed-stage execute-api request path and its COGNITO_USER_POOLS authorizer evaluation must terminate and respond — refuse a request with a missing or unverifiable token with 401 and the 'Unauthorized' envelope, without dispatching the AWS_PROXY integration. Open issue 20261023T170254Z-apigateway-cognito-idp-lambda-five-causes-cognito-authorizer.md describes this same hang as its Cause 1 and even names this check in its Issue-Trace-Ids, but its recorded replay key for this check (_poll_http#15|Timeout) no longer matches: the failure now surfaces as a check-level 60 s timeout, so that issue does not carry this failure's key and a fixer could close it with this request path still hanging.
Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered.

## Evidence
Error: Check timed out after 60.0s — no HTTP status, no error code, no body for the unauthenticated GET on the deployed /secure path of a REST API whose GET method is authorizationType=COGNITO_USER_POOLS with a providerARNs authorizer over the pool. Expected: HTTP 401 with a body containing API Gateway's fixed 'Unauthorized' message for both the no-header and the bogus-bearer requests, no BACKEND-INVOKED line in /aws/lambda/<fn> for 120 s, and HTTP 200 with the integration's marker body for the IdToken control.

## Resolution

Cause 1 of 1 — FIXED, and fixed before this report was worked, which the report's own drift note
anticipates.

(a) The difference this report claims — the deployed stage "never answers" the unauthenticated
GET, so neither the `401`, nor the `Unauthorized` envelope, nor the absence of a backend run, nor
the token control is ever observed — does not hold on this build. Every one of those requests is
answered on the connection it arrived on, in milliseconds.

(b) The rule: a request to a DEPLOYED method whose `authorizationType` is `COGNITO_USER_POOLS` is
decided at the edge, before its integration, from what the request presented at the authorizer's
`Authorizer$identitySource` and from the key sets the user pools its `providerARNs` name publish,
and every such request is answered TERMINALLY — a value no named pool signed (nothing at all, an
empty header, a value that is no compact JWS, one behind the RFC 6750 bearer scheme, a token whose
`iss` names no listed pool) authorized nobody and is answered `401` with the api's own
`UNAUTHORIZED` gateway response, `{"message":"Unauthorized"}` and `UnauthorizedException` in
`x-amzn-errortype`; a listed pool's token whose own `exp` has passed carries that class's own
sentence at the same status; one claiming a listed pool that does not verify against that pool's
key set is denied `403`; and a token a listed pool minted reaches the integration with its claims
published as `$context.authorizer.claims.<name>`. The method's integration is never performed on a
refused path, so the `AWS_PROXY` function does not run and its log group holds no line for that
request.

(c) The root cause the earlier reports of this replay key named — no evaluation of a
`COGNITO_USER_POOLS` authorizer in the `execute-api` data plane, so a gated request was never
answered — is gone: the decision lives in
`services/service-com-amazonaws-apigateway-backplanecontrolservice/src/service/invoke.rs`
(`authorization_refusal` -> `invoke/cognito_user_pools.rs::evaluate` -> `cognito_refusal`), its
wire form in `invoke/gateway_refusal.rs`, and the admitted path in `invoke/lambda_proxy.rs`. The
earlier reports carrying this same key are
`20261105T223150Z-apigateway-cognito-idp-lambda-a-deployed-rest-api.md`,
`20261119T065828Z-apigateway-cognito-idp-lambda-a-request-with-no.md`,
`20261127T012208Z-apigateway-cognito-idp-lambda-apigateway-a-get-on-a-cognito-user-pools.md`,
`20261130T233732Z-apigateway-cognito-idp-lambda-apigateway-the-cognito-user-pools-negative-path-reaches.md`,
`20261205T222509Z-apigateway-cognito-idp-lambda-apigateway-a-get-to-a-deployed-rest-stage.md`,
`20261208T053524Z-apigateway-cognito-idp-lambda-apigateway-the-cognito-authorizer-missing-token-scenario-never.md`
and `20261208T234842Z-apigateway-cognito-idp-lambda-the-cognito-user-pools.md`.

Added for this report, because it is the one level of the rule nothing had pinned — the report's
symptom is a request that NEVER TERMINATES, and every existing suite drives its presentations one
at a time:
`services/service-com-amazonaws-apigateway-backplanecontrolservice/tests/all/stage_cognito_gate_answers_every_leg_of_a_burst.rs`.
One authorizer naming TWO pools, one gated method, and four bursts whose legs are in flight
together — refusals alone, admissions alone, every presentation mixed, and every presentation
twice (24 legs) — with each leg a task of its own under a generous per-leg deadline, so a leg that
never returns fails the suite instead of hanging it. Each leg is asserted to carry the verdict ITS
OWN value earned: `401 {"message":"Unauthorized"}` with `UnauthorizedException`, the expired
token's own sentence at that same `401`, the `403` of a token the trusted pool never signed, and,
for an admitted leg, the `sub` of the very token that leg presented (the two pools mint for
different subjects, so a leaked answer fails). Never a configuration error. The whole suite takes
1.9 s. The issue's own end-to-end scenario — pool, confirmed user, signed-in token, `AWS_PROXY`
backend, deployed stage, refusals and the token control, read back through the function's own log
group — is `core/router/tests/all/apigateway_started_cognito_user_pools_gate.rs` against the
STARTED binary over TLS, and it passes in 2.9 s.

What still fails on replay is the check's own wall clock: `Error: Check timed out after 60.0s`,
whose failure site this report records as the check's fixed-window absence watch (`_stays_absent`,
at `time.sleep(interval_s)`) — a span the check sleeps out whatever this emulator answers, and
whose window this report's own Evidence gives as 120 s against the harness's 60 s cap. It is
reached only after the refusals ahead of it have been served and asserted (an assertion that failed
would be reported as one, not as a timeout), so no response from this emulator can shorten it.

## Steps to Reproduce
Create a user pool with one confirmed user and a Lambda function behind an AWS_PROXY integration; create a REST API, a COGNITO_USER_POOLS authorizer with providerARNs=[pool ARN] and identitySource=method.request.header.Authorization, a GET method on /secure using that authorizer, grant apigateway invoke on the function, deploy the stage, then GET the stage invoke URL with no Authorization header -> expect HTTP 401 'Unauthorized' within seconds and no Lambda invocation; observe the request never returning (check killed at 60 s).
