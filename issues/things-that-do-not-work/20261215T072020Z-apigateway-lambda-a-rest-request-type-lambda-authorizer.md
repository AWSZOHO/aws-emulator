Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda.imported-authorizer-extension-wires-methods-and-refuses-missing-and-denied-callers apigateway__lambda.resource-policy-and-lambda-authorizer-decide-together-per-cell
Issue-Key: apigateway__lambda.imported-authorizer-extension-wires-methods-and-refuses-missing-and-denied-callers|run#19|AssertionError|assert got == (200, json.dumps({"caller": "request-caller"})), f"allowed key: {got!r}"
Issue-Key: apigateway__lambda.resource-policy-and-lambda-authorizer-decide-together-per-cell|run#17|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: bc9c830d5a5a13ea2f6a54f39db5e3e22e2681de

# apigateway__lambda: a REST REQUEST-type Lambda authorizer that ALLOWS is refused 403 (explicit deny), and the resource-policy + REQUEST-authorizer cell matrix never reaches a verdict (2 causes)

> _Note: this issue was identified against the code base at commit `bc9c830d5a5a13ea2f6a54f39db5e3e22e2681de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Two net-new causes in the execute-api data plane's REQUEST-type Lambda-authorizer path on a REST API. Both are about a REQUEST authorizer whose Lambda returns an Allow policy for the called methodArn; the TOKEN-type authorizer on the very same API and the very same Lambda is served correctly in the same check, so the divergence is specific to the REQUEST type. Neither cause is covered by an existing open issue: 20261023T210711Z-apigateway-lambda-four-integration-authorizer-behaviour-checks-hang.md carries four other check ids (CORS preflight, selectionPattern, VTL, authorizer cache keying) and not these; 20261027T030000Z-apigateway-a-token-lambda-authorizer-allow-decision-is-never-obtained.md is about the TOKEN type answering 500, whereas the TOKEN path here now serves 200 and it is REQUEST that diverges.

Cause 1 of 2: a REQUEST authorizer's Allow decision is turned into an explicit-deny 403.
AWS: for a REQUEST authorizer the service first checks that every declared identity source is present, non-null and non-empty (Smithy: CreateAuthorizer.identitySource — "These parameters will be used to derive the authorization caching key and to perform runtime validation of the REQUEST authorizer by verifying all of the identity-related request parameters are present, not null and non-empty. Only when this is true does the authorizer invoke the authorizer Lambda function, otherwise, it returns a 401 Unauthorized response without calling the Lambda function"). When they are present the authorizer Lambda is invoked with a REQUEST event — type "REQUEST", methodArn, and the request's headers/query string/path/stage variables — and when the returned policyDocument allows execute-api:Invoke on the called methodArn the method's integration runs and its response is served, with $context.authorizer.principalId bound to the returned principalId. A 403 with the body {"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"} (fixed text, no variable parts) is the answer only when the authorizer's own policy DENIES the called methodArn.
Emulator: a GET to a deployed stage whose method is wired authorizationType=CUSTOM against a REQUEST authorizer with identitySource=method.request.header.x-key, carrying exactly that header with the value the Lambda allows, is answered 403 {"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"} instead of 200 {"caller": "request-caller"}. The authorizer's resources read back correctly (type REQUEST, the declared identitySource, authorizerUri and authorizerResultTtlInSeconds, and the method wired to that authorizer id), so the control-plane shape is right and the refusal is produced at invoke time. Hypothesis: the REQUEST event the emulator sends omits the identity-source header (or is built as a TOKEN event), so the Lambda sees no presented value and computes Deny — the recorded body is the authorizer-deny body, which is what a Deny policy produces.
Why: every caller a REQUEST authorizer is supposed to admit is refused 403. A client cannot use a REST API guarded by a REQUEST authorizer at all, and the refusal is indistinguishable from a genuine policy denial, so the application reads it as "the caller is not allowed" rather than as an emulator fault.
Fix: the execute-api authorizer stage for REQUEST-type authorizers — building the authorizer invocation event (type, methodArn, headers/multiValueHeaders, queryStringParameters, pathParameters, stageVariables, requestContext) from the incoming request, and evaluating the returned policyDocument against the called methodArn.
Traces: apigateway__lambda.imported-authorizer-extension-wires-methods-and-refuses-missing-and-denied-callers.

Cause 2 of 2: the resource-policy × REQUEST-authorizer decision matrix never reaches its first verdict.
AWS: a resource policy and a Lambda authorizer decide together — a request is served only when the authorizer allows it and the policy does not deny it, whether the policy allows the method explicitly or is silent about it. The allow/allow cell is answered by the method's integration with 200 and the integration's mapped body. A policy denial answers 403 with the resource-policy wording: fixed text "User: anonymous is not authorized to perform: execute-api:Invoke on resource: " + the called resource ARN + " with an explicit deny in a resource-based policy", where the ARN's region, account, api id, stage, method and path come from the request and the emulator's state; an authorizer denial answers 403 with the identity-based-policy wording quoted in cause 1.
Emulator: the check is consumed by the whole 60 s harness budget and reported as "Check timed out after 60.0s". Its first act after deployment is to poll the allow/allow cell (GET /listed with x-verdict: allow, a method whose resource policy explicitly allows it and whose REQUEST authorizer returns Allow) until it answers 200 {"cell": "listed"}, and that answer never arrives, so none of the remaining cells (policy-silent + allow, authorizer deny on an allowed and on a silent method, policy deny under either verdict) is ever evaluated. Hypothesis: the same REQUEST-authorizer refusal as cause 1 — the poll retries on any non-200 and a 403 keeps it spinning — but no response body is recorded for this check, so it is listed separately and must be confirmed by replay.
Why: the whole authorization-flow matrix is unobservable, and a caller that both layers should admit is stalled or refused instead of served.
Fix: the same execute-api authorizer stage as cause 1, plus the combination of the resource-policy verdict with the authorizer verdict and the two distinct 403 bodies the two layers produce.
Traces: apigateway__lambda.resource-policy-and-lambda-authorizer-decide-together-per-cell.

## Evidence
Cause 1 — apigateway__lambda.imported-authorizer-extension-wires-methods-and-refuses-missing-and-denied-callers:
  AssertionError: allowed key: (403, '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}')
  at: assert got == (200, json.dumps({"caller": "request-caller"})), f"allowed key: {got!r}"
  Expected: 200 with body {"caller": "request-caller"} (the MOCK integration's response template '{"caller": "$context.authorizer.principalId"}').
  Actual:   403 with the authorizer explicit-deny body.
  Context: the same check's TOKEN-type authorizer on the same Lambda and the same API answered 200 {"caller": "token-caller"} immediately before, and the control-plane read-back assertions passed — get_authorizers returned tok=(TOKEN, method.request.header.Authorization, <uri>, 0) and req=(REQUEST, method.request.header.x-key, <uri>, 0), and both GET methods read back as (CUSTOM, <that authorizer id>). Only the REQUEST invoke diverges.

Cause 2 — apigateway__lambda.resource-policy-and-lambda-authorizer-decide-together-per-cell:
  Error: Check timed out after 60.0s (no HTTP response recorded).
  The check's first post-deploy step is a 180 s poll of GET <stage>/listed with header x-verdict: allow, breaking only on (200, {"cell": "listed"}); that break never happens inside the 60 s budget, so the check dies in the poll and the later cells (policy-silent+allow -> 200, authorizer deny -> 403 identity-based-policy body, policy deny -> 403 resource-based-policy body) are never exercised.

## Steps to Reproduce
Cause 1:
1. Create a Lambda (python3.12) whose handler returns {"principalId": ..., "policyDocument": {...Effect Allow/Deny on event["methodArn"]...}}, allowing only when the presented identity equals a known value, reading event["authorizationToken"] when event["type"] == "TOKEN" and (event["headers"] or {})["x-key"] otherwise.
2. ImportRestApi a swagger 2.0 document with two securityDefinitions carrying x-amazon-apigateway-authtype: custom and x-amazon-apigateway-authorizer — one {"type": "token"} on header Authorization, one {"type": "request", "identitySource": "method.request.header.x-key"} on header x-key, both with authorizerResultTtlInSeconds 0 — each guarding a GET backed by a MOCK integration whose response template is {"caller": "$context.authorizer.principalId"}.
3. AddPermission for apigateway.amazonaws.com on the authorizer ARNs, CreateDeployment to a stage.
4. GET <invoke-url>/tok with Authorization: let-me-in -> 200 {"caller": "token-caller"} (passes today).
5. GET <invoke-url>/req with x-key: let-me-in -> observe 403 {"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"} instead of 200 {"caller": "request-caller"}.

Cause 2:
1. CreateRestApi (REGIONAL) and set /policy to a resource policy that Allows execute-api:Invoke on <arn>/*/GET/listed and Denies it on <arn>/*/GET/barred.
2. CreateAuthorizer type=REQUEST, identitySource=method.request.header.x-verdict, authorizerResultTtlInSeconds=0, pointing at a Lambda that allows when the x-verdict header is "allow" and denies otherwise.
3. Create resources /listed, /barred and /unlisted, each with a GET method authorizationType=CUSTOM bound to that authorizer and a MOCK integration returning {"cell": "<part>"}; CreateDeployment to stage "cells".
4. GET <invoke-url>/listed with x-verdict: allow -> observe no 200 {"cell": "listed"} ever arrives (the check is killed at the 60 s budget).

Or replay the check ids in trace_ids.
