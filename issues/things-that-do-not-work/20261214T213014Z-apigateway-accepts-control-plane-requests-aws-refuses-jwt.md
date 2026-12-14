Issue-Source: trace-sweep-divergence
Issue-Trace: apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected apigateway-stage-method-settings-duplicate-spelling
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|CreateAuthorizer|4xx->2xx|$.jwtConfiguration.issuers[*].jwksUri
Issue-Key: apigateway|CreateAuthorizer|4xx->2xx|$.message
Issue-Key: apigateway|CreateAuthorizer|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigateway|CreateAuthorizer|4xx->2xx|status
Issue-Key: apigateway|GetAuthorizers|2xx->2xx|$.item[*]
Issue-Key: apigateway|GetAuthorizers|2xx->2xx|$.item[*].jwtConfiguration.issuers[*].jwksUri
Issue-Key: apigateway|DeleteRestApi|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: b9caccbfe8bc54d93fa5abe051b172b7d4582f06

# apigateway accepts control-plane requests AWS refuses: JWT signing-algorithm mismatch and deleting a missing REST API (3 causes)

> _Note: this issue was identified against the code base at commit `b9caccbfe8bc54d93fa5abe051b172b7d4582f06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAuthorizer

## Description
Three net-new wire divergences sharing one fault: a control-plane request AWS answers with an error is answered with success, and the state that success leaves behind is then observable. None of the three clusters is owned by an open issue or blocked by a stub.

Cause 1 of 3 — CreateAuthorizer accepts a JWT authorizer whose declared signing algorithms are not offered by the issuer's key set (fixture apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected, step task#5).
AWS: Smithy — CreateAuthorizer (POST /restapis/{restApiId}/authorizers, 201) takes JwtConfigurationInput {issuers (required), defaultAlgorithms (required)}, whose doc states 'The signing algorithms that the authorizer accepts, applied to every issuer. Valid values are RS256, RS384, RS512, ES256, ES384, and ES512', and models BadRequestException (httpError 400). Recorded behavior: when the issuer's JSON Web Key Set offers no signing key for any algorithm in defaultAlgorithms, AWS refuses the create with HTTP 400 BadRequestException (the x-amzn-errortype header is present) and the message 'Invalid issuer: <issuer URL>. Issuer's JSON Web Key Set should have a signing key with a key ID for at least one of these algorithms: <algorithms>.' — the fixed text is 'Invalid issuer: ', the sentence "Issuer's JSON Web Key Set should have a signing key with a key ID for at least one of these algorithms: " and the trailing period; the variable parts are the issuer URL taken from the request's jwtConfiguration.issuers[].issuer and the comma-separated list of the request's defaultAlgorithms. The pool id and 'ES256' in the recording are this run's values, not literals.
Emulator: the request is accepted with HTTP 201 and a full Authorizer body; no message and no x-amzn-errortype are produced. The algorithms declared on the authorizer are never checked against the keys the issuer actually publishes.
Why: the authorizer is created in a configuration AWS would never permit, so a client cannot tell a misconfigured authorizer from a working one at create time. The validation failure that AWS surfaces immediately at the control plane instead becomes a silent authorizer that can never verify a token, and a deployment pipeline that relies on the 400 to catch the mismatch passes.
Fix: CreateAuthorizer's input validation for type=JWT — cross-check jwtConfiguration.defaultAlgorithms against the signing keys resolved from each issuer's JWKS and refuse with BadRequestException 400 carrying the message above. (The same validation belongs on UpdateAuthorizer.)
Traces: apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected#task#5

Cause 2 of 3 — GetAuthorizers lists the authorizer that should never have been created (fixture apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected, step task#6).
AWS: Smithy — GetAuthorizers is GET /restapis/{restApiId}/authorizers -> 200 Authorizers {items (jsonName 'item'), position}. Recorded behavior: because the create in Cause 1 was refused, the REST API has no authorizers and the listing's item list is empty.
Emulator: item[0] is the wrongly-admitted JWT authorizer, with its id, name, type 'JWT', authType 'jwt', identitySource and jwtConfiguration.
Why: the invalid configuration is durable, not just a bad response — anything enumerating the API's authorizers (console, drift detection, a stack importer) sees an authorizer that does not exist on AWS.
Fix: follows from Cause 1 — once the create is refused, nothing is persisted; no separate change to the listing handler is expected beyond that.
Traces: apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected#task#6

Cause 3 of 3 — DeleteRestApi reports success for a REST API id that does not exist (fixture apigateway-stage-method-settings-duplicate-spelling, step teardown#12).
AWS: Smithy — DeleteRestApi is DELETE /restapis/{restApiId} with success code 202 and models NotFoundException (httpError 404). Recorded behavior: deleting a restApiId that is not present (already deleted, or never existed) is answered with HTTP 404 NotFoundException — the delete is not idempotent. Hypothesis: the body is the API Gateway NotFoundException document whose message is the 'Invalid <type> identifier specified' family this service uses for unknown ids (see the open issue 20261208T122011Z-apigateway-getintegration-404-says-invalid-integration-identifier-specified for the same message family); the recording asserts the 404 status.
Emulator: the request is answered 202, as if the deletion had happened.
Why: a client cannot distinguish 'deleted now' from 'was never there'. Cleanup and reconciliation logic that keys on the 404 to decide a resource is already gone — or that treats a 202 as proof it owned and removed the API — draws the wrong conclusion, and a double-delete race is silently reported as two successful deletes.
Fix: the DeleteRestApi handler's existence check — look the restApiId up in state and raise NotFoundException 404 when it is absent, before reporting 202.
Traces: apigateway-stage-method-settings-duplicate-spelling#teardown#12

## Evidence
Cause 1 — apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected#task#5, CreateAuthorizer: expected 400, got 201.
  $.message: missing (expected "Invalid issuer: https://cognito-idp.us-west-2.amazonaws.com/us-west-2_7d5c29795. Issuer's JSON Web Key Set should have a signing key with a key ID for at least one of these algorithms: ES256.", got None)
  $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)
  $.jwtConfiguration.issuers[0].jwksUri: (expected None, got 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_7d5c29795/.well-known/jwks.json') — i.e. a full success body where AWS sends an error body.
The pool id us-west-2_7d5c29795 and the algorithm list 'ES256' are this run's request values filling the message template.

Cause 2 — apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected#task#6, GetAuthorizers, status 200 (expected 200):
  $.item[0]: extra (expected None, got {'id': '99w426', 'name': 'orders-jwt-gate', 'type': 'JWT', 'authType': 'jwt', 'identitySource': 'method.request.header.Authorization', 'jwtConfiguration': {'issuers': [{'issuer': 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_7d5c29795', 'audiences': ['orders-api'], 'jwksUri': '…/.well-known/jwks.json'}], 'defaultAlgorithms': ['ES256']}})
AWS's listing is empty because the create was refused; the id/name shown are this run's values.

Cause 3 — apigateway-stage-method-settings-duplicate-spelling#teardown#12, DeleteRestApi: expected 404, got 202 (no body difference asserted).

## Steps to Reproduce
Causes 1-2:
1. Create a Cognito user pool whose JWKS publishes only RS256 signing keys, and a REST API.
2. CreateAuthorizer(restApiId=<api>, name=<any>, type='JWT', identitySource='method.request.header.Authorization', jwtConfiguration={issuers:[{issuer:'https://cognito-idp.<region>.amazonaws.com/<pool-id>', audiences:['<aud>']}], defaultAlgorithms:['ES256']}).
3. AWS answers 400 BadRequestException with message 'Invalid issuer: <issuer URL>. Issuer's JSON Web Key Set should have a signing key with a key ID for at least one of these algorithms: ES256.' and an x-amzn-errortype header; the emulator answers 201 with an Authorizer body.
4. GetAuthorizers(restApiId=<api>): AWS returns an empty item list; the emulator lists the authorizer created in step 2.

Cause 3:
1. CreateRestApi and note the restApiId, then DeleteRestApi(restApiId) — 202.
2. Call DeleteRestApi(restApiId) again with the same id (or with any id that was never created): AWS answers 404 NotFoundException; the emulator answers 202 again.
