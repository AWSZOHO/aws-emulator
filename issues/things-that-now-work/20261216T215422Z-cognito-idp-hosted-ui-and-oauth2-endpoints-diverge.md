Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.hosted-ui-authorize-redirects-to-its-login-page-with-the-request-parameters cognito-idp.hosted-ui-logout-redirects-to-the-sign-out-url-and-ends-the-session cognito-idp.hosted-ui-sign-in-redirects-to-the-callback-with-a-single-use-code cognito-idp.oauth2-pkce-authorization-code-second-exchange-rejected cognito-idp.hosted-ui-authorize-with-a-near-match-of-the-listed-callback-rejected cognito-idp.oauth2-authorize-with-an-undefined-resource-server-scope-rejected cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens cognito-idp.oauth2-revoke-with-a-wrong-client-secret-rejected-and-revokes-nothing cognito-idp.oauth2-client-credentials-token-carries-resource-server-scopes cognito-idp.oauth2-token-refresh-grant-with-a-wrong-client-secret-rejected cognito-idp.oauth2-token-undefined-resource-server-scope-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.hosted-ui-authorize-redirects-to-its-login-page-with-the-request-parameters|_form_value#26|AssertionError|assert start >= 0, f"the login page carried no {name!r} input"
Issue-Key: cognito-idp.hosted-ui-logout-redirects-to-the-sign-out-url-and-ends-the-session|_form_value#16|AssertionError|assert start >= 0, f"the login page carried no {name!r} input"
Issue-Key: cognito-idp.hosted-ui-sign-in-redirects-to-the-callback-with-a-single-use-code|_form_value#18|AssertionError|assert start >= 0, f"the login page carried no {name!r} input"
Issue-Key: cognito-idp.oauth2-pkce-authorization-code-second-exchange-rejected|run#22|AssertionError|assert status == 200 and form_token, f"the sign-in page answered HTTP {status!r} without a _csrf field"
Issue-Key: cognito-idp.hosted-ui-authorize-with-a-near-match-of-the-listed-callback-rejected|run#18|AssertionError|assert (status, slashed.path, carried) == (302, "/login", [SLASHED]), (
Issue-Key: cognito-idp.oauth2-authorize-with-an-undefined-resource-server-scope-rejected|run#25|AssertionError|assert (status, back, error) == (302, CALLBACK, {"error": ["invalid_scope"],
Issue-Key: cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token|run#20|AssertionError|assert (status, _json(body)) == (400, {"error": "invalid_request",
Issue-Key: cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens|run#21|AssertionError|assert (status, _json(body)) == (want_status, want_body), (
Issue-Key: cognito-idp.oauth2-revoke-with-a-wrong-client-secret-rejected-and-revokes-nothing|run#31|AssertionError|assert seen == want, f"revoke with a wrong secret answered {seen!r}, expected {want!r}"
Issue-Key: cognito-idp.oauth2-client-credentials-token-carries-resource-server-scopes|run#17|AssertionError|assert sorted(body) == ["access_token", "expires_in", "token_type"], (
Issue-Key: cognito-idp.oauth2-token-refresh-grant-with-a-wrong-client-secret-rejected|_when_served#24|AssertionError|raise AssertionError(f"the token endpoint never answered HTTP {want} in "
Issue-Key: cognito-idp.oauth2-token-undefined-resource-server-scope-rejected|run#24|AssertionError|assert (status, granted) == (200, defined), (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# cognito-idp: hosted-UI and OAuth2 endpoints diverge — no _csrf on /login, trailing-slash callback refused, and token/userInfo/revoke errors wrong (9 causes)

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Hosted UI /login, /oauth2/authorize, /oauth2/token, /oauth2/userInfo, /oauth2/revoke

## Description
Nine net-new root causes on the pool's hosted-UI and OAuth2 endpoints. (Related open issues 20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md and 20261125T015700Z-cognito-idp-reopens-the-pool-s-hosted-ui-oauth2-domain.md cover WHERE the hosted domain is announced; they do not cover any of the causes below.)

Cause 1 of 9: the hosted sign-in page is served without its CSRF field.
AWS: GET /login on a pool's hosted domain returns an HTML sign-in form containing a hidden input named `_csrf`, which the form POST must echo; the whole interactive sign-in depends on it. Recorded behavior only.
Emulator: the page answers HTTP 200 with no '_csrf' input at all.
Why: a client that drives the hosted UI (or any test that completes a sign-in through it) cannot post the form, so the authorization-code flow cannot be exercised end to end.
Fix: the hosted-UI /login page renderer (and the form-POST handler that validates the token).
Traces: cognito-idp.hosted-ui-authorize-redirects-to-its-login-page-with-the-request-parameters, cognito-idp.hosted-ui-logout-redirects-to-the-sign-out-url-and-ends-the-session, cognito-idp.hosted-ui-sign-in-redirects-to-the-callback-with-a-single-use-code, cognito-idp.oauth2-pkce-authorization-code-second-exchange-rejected.

Cause 2 of 9: a listed callback with a trailing slash is treated as a redirect mismatch.
AWS: /oauth2/authorize compares redirect_uri against the client's CallbackURLs; the listed URL and the same URL with one trailing slash are both sent on to /login carrying redirect_uri exactly as sent (302 to /login). Only a real near-match (added query, changed path case, parent path) goes to the domain's /error with error=redirect_mismatch.
Emulator: `https://example.com/app/return/` for a client listing `https://example.com/app/return` answered HTTP 302 toward '/error' carrying no redirect_uri.
Why: a client whose redirect differs only by a trailing slash is bounced to the error page instead of signing in.
Fix: the /oauth2/authorize redirect_uri matcher.
Traces: cognito-idp.hosted-ui-authorize-with-a-near-match-of-the-listed-callback-rejected.

Cause 3 of 9: the invalid_scope redirect omits error_description.
AWS: /oauth2/authorize naming a scope no resource server defines redirects 302 to the client's callback with query error=invalid_scope, error_description=invalid_scope and the request's state.
Emulator: the redirect carries only {'error': ['invalid_scope'], 'state': ['st-<value>']} — error_description is missing. ('invalid_scope' is the fixed text of both members; state is the caller's value.)
Why: a client that reads error_description (the OAuth2-recommended member) sees nothing.
Fix: the /oauth2/authorize error-redirect builder.
Traces: cognito-idp.oauth2-authorize-with-an-undefined-resource-server-scope-rejected.

Cause 4 of 9: a refresh grant with no refresh_token omits error_description.
AWS: POST /oauth2/token grant_type=refresh_token with client_id but no refresh_token answers HTTP 400 {"error":"invalid_request","error_description":"invalid_refresh_token"} (both values fixed text for this error class).
Emulator: HTTP 400 {"error":"invalid_request"} with no error_description.
Why: the caller cannot tell a missing refresh token from any other invalid_request.
Fix: the /oauth2/token refresh-grant validation's error body.
Traces: cognito-idp.oauth2-token-refresh-grant-returns-new-access-token-without-refresh-token.

Cause 5 of 9: /oauth2/userInfo refusals omit error_description.
AWS: a malformed bearer token answers 401 {"error":"invalid_token","error_description":"Access token format is not valid"}; a token without the openid scope answers 401 {"error":"invalid_token","error_description":"Access token does not contain the 'openid' scope"}; no Authorization header answers 400 {"error":"invalid_request","error_description":"Authorization header required, but missing from request"}. Those descriptions are fixed text per class.
Emulator: the malformed-token case answers 401 {"error":"invalid_token"} with no error_description.
Why: a client that surfaces error_description to users or logs loses the diagnosis entirely.
Fix: the /oauth2/userInfo error serializer.
Traces: cognito-idp.oauth2-userinfo-returns-claims-and-rejects-bad-tokens.

Cause 6 of 9: /oauth2/revoke with a wrong client secret uses the wrong status and description.
AWS: HTTP 401, content-type application/json, body {"error":"invalid_client","error_description":"Invalid client credentials in request"}, and nothing is revoked.
Emulator: HTTP 400 with {"error":"invalid_client","error_description":"invalid_client_secret"}.
Why: a client keyed on 401 for bad client credentials (and on the documented description) mis-routes the failure, and retry/refresh logic that distinguishes 400 from 401 diverges.
Fix: the /oauth2/revoke client-authentication failure path.
Traces: cognito-idp.oauth2-revoke-with-a-wrong-client-secret-rejected-and-revokes-nothing.

Cause 7 of 9: the client_credentials token response carries an extra `scope` member.
AWS: a client_credentials grant returns exactly access_token, expires_in and token_type (the granted scopes appear in the access token's `scope` claim, not in the response body).
Emulator: the body's members are ['access_token', 'expires_in', 'scope', 'token_type'].
Why: a client that validates the token response shape, or that reads `scope` from the body on AWS and finds it absent there, behaves differently against the two.
Fix: the /oauth2/token client_credentials response serializer.
Traces: cognito-idp.oauth2-client-credentials-token-carries-resource-server-scopes.

Cause 8 of 9: a correctly signed refresh grant is refused HTTP 403.
AWS: POST /oauth2/token grant_type=refresh_token with the client's correct secret and a valid refresh token answers HTTP 200 with a new access token; only a WRONG secret is refused (invalid_client).
Emulator: the endpoint never answered 200 within 60 s; its last answer was HTTP 403 'invalid_request'. 403 is not a status the token endpoint uses for this class at all.
Why: refresh-token rotation cannot be exercised; every confidential-client refresh fails.
Fix: the /oauth2/token refresh-grant client-authentication path.
Traces: cognito-idp.oauth2-token-refresh-grant-with-a-wrong-client-secret-rejected.

Cause 9 of 9: a token request naming an undefined scope beside a defined one is refused instead of narrowed.
AWS: POST /oauth2/token (client_credentials) asking for a defined resource-server scope plus an undefined one answers HTTP 200 and issues a token whose `scope` is only the defined scope.
Emulator: HTTP 400 with members ['error'] and no scope.
Why: a client that over-asks loses its token entirely instead of receiving the intersection AWS grants.
Fix: the /oauth2/token scope resolution for client_credentials.
Traces: cognito-idp.oauth2-token-undefined-resource-server-scope-rejected.

## Evidence
1: 'the login page carried no _csrf input' / 'the sign-in page answered HTTP 200 without a _csrf field'. 2: expected (302, '/login', ['https://example.com/app/return/']), got 302 toward '/error' with redirect_uri None. 3: expected {'error': ['invalid_scope'], 'error_description': ['invalid_scope'], 'state': ['st-4711']}, got {'error': ['invalid_scope'], 'state': ['st-4711']}. 4: expected (400, {'error': 'invalid_request', 'error_description': 'invalid_refresh_token'}), got 400 b'{"error":"invalid_request"}'. 5: expected (401, {'error': 'invalid_token', 'error_description': 'Access token format is not valid'}), got 401 b'{"error":"invalid_token"}'. 6: expected (401, 'application/json', {'error': 'invalid_client', 'error_description': 'Invalid client credentials in request'}), got (400, 'application/json', {'error': 'invalid_client', 'error_description': 'invalid_client_secret'}). 7: expected members ['access_token', 'expires_in', 'token_type'], got ['access_token', 'expires_in', 'scope', 'token_type']. 8: 'the token endpoint never answered HTTP 200 in 60s; last answer HTTP 403 invalid_request'. 9: expected 200 with only the defined scope, got HTTP 400 with members ['error'] and scope None.

## Steps to Reproduce
1. Create a user pool with a prefix domain, a resource server with one scope, and app clients for the authorization-code and client_credentials flows. 2. GET /login?... and search the HTML for a hidden input named _csrf (absent). 3. GET /oauth2/authorize with redirect_uri = a listed callback plus a trailing slash (goes to /error). 4. GET /oauth2/authorize with an undefined scope (redirect lacks error_description). 5. POST /oauth2/token grant_type=refresh_token without refresh_token (400 lacks error_description), then with the correct secret and a valid refresh token (403 instead of 200). 6. POST /oauth2/token grant_type=client_credentials (response carries an extra scope member) and again with a defined + undefined scope (400 instead of 200). 7. GET /oauth2/userInfo with 'Authorization: Bearer not-a-jwt' (401 lacks error_description). 8. POST /oauth2/revoke with a wrong client secret (400/'invalid_client_secret' instead of 401/'Invalid client credentials in request').
