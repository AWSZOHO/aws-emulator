Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.openid-discovery-and-jwks-answer-a-browser-origin-with-cors
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.openid-discovery-and-jwks-answer-a-browser-origin-with-cors|run#20|AssertionError|assert seen == (200, "application/json", "*", True), (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 7928efb4618bdaefcee99384b220746c2c6cb1ef

# cognito-idp: the pool's OIDC discovery document is served to a browser Origin without Access-Control-Allow-Origin

> _Note: this issue was identified against the code base at commit `7928efb4618bdaefcee99384b220746c2c6cb1ef`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIdConfiguration

## Description
Cause 1 of 1: the anonymously-served OpenID Connect metadata of a user pool, `GET https://cognito-idp.<region>.amazonaws.com/<UserPoolId>/.well-known/openid-configuration`, is answered 200 with `application/json` and the correct `issuer`, but WITHOUT any `Access-Control-Allow-Origin` response header when the request carries a browser `Origin`. Failing check: cognito-idp.openid-discovery-and-jwks-answer-a-browser-origin-with-cors.

AWS: recorded behavior only — the discovery document and the `jwks_uri` it names are not described by the Smithy model (no operation of AWSCognitoIdentityProviderService binds these URIs; they are the federation endpoints documented at https://docs.aws.amazon.com/cognito/latest/developerguide/federation-endpoints.html). The recording shows AWS answering such a GET with HTTP 200, `Content-Type: application/json`, a body whose `issuer` is `https://cognito-idp.<region>.amazonaws.com/<UserPoolId>`, and `Access-Control-Allow-Origin: *` — the wildcard, not an echo of the request's `Origin`, because these documents are public and identical for every caller (the same posture the pool API's CORS preflight already takes, see `cors_preflight.rs`'s `ALLOW_ORIGIN`). The same `*` is recorded on the `jwks_uri` document the discovery document names.

Emulator: the discovery GET answers `(status, media type, Access-Control-Allow-Origin, issuer matches) == (200, 'application/json', None, True)` — the header is absent entirely. The check asserts `(200, 'application/json', '*', True)` and fails on the third element at check_cognito_idp_openid_discovery_and_jwks_answer_a_browser_origin_with_cors.py:76, so the replay never reaches its jwks assertion; the jwks document is served by the same seam and is expected to carry `*` as well.

Why: a browser-based relying party (an SPA doing OIDC discovery, or any JS library verifying an ID token by fetching the pool's JWKS) is blocked by the user agent's same-origin policy — the fetch resolves at the network layer but the response is not readable to the page, so discovery and RS256 verification fail in the browser while the identical call succeeds from a server. Against real AWS these fetches work from any origin.

Fix: the seam that serves the two anonymous `.well-known` documents — `services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/service.rs`, `EmulatedService::override_routing_error` (its doc comment at lines 47-55 names the `/<UserPoolId>/.well-known/openid-configuration` and `/<UserPoolId>/.well-known/jwks.json` GETs) must set `Access-Control-Allow-Origin: *` on both responses, independent of whether an `Origin` header was sent. This is NOT the core cross-site gate: unlike the unsigned POSTs in open issue 20261124T120000Z-cognito-idp-browser-origin-core-gate-and-cloudformation-domain-remainders.md (cause 1 there, where every `Origin`-carrying request naming a modelled operation is refused 403 by `vendor/smithy-server-runtime/src/multi_service_router.rs`), this GET names no modelled operation, reaches the service, and IS served — only the CORS permission header is missing. That open issue does not name this endpoint or this header, so it does not cover this cause.

Traces: cognito-idp.openid-discovery-and-jwks-answer-a-browser-origin-with-cors.

## Evidence
Expected (AWS, as recorded): `GET /<UserPoolId>/.well-known/openid-configuration` with `Origin: https://spa.example.com` -> HTTP 200, `Content-Type: application/json`, `Access-Control-Allow-Origin: *`, body `issuer == https://cognito-idp.<region>.amazonaws.com/<UserPoolId>`; the `jwks_uri` it names answers the same way with `Access-Control-Allow-Origin: *`.

Actual (emulator): `AssertionError: the discovery document answered (status, media type, allowed origin, issuer matches) (200, 'application/json', None, True)` — status, media type and issuer all match; `Access-Control-Allow-Origin` is absent from the response headers (`headers.get('Access-Control-Allow-Origin')` is `None`).

The differing part is the response header only: the fixed requirement is the header name `Access-Control-Allow-Origin` with the literal value `*` (not an echo of the request's `Origin`). The pool id, region and origin in the trace are per-run values and are not part of the requirement.

## Steps to Reproduce
1. `CreateUserPool` and `CreateUserPoolClient`, then mint an ID token (e.g. `AdminInitiateAuth` with `ADMIN_USER_PASSWORD_AUTH`) and read its `iss` claim.
2. `GET <iss>/.well-known/openid-configuration` with the header `Origin: https://spa.example.com`.
3. Inspect the response headers: `Access-Control-Allow-Origin` is absent; AWS returns `*`.
4. Repeat for the `jwks_uri` named in that document — same expectation of `Access-Control-Allow-Origin: *`.
