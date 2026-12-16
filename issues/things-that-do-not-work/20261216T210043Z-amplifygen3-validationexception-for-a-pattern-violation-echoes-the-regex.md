Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amplifygen3.identity-provider-plain-http-issuer-rejected
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3.identity-provider-plain-http-issuer-rejected|run#28|AssertionError|assert msg == (
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# ValidationException for a @pattern violation echoes the regex with its ^…$ anchors (PutIdentityProviderConfig OidcConfig.IssuerUrl)

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutIdentityProviderConfig

## Description
Cause 1 of 1: the constraint-violation message the emulator emits for a @pattern violation renders the modeled regex verbatim, including the leading `^` and trailing `$` anchors, where AWS renders the pattern with those anchors removed.

AWS: Smithy model services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json — PutIdentityProviderConfig input member IdentityProviderConfig -> IdentityProviderConfigRequest union member Oidc -> OidcConfig.IssuerUrl carries @pattern "^https://.*$" (@length 8..2048, @required); the operation models ValidationException (HTTP 400). Recorded behavior: AWS refuses a plain-http issuer with HTTP 400, Error.Code `ValidationException`, and Error.Message
  1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern without anchors>
Fixed text of that message: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts taken from the request and the model: <value> is the rejected member value from the request (here the http:// issuer URL), <member path> is the lowerCamel input path of the offending member (`identityProviderConfig.oidc.issuerUrl`), and <pattern> is the member's modeled @pattern rendered WITHOUT its `^` and `$` anchors — i.e. `https://.*` for this member. Never the one recording's host, region or pool id, which only fill <value>.

Emulator: status 400 and code `ValidationException` are correct, and the member path and value are correct, but the trailing pattern is emitted as `^https://.*$`, so the message reads "... Member must satisfy regular expression pattern: ^https://.*$" instead of "... Member must satisfy regular expression pattern: https://.*".

Why: a client (or a test/retry policy) that matches on AWS's constraint message — or that re-uses the echoed pattern to re-validate input locally — sees a pattern string AWS never emits. Because the anchor rendering is done by the shared constraint validator, every @pattern-constrained member of this service (and of any service sharing that validator) reports a pattern AWS would report unanchored, so the divergence is not limited to IssuerUrl.

Fix: the shared request-validation stage that formats constraint violations into the ValidationException message (the deserialize -> validate -> handle walk documented in the op scaffold, which refuses modeled constraints before the handler runs), not the PutIdentityProviderConfig handler itself: strip a leading `^` and a trailing `$` from the modeled pattern when interpolating it into "Member must satisfy regular expression pattern: <pattern>".

Traces: failing check amplifygen3.identity-provider-plain-http-issuer-rejected. Handler/scaffold for the operation: services/service-com-amazonaws-amplifygen3-omega/src/ops/put_identity_provider_config.rs lines 154-172 (handle is a stub, but the refusal under test is produced before it, by the centralized validator described at lines 166-170).

## Evidence
Check: amplifygen3.identity-provider-plain-http-issuer-rejected (verdict: mismatch).

Request: PUT /apps/{AppName}/identity-provider-config with IdentityProviderConfig={"Oidc": {"ClientId": ..., "ClientSecret": ..., "IssuerUrl": "http://cognito-idp.<region>.amazonaws.com/<poolId>"}}.

Expected (AWS): HTTP 400, Error.Code=ValidationException, Error.Message=
  "1 validation error detected: Value 'http://cognito-idp.<region>.amazonaws.com/<poolId>' at 'identityProviderConfig.oidc.issuerUrl' failed to satisfy constraint: Member must satisfy regular expression pattern: https://.*"

Actual (emulator): HTTP 400, Error.Code=ValidationException, Error.Message=
  "1 validation error detected: Value 'http://cognito-idp.us-west-2.amazonaws.com/us-west-2_ce15c41ed' at 'identityProviderConfig.oidc.issuerUrl' failed to satisfy constraint: Member must satisfy regular expression pattern: ^https://.*$"

Assertion raised by the check:
  AssertionError: a plain http issuer was refused with message "1 validation error detected: Value 'http://cognito-idp.us-west-2.amazonaws.com/us-west-2_ce15c41ed' at 'identityProviderConfig.oidc.issuerUrl' failed to satisfy constraint: Member must satisfy regular expression pattern: ^https://.*$"

The only divergence is the trailing pattern token: `^https://.*$` (emulator) vs `https://.*` (AWS). The region and user-pool id inside the quoted value are per-run and are not part of the requirement.

## Steps to Reproduce
1. Create an IAM role trusted by amplifygen3.amazonaws.com, a Cognito user pool with a domain, and a user-pool client (as the check does).
2. CreateApp with an AppName and two DefaultEnvironmentsConfiguration entries (PRODUCTION, PREVIEW) using that role.
3. Call PutIdentityProviderConfig(AppName=<app>, IdentityProviderName='PoolSignIn', IdentityProviderConfig={'Oidc': {'ClientId': <clientId>, 'ClientSecret': <secret>, 'IssuerUrl': 'http://cognito-idp.<region>.amazonaws.com/<poolId>'}}) — note the plain http scheme, which violates OidcConfig.IssuerUrl's @pattern.
4. Read Error.Code and Error.Message from the refusal. Code is ValidationException (correct); the message's trailing pattern is '^https://.*$' where AWS emits 'https://.*'.
5. Equivalent repro for any @pattern member: send a value violating OidcConfig.AuthorizationEndpoint or TokenEndpoint (also '^https://.*$') and observe the same anchored rendering.
