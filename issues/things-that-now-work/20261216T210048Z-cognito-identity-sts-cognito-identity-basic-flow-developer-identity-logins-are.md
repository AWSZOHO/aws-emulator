Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity__sts.basic-flow-tagged-developer-token-without-tag-session-trust-rejected cognito-identity__sts.developer-token-logins-rejected-by-get-id-yet-vend-the-authenticated-role cognito-identity__sts.open-id-token-amr-is-multi-valued-so-an-all-values-authenticated-trust-rejected cognito-identity__sts.open-id-token-for-developer-identity-refused-without-a-provider-login cognito-identity__sts.source-ip-trust-condition-rejected-in-enhanced-flow-while-basic-flow-assumes-the-role
Issue-Key: cognito-identity__sts.basic-flow-tagged-developer-token-without-tag-session-trust-rejected|run#26|AssertionError|assert denied == ("AccessDenied", "Not authorized to perform sts:AssumeRoleWithWebIdentity"), (
Issue-Key: cognito-identity__sts.developer-token-logins-rejected-by-get-id-yet-vend-the-authenticated-role|_refused#25|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {sorted(answer)!r}")
Issue-Key: cognito-identity__sts.open-id-token-amr-is-multi-valued-so-an-all-values-authenticated-trust-rejected|run#36|AssertionError|assert isinstance(token_amr, list) and sorted(token_amr) == sorted(member_amr), (
Issue-Key: cognito-identity__sts.open-id-token-for-developer-identity-refused-without-a-provider-login|_refusal#21|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: sts|AssumeRoleWithWebIdentity|AccessDenied
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# cognito-identity basic flow: developer-identity logins are not validated, the OpenID token's amr list is wrong, aws:SourceIp trust conditions never match, and the tag-session refusal names the wrong action (5 causes)

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIdTokenForDeveloperIdentity

## Description
Five net-new root causes in the Cognito Identity basic (classic) flow and the STS exchange it feeds. Note the already-open cognito-identity issues (20261210T152424Z-cognito-identity-6-net-new-root-causes-modeled..., 20261204T203645Z/20261209T003506Z GetCredentialsForIdentity EMULATOR-prefixed key) cover other causes; none of them covers any cause below.

Cause 1 of 5 — the refusal for a tagged token at a role whose trust lacks sts:TagSession names sts:TagSession instead of sts:AssumeRoleWithWebIdentity.
AWS: when the web identity token carries PrincipalTags and the role's trust policy allows only sts:AssumeRoleWithWebIdentity, STS refuses with code AccessDenied and message "Not authorized to perform sts:AssumeRoleWithWebIdentity" (the fixed text; the action named is the operation the caller invoked). The twin role whose trust also allows sts:TagSession serves the same tagged token.
Emulator: ('AccessDenied', 'Not authorized to perform sts:TagSession').
Why: the message names an action the caller never invoked, so a client reading it edits the wrong statement.
Fix: STS AssumeRoleWithWebIdentity trust-policy evaluation — the refusal message for a tag-carrying exchange.
Traces: cognito-identity__sts.basic-flow-tagged-developer-token-without-tag-session-trust-rejected

Cause 2 of 5 — GetId accepts a developer-provider login it must refuse.
AWS: GetId refuses Logins naming a developer provider that is not a configured login provider of the pool (NotAuthorizedException / InvalidParameterException per the pool's configuration) and mints no identity; only GetOpenIdTokenForDeveloperIdentity may present developer logins.
Emulator: GetId answers HTTP 200 with an IdentityId (response keys ['IdentityId','ResponseMetadata']).
Why: an unvalidated developer login mints a pool identity, so the pool's authenticated role can be reached from a request AWS rejects outright.
Fix: cognito-identity GetId handler — Logins validation against the pool's configured providers.
Traces: cognito-identity__sts.developer-token-logins-rejected-by-get-id-yet-vend-the-authenticated-role

Cause 3 of 5 — the OpenID token's amr claim lists the wrong values.
AWS: for an authenticated identity the token's amr is ["authenticated", "<provider>", "<provider>:CognitoSignIn:<identity-uuid>"] — the literal "authenticated", then the login provider's name, then that provider name joined to ":CognitoSignIn:" and the subject's uuid.
Emulator: amr is ["authenticated", "cognito-identity.amazonaws.com", "<provider>"] — it inserts cognito-identity.amazonaws.com and omits the "<provider>:CognitoSignIn:<uuid>" element entirely.
Why: role trust policies written with ForAllValues:StringLike on cognito-identity.amazonaws.com:amr (the documented way to pin a role to one provider or one signed-in user) either match nothing or match too much.
Fix: the OpenID token minting path — amr claim construction.
Traces: cognito-identity__sts.open-id-token-amr-is-multi-valued-so-an-all-values-authenticated-trust-rejected

Cause 4 of 5 — GetOpenIdTokenForDeveloperIdentity mints a token for a developer identity with no provider login.
AWS: the call is refused when the identity has no login for the developer provider named, returning an error and no token.
Emulator: HTTP 200 with IdentityId and Token.
Why: tokens are mintable for identities that were never authenticated by the developer provider, erasing the provider-login requirement.
Fix: cognito-identity GetOpenIdTokenForDeveloperIdentity handler — require an existing login for the named developer provider.
Traces: cognito-identity__sts.open-id-token-for-developer-identity-refused-without-a-provider-login

Cause 5 of 5 — a role trust condition on aws:SourceIp refuses the caller's own address in the basic flow.
AWS: a trust policy whose condition is IpAddress aws:SourceIp = <the caller's own CIDR> admits a caller sending AssumeRoleWithWebIdentity from that address (basic flow) and refuses the enhanced flow, where Cognito itself sends the request (GetCredentialsForIdentity then answers InvalidIdentityPoolConfigurationException, "Invalid identity pool configuration. Check assigned IAM roles for this pool.").
Emulator: the basic-flow AssumeRoleWithWebIdentity from the caller's own address is refused with AccessDenied, "Not authorized to perform sts:AssumeRoleWithWebIdentity" — the aws:SourceIp condition does not match the address the request actually arrives from, so the whole scenario cannot proceed.
Why: no network-conditioned trust policy can be exercised; a client cannot tell a CIDR mistake from an unbound condition key.
Fix: STS trust-policy evaluation — bind aws:SourceIp from the request's peer address for AssumeRoleWithWebIdentity.
Traces: cognito-identity__sts.source-ip-trust-condition-rejected-in-enhanced-flow-while-basic-flow-assumes-the-role

## Evidence
- basic-flow-tagged-developer-token...: AssertionError: a tagged token at a role without sts:TagSession answered ('AccessDenied', 'Not authorized to perform sts:TagSession'); expected ('AccessDenied', 'Not authorized to perform sts:AssumeRoleWithWebIdentity').
- developer-token-logins-rejected-by-get-id...: AssertionError: expected a refusal, but the call succeeded: ['IdentityId', 'ResponseMetadata'].
- open-id-token-amr-is-multi-valued...: AssertionError: the authenticated token's amr is ['authenticated', 'cognito-identity.amazonaws.com', 'cognito-idp.<region>.amazonaws.com/<pool>'], expected ['authenticated', 'cognito-idp.<region>.amazonaws.com/<pool>', 'cognito-idp.<region>.amazonaws.com/<pool>:CognitoSignIn:<uuid>'].
- open-id-token-for-developer-identity-refused-without-a-provider-login: AssertionError: the call was expected to be refused but returned {'IdentityId': ..., 'Token': '[REDACTED:signed-token]', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}.
- source-ip-trust-condition...: botocore ClientError (AccessDenied) when calling AssumeRoleWithWebIdentity: Not authorized to perform sts:AssumeRoleWithWebIdentity — raised on the basic-flow positive control from the caller's own CIDR.

## Steps to Reproduce
1. Tagged-token refusal: create a pool, two roles (one trust allowing sts:AssumeRoleWithWebIdentity only, its twin also allowing sts:TagSession); GetOpenIdTokenForDeveloperIdentity with PrincipalTags; AssumeRoleWithWebIdentity at the no-TagSession role — read the refusal message.
2. GetId: call GetId(IdentityPoolId, Logins={'accounts.<developer provider>': '<user>'}) on a pool that does not list that developer provider — observe 200.
3. amr: sign a user in through a user pool, GetOpenIdToken, and decode the token's amr claim.
4. Developer token: call GetOpenIdTokenForDeveloperIdentity for an identity that has no login with the named developer provider — observe 200.
5. SourceIp: create a role whose trust adds IpAddress aws:SourceIp = <the runner's own CIDR> and call AssumeRoleWithWebIdentity (unsigned) with the pool token — observe AccessDenied.
