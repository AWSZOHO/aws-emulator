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

## Steps to Reproduce
Create a user pool with one confirmed user and a Lambda function behind an AWS_PROXY integration; create a REST API, a COGNITO_USER_POOLS authorizer with providerARNs=[pool ARN] and identitySource=method.request.header.Authorization, a GET method on /secure using that authorizer, grant apigateway invoke on the function, deploy the stage, then GET the stage invoke URL with no Authorization header -> expect HTTP 401 'Unauthorized' within seconds and no Lambda invocation; observe the request never returning (check killed at 60 s).
