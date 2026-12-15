Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access|run#25|AssertionError|assert issuer == f"https://{provider}", (
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: dd377f1c4e8ddc42c477903ebf517ea29d0fbc68

# cognito-identity: the ID token minted for a user-pool login carries iss = the emulator's own listener authority (https://127.0.0.1:<port>/<poolId>) instead of the pool's cognito-idp.<region>.<domain>/<poolId> issuer, so the CFN principal-tag tenant-scoping scenario can never be graded

> _Note: this issue was identified against the code base at commit `dd377f1c4e8ddc42c477903ebf517ea29d0fbc68`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AdminInitiateAuth

## Description
Cause 1 of 1: the `iss` claim of the ID token the emulator mints for a user-pool authentication is the emulator's bare serving authority (scheme + host + listener port) with the user pool id as the path, instead of the user pool's token issuer whose host is `cognito-idp.<region>.<domain>`. Failing check ids for this cause: cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access.

AWS: a user pool's token issuer is `https://cognito-idp.<region>.<domain>/<userPoolId>`, and that exact string is the `iss` claim of every ID token the pool issues and is also the pool's ProviderName, i.e. the key a Cognito Identity pool's Logins map must use. Smithy (cognito-identity model): CognitoIdentityProvider$ProviderName is documented as "The provider name for an Amazon Cognito user pool. For example, cognito-idp.us-east-1.amazonaws.com/us-east-1_123456789" — so the identity-pool provider identity and the token's issuer are the same `cognito-idp.<region>.<domain>/<userPoolId>` string. The claim set inside the JWS itself is recorded behavior only: the recording shows an ID token whose `iss` is `https://` + that provider name, with the `cognito-idp.` label first, the request's region second, at least one further non-empty domain label, path exactly `/<userPoolId>`, no query and no fragment. No HTTP status or error code is involved — the auth call succeeds and the minted claim is wrong.

Emulator: the authentication call succeeds and returns an ID token whose `iss` is the emulator's own listener authority with the pool id appended, e.g. `https://127.0.0.1:45563/us-west-2_1f77d0e46`, while the identity pool's own ProviderName output is the correct `cognito-idp.us-west-2.amazonaws.com/us-west-2_1f77d0e46`. The two therefore disagree. The host and port shown are per-run values and are not the requirement; the violated requirement is the FORM of the authority — it carries no `cognito-idp` label and no region label at all, and the path is the only part that matches.

Why: `iss` is what identifies the pool to every consumer. A client that takes the issuer off the token and uses it as the Logins key for cognito-identity GetId / GetCredentialsForIdentity builds a key that cannot match the pool's documented ProviderName, and a client that derives `{iss}/.well-known/openid-configuration` or `{iss}/.well-known/jwks.json` from it points at the emulator's bare endpoint rather than at a pool issuer. In this check the mismatch is read before any vending happens, so the entire downstream scenario — a CFN-deployed AWS::Cognito::IdentityPoolPrincipalTag mapping `custom:tenant` into a session tag, the tenant tag alone scoping which tenant's S3 objects the vended credentials may read, cross-tenant reads refused with AccessDenied, an in-place PrincipalTags-only change set moving enforcement to the new tag key without replacing the pool, and UseDefaults=true replacing the supplied map with the default {"client":"aud","username":"sub"} — is never exercised.

Fix: the token-issuance component that computes the `iss` claim for user-pool ID/access tokens must publish the pool's issuer in the `cognito-idp.<region>.<domain>/<userPoolId>` form on an address the emulator actually serves, instead of echoing the listener authority the request arrived on; the issuer/Logins-key identity used by cognito-identity (GetId, GetPrincipalTagAttributeMap, GetCredentialsForIdentity) must agree with the value stamped into the token.

Related open issues that do NOT carry this check's key: 20261125T095227Z-cognito-identity-cognito-idp-the-id-token-admininitiateauth.md (same shape of defect, but filed under the cognito-identity__cognito-idp heading and keyed to the token-mapping check), 20261125T015700Z-cognito-idp-reopens-the-token-issuer-the-emulator-stamps-into.md and 20261122T054242Z-cognito-idp-3-net-new-causes-id-token.md (cognito-idp heading). None of them covers this check, which is listed under the cognito-identity heading and is not marked OWNED.

Traces: cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access (assertion at check line 125, immediately after the ADMIN_USER_PASSWORD_AUTH authentication that mints the ID token).

## Evidence
Check cognito-identity.deploy-cognito-identity-3-cfn-principal-tag-governs-tenant-access, mismatch:
```
File "check_cognito_identity_deploy_cognito_identity_3_cfn_principal_tag_governs_tenant_access.py", line 125, in run
  assert issuer == f"https://{provider}", (
AssertionError: the ID token issuer 'https://127.0.0.1:45563/us-west-2_1f77d0e46' is not the pool's ProviderName 'cognito-idp.us-west-2.amazonaws.com/us-west-2_1f77d0e46'
```
Expected: the ID token's `iss` claim equals `https://` + the user pool's ProviderName, i.e. `https://cognito-idp.<region>.<domain>/<userPoolId>` — fixed text: the scheme `https://`, the leading host label `cognito-idp`, the trailing `/` + pool id path form; values taken from the request/state: the region, the issuer domain, and the user pool id.
Actual: `iss` = `https://<emulator-listener-host>:<port>/<userPoolId>` (observed `https://127.0.0.1:45563/us-west-2_1f77d0e46`). The host and port are per-run values; the defect is that the authority contains neither a `cognito-idp` label nor a region label, so it can never equal the pool's ProviderName the same stack reports in its ProviderName output.
Consequence in the same check: the assertion is the first read of the minted token, so everything after it — GetId per tenant with Logins keyed by the provider name, the principal-tag-scoped S3 reads, the AccessDenied refusals for cross-tenant / unmapped-tag prefixes, the non-replacing PrincipalTags-only change set, and the UseDefaults=true default-map swap — is never reached.

## Steps to Reproduce
1. Deploy a CloudFormation stack containing an AWS::Cognito::UserPool, an AWS::Cognito::UserPoolClient allowing ADMIN_USER_PASSWORD_AUTH, an AWS::Cognito::IdentityPool federated to that user pool, and an AWS::Cognito::IdentityPoolPrincipalTag with PrincipalTags {tenant: 'custom:tenant'}, UseDefaults=false.
2. Read the stack output for the user pool's ProviderName — it is `cognito-idp.<region>.amazonaws.com/<userPoolId>`.
3. cognito-idp: AdminCreateUser(MessageAction='SUPPRESS', UserAttributes=[{Name:'custom:tenant',Value:'tenant-a'}]), AdminSetUserPassword(Permanent=True), then AdminInitiateAuth(AuthFlow='ADMIN_USER_PASSWORD_AUTH').
4. base64url-decode the payload of AuthenticationResult.IdToken and read the `iss` claim.
5. Expected `iss` == 'https://' + the ProviderName from step 2; observed the emulator's own listener authority with the pool id as path, e.g. 'https://127.0.0.1:<port>/<userPoolId>'.
6. Consequence: using that `iss` as the cognito-identity Logins key, or deriving {iss}/.well-known/openid-configuration from it, cannot match the pool's ProviderName, so no principal-tag / role-mapping scenario built on a federated user-pool login can be driven.
