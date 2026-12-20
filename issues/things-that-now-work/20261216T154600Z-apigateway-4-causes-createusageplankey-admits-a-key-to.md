Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway.api-key-second-usage-plan-on-same-stage-rejected apigateway.jwt-authorizer-claim-format-outside-enum-rejected apigateway.jwt-authorizer-default-algorithm-outside-enum-rejected apigateway.jwt-authorizer-claim-rule-mismatch-forbidden apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway.api-key-second-usage-plan-on-same-stage-rejected|_refusal#23|AssertionError|raise AssertionError(f"expected the association to be refused, but it succeeded: {result!r}")
Issue-Key: apigateway.jwt-authorizer-claim-format-outside-enum-rejected|run#23|AssertionError|assert issuers[0]["jwksUri"] == f"{issuer}/.well-known/jwks.json", (
Issue-Key: apigateway.jwt-authorizer-default-algorithm-outside-enum-rejected|run#19|AssertionError|assert jwks == f"{issuer}/.well-known/jwks.json", f"the resolved key set was {jwks!r}"
Issue-Key: apigateway.jwt-authorizer-claim-rule-mismatch-forbidden|_first_ok#21|Timeout|time.sleep(min(2 ** n, 8)) # backs off from 1 s while a new stage rolls out
Issue-Key: apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals|run#26|AssertionError|assert missing == (403, None, '{"message":"Missing Authentication Token"}'), (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: b2a21c15c5343a3c3dd9cd3448abe1da2e31c70e

# apigateway: 4 causes — CreateUsagePlanKey admits a key to a second plan on one stage, JWT authorizer jwksUri announces the emulator host, a JWT-authorized route never serves a valid token, and the 403 MissingAuthenticationToken body carries a trailing newline

> _Note: this issue was identified against the code base at commit `b2a21c15c5343a3c3dd9cd3448abe1da2e31c70e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUsagePlanKey

## Description
FOUR net-new root causes on the API Gateway control plane and execute-api front door. Cause count: 4 — all four must be closed before this issue is submitted; each names its own failing checks.

Cause 1 of 4: CreateUsagePlanKey admits an API key into a second usage plan that covers an API stage the key already reaches through another plan.
AWS: Smithy CreateUsagePlanKey — POST /usageplans/{usagePlanId}/keys, success 201, modeled errors BadRequestException 400, ConflictException 409, NotFoundException 404, LimitExceededException/TooManyRequestsException 429. An API key may be associated with at most one usage plan per API stage, so the second association is refused with ConflictException and the message "Usage Plan <planId> cannot be added because API Key <keyId> cannot reference multiple Usage Plans with the same API Stage: <apiId>:<stageName>". Fixed text of that message: "Usage Plan ", " cannot be added because API Key ", " cannot reference multiple Usage Plans with the same API Stage: "; the variable parts are the refused plan id, the key id, and the conflicting API stage rendered as "<apiId>:<stageName>" — all taken from the request and from the plan the key already belongs to. Nothing is written: GetUsagePlanKeys on the refused plan must list no keys. The same key does join a plan whose apiStages name a different stage of the same API, and joins the refused plan once DeleteUsagePlanKey removes it from the first.
Emulator: answers HTTP 201 with the UsagePlanKey body (id/type API_KEY/value/name), so the key is metered by two plans on one API stage.
Why: one plan per key per API stage is the invariant that makes metering deterministic. With two plans on one stage the quota and throttle a request is counted against is undefined, a client built against the emulator ships a configuration real AWS refuses outright, and every negative test guarding the overlap inverts.
Fix: the CreateUsagePlanKey handler's validation — before writing the association, reject when the key already reaches any (apiId, stage) pair of the target plan through another plan, with ConflictException 409 and AWS's message, and commit nothing.
Related but NOT covering this check: open issue 20261209T133528Z-apigateway-usage-plans-and-api-keys-5-causes.md describes the same overlap as its Cause 2, but it owns this check only at the (since-fixed) usage-plan-id-shape assertion; the replay now reaches the association assertion, which that issue's replay key does not carry, and the suite does not report this check as owned. Closing that issue's Cause 2 may close this one — the error code and exact message above are the requirement.
Traces: apigateway.api-key-second-usage-plan-on-same-stage-rejected.

Cause 2 of 4: a JWT authorizer's jwksUri is reported with the emulator's own endpoint as its authority instead of the configured issuer's.
AWS: Smithy JwtIssuer.jwksUri — "The JSON Web Key Set (JWKS) URI that API Gateway resolved from the issuer's OpenID Connect discovery document. This value is read-only and cannot be set." For a Cognito user pool issuer "https://cognito-idp.<region>.amazonaws.com/<poolId>", the discovery document's jwks_uri — and therefore the value GetAuthorizer/CreateAuthorizer return — is exactly "<issuer>/.well-known/jwks.json", i.e. the authority and path prefix of the issuer the caller supplied, with "/.well-known/jwks.json" appended. Fixed text: the "/.well-known/jwks.json" suffix; variable part: the issuer URL from jwtConfiguration.issuers[].issuer.
Emulator: GetAuthorizer returns the pool id path but replaces the issuer's authority with the emulator's own listener address, e.g. "https://<emulator-host>:<port>/<poolId>/.well-known/jwks.json" where the request configured issuer "https://cognito-idp.<region>.amazonaws.com/<poolId>". The sibling assertion that jwtConfiguration.issuers[].issuer round-trips unchanged passes, so only the derived jwksUri is wrong.
Why: jwksUri is the read-only field a client (or a token-verifying library fed from GetAuthorizer) uses to locate the signing keys for the issuer it configured. A value whose authority is not the issuer's is both unusable off-box and a signal the authorizer trusts a different key source than the issuer it reports, so key-rotation and authorizer-audit tooling reads the wrong endpoint. Hosts and ports are per-run values; the requirement is that the authority be the configured issuer's, not that it be any particular host.
Fix: the CreateAuthorizer/GetAuthorizer handler (or its authorizer serializer) for type JWT — derive jwksUri by appending "/.well-known/jwks.json" to the stored issuer URL as given, rather than rebuilding it from the emulator's resolved endpoint.
Traces: apigateway.jwt-authorizer-claim-format-outside-enum-rejected, apigateway.jwt-authorizer-default-algorithm-outside-enum-rejected.

Cause 3 of 4: a REST route with authorizationType JWT never serves a request carrying a valid ID token from the configured issuer.
AWS: a deployed REST stage whose method has authorizationType JWT and an authorizerId naming a JWT authorizer validates the bearer token against the issuer, the audience and each additionalClaims rule; a token meeting the rule is forwarded to the integration and the route answers 200 with the integration's body. A token that fails a claim rule is answered 403 with body {"Message":"Access Denied"}, and a request with no Authorization header is answered 401 with body {"message":"Unauthorized"} (recorded behavior only for the data-plane bodies: the control-plane Smithy model does not model execute-api).
Emulator: the matching route never answers 200 — the check polls GET <stage>/profile with a valid pool ID token (bearer) through ten backed-off reads and the check exhausts its 60 s budget without the first 200, so the forbidden-token and anonymous legs are never reached.
Why: JWT authorization on a REST stage is unusable — every authorized call hangs or is refused, so no client can exercise a JWT-protected API, and the 403/401 refusal classes behind it cannot be observed at all.
Fix: the execute-api front door's authorizer evaluation for type JWT (its token validation against the issuer's keys and its additionalClaims matching), and the MOCK integration path behind it, so a conforming token reaches the integration and the non-conforming/absent-token cases answer 403 and 401 with the bodies above.
Traces: apigateway.jwt-authorizer-claim-rule-mismatch-forbidden.

Cause 4 of 4: the MISSING_AUTHENTICATION_TOKEN gateway response body ends with a trailing newline AWS does not send.
AWS: a request to a deployed REST stage on a path matching no resource/method is refused by the gateway with HTTP 403 and the body exactly {"message":"Missing Authentication Token"} — all fixed text for this gateway response type, no trailing newline and no surrounding whitespace (recorded behavior only; execute-api is not modeled in Smithy).
Emulator: answers the same 403 but with the body {"message":"Missing Authentication Token"}\n — one trailing LF past the closing brace.
Why: callers may customise and assert on gateway-response templates, and harnesses hash or equality-check the refusal body; the extra byte also inflates $context.responseLength by one for the identical refusal.
Fix: the gateway-response serializer in the execute-api front door for the MISSING_AUTHENTICATION_TOKEN response type — emit the template body with no trailing newline (the sibling 429/500/502 gateway responses in the same path are already byte-correct).
Same defect as open issue 20261216T084656Z-apigateway-lambda-logs-apigateway-the-403-missingauthenticationtoken-gateway-response-body-carries.md, which carries only the apigateway__lambda__logs check's replay key; this apigateway check is not reported as owned, so it is recorded here and one fix closes both.
Traces: apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals.

## Evidence
Behavioral suite, all four checks listed under '### apigateway', none marked 'ALREADY FILED' or 'OWNED by'.

Cause 1: [mismatch] apigateway.api-key-second-usage-plan-on-same-stage-rejected
  File "check_apigateway_api_key_second_usage_plan_on_same_stage_rejected.py", line 55, in _refusal
    raise AssertionError(f"expected the association to be refused, but it succeeded: {result!r}")
  AssertionError: expected the association to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'id': '<key-id>', 'type': 'API_KEY', 'value': '<key-value>', 'name': '<key-name>'}
Expected (AWS): ClientError ConflictException with message "Usage Plan <plan> cannot be added because API Key <key> cannot reference multiple Usage Plans with the same API Stage: <api>:alpha" (the check substitutes the role names for the per-run plan/key/API ids before comparing) and GetUsagePlanKeys on the second plan listing no keys.
Actual (emulator): HTTP 201 and the key associated. The ids, key value and request id in the body are per-run values and are not part of the requirement.

Cause 2: [mismatch] apigateway.jwt-authorizer-claim-format-outside-enum-rejected
  assert issuers[0]["jwksUri"] == f"{issuer}/.well-known/jwks.json"
  AssertionError: the key set location read from the issuer was 'https://127.0.0.1:38185/us-west-2_504cc5863/.well-known/jwks.json'
[mismatch] apigateway.jwt-authorizer-default-algorithm-outside-enum-rejected
  assert jwks == f"{issuer}/.well-known/jwks.json"
  AssertionError: the resolved key set was 'https://127.0.0.1:39503/us-west-2_176676ed2/.well-known/jwks.json'
Expected (AWS): 'https://cognito-idp.<region>.amazonaws.com/<poolId>/.well-known/jwks.json' — the configured issuer plus the discovery suffix. Actual: the emulator's own listener authority with the pool id as a path segment. The host, port and pool id shown are per-run; the divergence is that the authority is not the configured issuer's. The preceding assertions (stored issuers == [issuer], stored additionalClaims, and the ValidationException refusal of format 'STRING_ARRAY') all passed, isolating the defect to jwksUri.

Cause 3: [mismatch] apigateway.jwt-authorizer-claim-rule-mismatch-forbidden — "Check timed out after 60.0s". The check creates a Cognito pool + app client, mints an ID token via AdminInitiateAuth, creates two JWT authorizers (token_use 'id' and 'access'), MOCK routes /profile and /ledger bound to them, deploys stage 'live', then calls _first_ok(f"{base}/profile", token) which reads the route up to ten times with 1–8 s backoff until a 200. The budget is exhausted inside that wait, so the route never answered 200 and the 403 {"Message":"Access Denied"} and 401 {"message":"Unauthorized"} legs were never reached.

Cause 4: [mismatch] apigateway.custom-gateway-responses-reshape-throttle-and-quota-refusals
  assert missing == (403, None, '{"message":"Missing Authentication Token"}')
  AssertionError: an unmapped path answered (403, None, '{"message":"Missing Authentication Token"}\n')
Expected (AWS): the 41-byte body with no trailing newline. Actual (emulator): 42 bytes, one trailing LF. Status 403 and the error type are correct.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Cause 1: CreateRestApi (REGIONAL) with a /metered GET method (apiKeyRequired), deploy stages 'alpha' and 'beta'. CreateUsagePlan twice with apiStages=[{apiId, stage:'alpha'}] and once with stage 'beta'. CreateApiKey. CreateUsagePlanKey(plan=first, keyId, keyType='API_KEY') -> 201. CreateUsagePlanKey(plan=second, keyId, keyType='API_KEY'): expect 409 ConflictException "Usage Plan <second> cannot be added because API Key <keyId> cannot reference multiple Usage Plans with the same API Stage: <apiId>:alpha" and GetUsagePlanKeys(second) empty; observed 201 and the association stored. Then DeleteUsagePlanKey(first, keyId) and re-add to the second: must succeed.
3. Cause 2: CreateUserPool, then CreateAuthorizer(restApiId, type='JWT', identitySource='method.request.header.Authorization', jwtConfiguration={issuers:[{issuer:'https://cognito-idp.<region>.amazonaws.com/<poolId>', audiences:[...], additionalClaims:[{claimName, format:'SINGLE_STRING', required:true, expectedValues:[...]}]}], defaultAlgorithms:['RS256']}). GetAuthorizer and read jwtConfiguration.issuers[0].jwksUri: expect '<issuer>/.well-known/jwks.json'; observed the emulator's host:port as the authority.
4. Cause 3: with the same pool, mint an ID token (AdminCreateUser + AdminSetUserPassword + AdminInitiateAuth ADMIN_USER_PASSWORD_AUTH), create two JWT authorizers differing in the token_use expectedValues, bind MOCK routes GET /profile and GET /ledger with authorizationType='JWT', CreateDeployment stage 'live'. GET <stage>/profile with 'Authorization: Bearer <idToken>': expect 200 {"route":"profile"}; observed no 200 within the check budget. Then GET /ledger with the same token (expect 403 {"Message":"Access Denied"}) and GET /profile with no token (expect 401 {"message":"Unauthorized"}).
5. Cause 4: deploy any REST stage and GET a path that matches no resource. Expect HTTP 403 and body exactly {"message":"Missing Authentication Token"} (41 bytes, body[-1] != '\n'); observed the same JSON with one trailing LF.
