Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity__cognito-idp__sts.basic-flow-open-id-token-refused-for-a-login-with-a-forged-signature
Issue-Key: cognito-identity__cognito-idp__sts.basic-flow-open-id-token-refused-for-a-login-with-a-forged-signature|_refused_with#29|AssertionError|raise AssertionError(f"expected a refusal, the call answered {got!r}")
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# cognito-identity GetOpenIdToken mints a token for a login whose provider JWT carries a forged signature

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIdToken

## Description
Cause 1 of 1 — GetOpenIdToken accepts a Logins entry whose user-pool JWT does not verify against the provider's keys.
AWS: in the basic (classic) flow, Cognito Identity validates each Logins token against its provider before it mints an OpenID token; a user-pool JWT whose signature has been tampered with is refused (NotAuthorizedException, HTTP 400) and no token or identity is returned. Recorded behavior only (token validation is not expressed in the Smithy model).
Emulator: the call answers HTTP 200 with an IdentityId and a signed Token for the forged login.
Why: any party who can read one legitimate JWT body can re-sign it with a key of their own and obtain an OpenID token, and from there AssumeRoleWithWebIdentity credentials for the pool's authenticated role; the signature check that is the only thing standing between an untrusted client and the pool's role is absent.
Fix: cognito-identity's GetOpenIdToken handler — validation of each Logins entry (signature/issuer verification against the named provider) before an identity is resolved or a token minted.
Traces: cognito-identity__cognito-idp__sts.basic-flow-open-id-token-refused-for-a-login-with-a-forged-signature

## Evidence
AssertionError: expected a refusal, the call answered {'IdentityId': 'us-west-2:<uuid>', 'Token': '[REDACTED:signed-token]', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}} — the check supplied a user-pool id token whose signature had been replaced.

## Steps to Reproduce
1. Create a user pool + app client and an identity pool trusting it; sign a user in to obtain a legitimate id token.
2. Re-sign (or corrupt the signature segment of) that JWT and call GetOpenIdToken(IdentityId=<id>, Logins={'cognito-idp.<region>.amazonaws.com/<pool-id>': <forged jwt>}).
3. Observe HTTP 200 with IdentityId and Token; AWS refuses the call.
