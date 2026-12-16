Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp.imported-cognito-authorizer-extension-admits-pool-tokens-and-refuses-others
Issue-Key: apigateway__cognito-idp.imported-cognito-authorizer-extension-admits-pool-tokens-and-refuses-others|run#23|AssertionError|assert got == (403, '{"Message":"Access Denied"}'), f"the token with a forged signature got {got!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 0228b1da102430cf85c85d2758b14e496b64a690

# apigateway__cognito-idp: a COGNITO_USER_POOLS authorizer refuses a forged-signature token with the Lambda/IAM deny text instead of the ACCESS_DENIED gateway response's "Access Denied"

> _Note: this issue was identified against the code base at commit `0228b1da102430cf85c85d2758b14e496b64a690`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api Invoke (COGNITO_USER_POOLS authorizer)

## Description
Cause 1 of 1: the 403 body served when a Cognito user-pool authorizer rejects a token whose signature does not verify carries the wrong Message text.

AWS: recorded behavior only — the execute-api data plane's gateway-response bodies are not in the Smithy model (the control plane models only the ACCESS_DENIED gateway-response *type* that is customised through Get/PutGatewayResponse; the default body text is not a modelled member). When a method is authorized by a COGNITO_USER_POOLS authorizer and the Authorization header carries an ID token from that pool whose signature fails verification, API Gateway answers the ACCESS_DENIED gateway response: HTTP 403 with the body {"Message":"Access Denied"}. In that body the fixed text is the member name "Message" and the value "Access Denied"; nothing in it is taken from the request or from state, so the whole document is fixed. (This is distinct from the absent-credential case, which is the 401 UNAUTHORIZED gateway response {"message":"Unauthorized"} — the emulator already serves that one correctly in this same check.)

Emulator: the status is right but the body is not — the same request is answered 403 with {"Message":"User is not authorized to access this resource"}. That is API Gateway's deny text for an *authorization* decision (an IAM/Lambda-authorizer policy that denies an admitted caller), not the text for a credential that could not be authenticated. The emulator is routing a Cognito signature-verification failure into the authorization-denied renderer instead of the ACCESS_DENIED gateway response's own default body.

Why: a client cannot distinguish "your token is not valid" from "your token is valid but you may not call this method". Both are 403, so the Message body is the only signal, and SDK/CLI error handling, retry logic and support runbooks keyed on API Gateway's documented ACCESS_DENIED body ("Access Denied") never match. Anything asserting on the refusal body — contract tests, gateway-response customisation that the client parses, log scrapers — reads the wrong refusal class.

Fix: the execute-api authorizer refusal path for COGNITO_USER_POOLS authorizers (the component that selects which gateway response to render and its default body). A token that fails issuer/signature verification must render the ACCESS_DENIED gateway response with its own default body, not the authorization-denied message used for a policy deny. Related but NOT covering: open issue 20261209T133528Z-apigateway-cognito-idp-importrestapi-drops-the-x-amazon.md owns the earlier failure of this same check (the imported authorizer read back as []) — that part now passes and the check is reported with no owner; open issues 20261208T053524Z-apigateway-lambda-apigateway-rest-lambda-authorizer-refusals-carry-the-wrong.md and 20261208T053524Z-apigateway-cloudwatch-lambda-apigateway-explicit-deny-403-body-omits-in-an.md cover 403 message text for REST *Lambda* authorizers, not the Cognito user-pool authorizer's signature-verification refusal.

Traces: apigateway__cognito-idp.imported-cognito-authorizer-extension-admits-pool-tokens-and-refuses-others.

## Evidence
Behavioral suite: '### apigateway__cognito-idp' 0/1 (0%), verdict [mismatch], not marked 'ALREADY FILED' and not 'OWNED by'.

  assert got == (403, '{"Message":"Access Denied"}')
  AssertionError: the token with a forged signature got (403, '{"Message":"User is not authorized to access this resource"}')

Expected: 403, body {"Message":"Access Denied"}
Actual:   403, body {"Message":"User is not authorized to access this resource"}

Context inside the same check, which the emulator already answers correctly:
  - the pool's genuine ID token -> 200 {"user": "<username>"} (username is a per-run value)
  - no Authorization header     -> 401 {"message":"Unauthorized"}
  - the genuine token again after the refusals -> 200

So only the forged-signature refusal body diverges. The forged token is built from the genuine token's header and payload with the signature segment replaced by filler, i.e. a token for this pool whose signature cannot verify. The pool ARN, API id, user name and token bytes are per-run values; the 403 status and the exact body document {"Message":"Access Denied"} are the requirement.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Create a Cognito user pool with one confirmed user and obtain that user's ID token via AdminInitiateAuth (ADMIN_USER_PASSWORD_AUTH).
3. ImportRestApi an OpenAPI document whose securityDefinitions declare {'pool': {type: 'apiKey', name: 'Authorization', in: 'header', 'x-amazon-apigateway-authtype': 'cognito_user_pools', 'x-amazon-apigateway-authorizer': {type: 'cognito_user_pools', providerARNs: [<pool arn>]}}} and whose GET /me references it with a mock integration, then CreateDeployment to stage 'live'.
4. GET <invoke-url>/me with the genuine ID token: 200 (passes).
5. GET <invoke-url>/me with no Authorization header: 401 {"message":"Unauthorized"} (passes).
6. GET <invoke-url>/me with the token's signature segment replaced by filler (same header and payload, invalid signature). Expect 403 with body {"Message":"Access Denied"}; actual: 403 with body {"Message":"User is not authorized to access this resource"}.
