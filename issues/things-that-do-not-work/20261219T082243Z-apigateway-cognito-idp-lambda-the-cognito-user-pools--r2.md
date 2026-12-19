Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered|_stays_absent#20|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 39c6c33ab6f1a7c36812924e2efa6f0ce75350c8

# apigateway__cognito-idp__lambda: the COGNITO_USER_POOLS authorizer missing-token scenario reaches no verdict — the check is killed at its 60 s cap

> _Note: this issue was identified against the code base at commit `39c6c33ab6f1a7c36812924e2efa6f0ce75350c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAuthorizer

## Description
Cause 1 of 1: the scenario that pins a COGNITO_USER_POOLS authorizer's refusal of an unauthenticated request never completes, so the emulator's behavior on that security control is unobservable.

AWS: a REST method whose authorizationType is COGNITO_USER_POOLS with an authorizer of type COGNITO_USER_POOLS (providerARNs naming the user pool, identitySource method.request.header.Authorization) answers HTTP 401 with error code/body {"message":"Unauthorized"} to a request that carries no Authorization header, and likewise to one carrying an invalid token, and in NEITHER case does the integration run — the backend Lambda is not invoked, so no log line of it appears. The same method answers 200 and does invoke the backend when the request carries a real IdToken minted for that pool. Each of these steps is a bounded request/response: CreateAuthorizer, CreateDeployment/CreateStage and the user-pool sign-in all answer promptly, and the first request through the freshly deployed stage settles within the check's polling window. (recorded behavior only for the 401 body text; the Smithy model describes CreateAuthorizer's COGNITO_USER_POOLS type and providerARNs but not the gateway's runtime refusal.)

Emulator: the check reaches no verdict — it is killed at its 60 s cap, having asserted nothing. Because it dies before any assertion, neither the 401 status, nor the Unauthorized body, nor the crucial negative (that the backend was NOT invoked) is observed. The scenario's bounded waits are the Cognito permanent-password settle, the CreateFunction role-propagation retry (60 s budget) and the invoke-URL poll through the new stage, any of which outliving the cap leaves the whole security control untested.

Why: this is the one check in this service that distinguishes 'rejected at the gateway' from 'rejected in the response but the backend already ran'. While it cannot complete, an authorizer that lets an unauthenticated request reach the integration would pass unnoticed — the emulator could be arbitrarily permissive here and nothing would say so.

Fix: whichever of the setup legs does not settle — the cognito-idp admin sign-in path (AdminSetUserPassword then AdminInitiateAuth with ADMIN_USER_PASSWORD_AUTH), the lambda CreateFunction/function-active path, or the apigateway CreateDeployment/CreateStage path that must make the deployed stage's invoke URL answer — must answer within its bounded window, and the apigateway authorizer evaluation must then serve 401 without invoking the integration.

Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered.

## Evidence
Expected: a GET through the deployed stage with no Authorization header answers HTTP 401 with body {"message":"Unauthorized"} and the backend function's log group contains no 'BACKEND-INVOKED <marker>' line; the same request with an invalid token answers 401 and likewise does not invoke the backend; with a valid IdToken it answers 200 and the backend line appears.

Actual (replay of apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered):
  Error: Check timed out after 60.0s

No assertion was reached, so no status, error code or body was observed — the divergence is that the scenario never completes. The 60 s figure is the harness cap, not a requirement; the marker name in the backend log line is a per-run value.

## Steps to Reproduce
1. Build and boot the emulator from this checkout; point apigateway, cognito-idp and lambda clients at it.
2. Create a user pool and an app client, create a user and set a permanent password, then AdminInitiateAuth with ADMIN_USER_PASSWORD_AUTH to obtain an IdToken; time each call.
3. Create a Lambda function that prints 'BACKEND-INVOKED <marker>' and returns 200; wait for it to go Active.
4. Create a REST API, add a method with authorizationType COGNITO_USER_POOLS and an authorizer of type COGNITO_USER_POOLS (providerARNs = the pool ARN, identitySource method.request.header.Authorization) wired to the function as an AWS_PROXY integration; CreateDeployment and CreateStage.
5. GET the stage invoke URL with no Authorization header, then with a garbage token, then with the real IdToken; after each, read the function's log group.
6. Compare the status, error code and body against the AWS behavior above, and note which of steps 2-5 does not settle within its bounded window.
