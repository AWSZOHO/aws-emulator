Issue-Source: trace-sweep-divergence
Issue-Trace: derived-token-requires-token-exchange-flow
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: derived-token-requires-token-exchange-flow
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|GetDerivedToken|2xx->4xx|$.ExpiresIn
Issue-Key: cognito-idp|GetDerivedToken|2xx->4xx|$.IssuedToken
Issue-Key: cognito-idp|GetDerivedToken|2xx->4xx|$.IssuedTokenType
Issue-Key: cognito-idp|GetDerivedToken|2xx->4xx|$.TokenType
Issue-Key: cognito-idp|GetDerivedToken|2xx->4xx|status
Issue-Key: cognito-idp|GetDerivedToken|4xx->4xx|$.__type
Issue-Key: cognito-idp|GetDerivedToken|4xx->4xx|$.message
Issue-Key: cognito-idp|GetDerivedToken|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|GetDerivedToken|4xx->4xx|status
Issue-Key: cognito-idp|GetDerivedToken|2xx->4xx|$.Scopes
Issue-Key: cognito-idp|UpdateUserPoolClient|2xx->2xx|$.UserPoolClient.ExplicitAuthFlows[*]
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5b411c503ca19d77b54204d59fa91b59c7bbfe7d

# cognito-idp: GetDerivedToken token exchange is unreachable behind an auth refusal

> _Note: this issue was identified against the code base at commit `5b411c503ca19d77b54204d59fa91b59c7bbfe7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDerivedToken

## Description
Four causes on the token-exchange surface: GetDerivedToken never reaches its own logic — every call is turned away by a transport-level auth refusal — and the app client's ExplicitAuthFlows come back in the wrong order.

Cause 1 of 4: GetDerivedToken refuses a valid exchange with HTTP 403 instead of issuing a token.
AWS: Smithy GetDerivedTokenResponse requires IssuedToken (TokenModelType, @pattern ^[A-Za-z0-9-_=.]+$, sensitive), IssuedTokenType (enum) and TokenType (enum), plus ExpiresIn (integer, default 0). When the app client permits the token-exchange flow, the call answers HTTP 200 with IssuedTokenType 'ACCESS_TOKEN' and TokenType 'Bearer'; IssuedToken and ExpiresIn are shaped values, not fixed ones.
Emulator: answers HTTP 403 with __type 'AccessDenied' and the message 'Sign the request with the emulator credentials'; the whole response body is absent.
Why: the request was signed and every other cognito-idp operation in the same fixture is accepted, so this is the emulator's own gate refusing one operation rather than a credential problem. No client can obtain a derived token at all.
Fix: GetDerivedToken's handler/auth wiring in cognito-idp — the operation must be served under the same signing path as the rest of the service.
Traces: derived-token-requires-token-exchange-flow#task#8.

Cause 2 of 4: the same refusal masks the modelled NotAuthorizedException when the flow is not permitted.
AWS: Smithy GetDerivedToken models NotAuthorizedException. When the app client's ExplicitAuthFlows do not include ALLOW_TOKEN_EXCHANGE_IMPERSONATION, the call is refused with HTTP 400, __type 'NotAuthorizedException', an x-amzn-errortype header and the message 'User pool client does not support ALLOW_TOKEN_EXCHANGE_IMPERSONATION authentication flow' — fixed text naming the flow the client lacks.
Emulator: HTTP 403, __type 'AccessDenied', message 'Sign the request with the emulator credentials', no x-amzn-errortype header.
Why: a client cannot tell a misconfigured app client (fix ExplicitAuthFlows) from a credentials problem (re-sign), and 403/AccessDenied is not a shape any Cognito SDK error mapper recognises.
Fix: as cause 1, plus the ExplicitAuthFlows precondition check in GetDerivedToken's handler.
Traces: derived-token-requires-token-exchange-flow#task#6, #task#12, #task#13.

Cause 3 of 4: the scoped exchange is refused the same way.
AWS: with Scopes requested, the 200 response additionally echoes Scopes (ScopeListType, length 0..50) — here ['aws.cognito.signin.user.admin'] — alongside IssuedToken/IssuedTokenType 'ACCESS_TOKEN'/TokenType 'Bearer'/ExpiresIn.
Emulator: HTTP 403 as above; Scopes and the whole payload are absent.
Why: scope-down token exchange, the main reason to call this operation, cannot be performed or observed.
Fix: as cause 1.
Traces: derived-token-requires-token-exchange-flow#task#11.

Cause 4 of 4: UpdateUserPoolClient returns ExplicitAuthFlows in a different order than it was given.
AWS: recorded behavior only — UserPoolClient.ExplicitAuthFlows is a list and the response preserves the request's ordering, so the element that was sent second (ALLOW_TOKEN_EXCHANGE_IMPERSONATION) is second in the response and ALLOW_REFRESH_TOKEN_AUTH third.
Emulator: returns them transposed — ALLOW_REFRESH_TOKEN_AUTH at index 1 and ALLOW_TOKEN_EXCHANGE_IMPERSONATION at index 2.
Why: a client that round-trips the client configuration (read, modify, write) or asserts on a positional element sees a list that does not match what it submitted, and config-drift comparisons report a spurious difference on every reconcile.
Fix: UpdateUserPoolClient's handler/state — store and serialise ExplicitAuthFlows in request order rather than a normalised/sorted order.
Traces: derived-token-requires-token-exchange-flow#task#7, #task#10.

## Evidence
Replay of trace set simparity-wire-aws-v1:
- GetDerivedToken (derived-token-requires-token-exchange-flow#task#8): expected 200, got 403; $.IssuedToken, $.IssuedTokenType (expected 'ACCESS_TOKEN'), $.TokenType (expected 'Bearer') and $.ExpiresIn all missing.
- GetDerivedToken (…#task#6, 3 affected steps): expected 400, got 403; $.__type expected 'NotAuthorizedException', got 'AccessDenied'; $.message expected 'User pool client does not support ALLOW_TOKEN_EXCHANGE_IMPERSONATION authentication flow', got 'Sign the request with the emulator credentials'; $headers.x-amzn-errortype missing.
- GetDerivedToken (…#task#11): expected 200, got 403; $.Scopes missing (expected ['aws.cognito.signin.user.admin']) along with the whole token payload.
- UpdateUserPoolClient (…#task#7, 2 affected steps): $.UserPoolClient.ExplicitAuthFlows[1] expected 'ALLOW_TOKEN_EXCHANGE_IMPERSONATION', got 'ALLOW_REFRESH_TOKEN_AUTH'; [2] expected 'ALLOW_REFRESH_TOKEN_AUTH', got 'ALLOW_TOKEN_EXCHANGE_IMPERSONATION'.
Smithy: GetDerivedToken output requires IssuedToken/IssuedTokenType/TokenType and models NotAuthorizedException (403 in the model, 400 in the recording for this condition) and OperationNotEnabledException; ForbiddenException/AccessDenied is not the classification the recording shows.

## Steps to Reproduce
1. Replay fixture derived-token-requires-token-exchange-flow. Step task#8 performs a permitted GetDerivedToken exchange and must answer 200 with IssuedTokenType 'ACCESS_TOKEN' and TokenType 'Bearer'; the emulator answers 403 'Sign the request with the emulator credentials'.
2. Steps task#6/task#12/task#13 call GetDerivedToken while the app client lacks ALLOW_TOKEN_EXCHANGE_IMPERSONATION and must answer 400 NotAuthorizedException with the flow-not-supported message.
3. Step task#11 requests Scopes and must echo them in the 200 response.
4. Steps task#7/task#10 call UpdateUserPoolClient with ExplicitAuthFlows and compare the returned ordering with the request's.
