Issue-Source: trace-sweep-divergence
Issue-Trace: apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|CreateAuthorizer|2xx->2xx|$.jwtConfiguration.issuers[*].jwksUri
Issue-Key: apigateway|GetAuthorizer|2xx->2xx|$.jwtConfiguration.issuers[*].jwksUri
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: b9caccbfe8bc54d93fa5abe051b172b7d4582f06

# apigateway JWT authorizer responses publish a jwksUri on a host the emulator does not serve (2 causes)

> _Note: this issue was identified against the code base at commit `b9caccbfe8bc54d93fa5abe051b172b7d4582f06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAuthorizer

## Description
Two net-new wire divergences, one root cause: both the create and the read of a JWT authorizer publish jwtConfiguration.issuers[].jwksUri as an address on the real AWS host cognito-idp.<region>.amazonaws.com, which this emulator does not serve. The replay classifies both as host_not_own; neither cluster is owned by an open issue and neither is blocked by a stub.

Cause 1 of 2 — CreateAuthorizer publishes an unserved jwksUri (fixture apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected, step task#5; also apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected#task#5 and apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected#task#7).
AWS: Smithy — CreateAuthorizer is POST /restapis/{restApiId}/authorizers -> 201 Authorizer; AuthorizerType includes JWT; the returned JwtConfiguration.issuers is a list of JwtIssuer whose member jwksUri is documented as 'The JSON Web Key Set (JWKS) URI that API Gateway resolved from the issuer's OpenID Connect discovery document. This value is read-only and cannot be set.' So the requirement is that jwksUri is the JWKS URI *resolved from the issuer's discovery document* — i.e. an address that actually serves the issuer's key set, derived from the issuer URL supplied in the request, with the fixed suffix /.well-known/jwks.json.
Emulator: the value is composed by appending /.well-known/jwks.json to the issuer URL and is returned pointing at cognito-idp.<region>.amazonaws.com — a host the emulator does not answer on and did not resolve a discovery document from. The emulator is reached on its own listener, so it is announcing an address other than the one it serves.
Why: jwksUri is the address a client (or any component validating the authorizer's configuration) fetches the signing keys from. Against this emulator that fetch either leaves the environment for real AWS or fails outright, so the key set for the pool the emulator itself minted can never be retrieved and no token the emulator issues can be verified against the advertised URI.
Fix: the JWT-authorizer issuer resolution in the CreateAuthorizer/GetAuthorizer(s) handlers — resolve jwksUri from the issuer's OIDC discovery document on an address the emulator serves (the emulator's own cognito-idp endpoint for an emulator-hosted user pool), instead of string-composing it onto the real AWS hostname. The sibling open issue 20261208T162840Z-apigateway-cognito-idp-lambda-the-id-token-s names the same real-AWS host for the ID token's iss claim, but carries no replay key for these two CreateAuthorizer/GetAuthorizer clusters.
Traces: apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected#task#5

Cause 2 of 2 — GetAuthorizer reads back the same unserved jwksUri (fixture apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected, step task#6; also apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected#task#6 and apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected#task#8).
AWS: Smithy — GetAuthorizer returns the same Authorizer/JwtConfiguration/JwtIssuer shape, so the read-only jwksUri must likewise name a reachable JWKS address.
Emulator: the read path re-serves the composed cognito-idp.<region>.amazonaws.com address, so the divergence survives a round trip and is not confined to the create response.
Why: the read is what clients and tooling consult for an authorizer's effective configuration, so the unreachable address is what they act on.
Fix: same resolution step as Cause 1, applied in the Authorizer read serializer.
Traces: apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected#task#6

## Evidence
Cause 1 — apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected#task#5, CreateAuthorizer, status 201 (expected 201):
  $.jwtConfiguration.issuers[0].jwksUri: host_not_own (expected 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_f378a9688/.well-known/jwks.json', got 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_f378a9688/.well-known/jwks.json')
The verdict is host ownership, not text: the recorded address belongs to the real service, while the emulator publishes the same hostname without serving it. Cluster members: apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected#task#5, apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected#task#7. The pool id us-west-2_f378a9688 is this run's value.

Cause 2 — apigateway-rest-jwt-authorizer-claim-format-outside-enum-rejected#task#6, GetAuthorizer, status 200 (expected 200): identical host_not_own verdict on $.jwtConfiguration.issuers[0].jwksUri. Cluster members: apigateway-rest-jwt-authorizer-claim-two-expected-values-rejected#task#6, apigateway-rest-jwt-authorizer-signing-algorithm-outside-enum-rejected#task#8.

## Steps to Reproduce
1. Create a Cognito user pool in the emulator and note its pool id.
2. CreateAuthorizer(restApiId=<api>, name=<any>, type='JWT', identitySource='method.request.header.Authorization', jwtConfiguration={issuers:[{issuer:'https://cognito-idp.<region>.amazonaws.com/<pool-id>', audiences:['<aud>']}], defaultAlgorithms:['RS256']}).
3. Read jwtConfiguration.issuers[0].jwksUri from the 201 body, and again from GetAuthorizer(restApiId, authorizerId).
4. Fetch that URI from inside the emulator's environment: it names cognito-idp.<region>.amazonaws.com, which the emulator does not serve, so the JWKS for the emulator's own pool is unreachable.
