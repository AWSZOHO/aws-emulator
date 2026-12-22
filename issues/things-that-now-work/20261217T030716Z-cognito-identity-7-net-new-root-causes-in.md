Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity.basic-flow-guest-token-redeemed-through-get-credentials-vends-the-guest-role cognito-identity.guest-token-presented-for-another-guest-identity-rejected cognito-identity.get-open-id-token-cognito-issued-login-token-rejected cognito-identity.logins-keyed-by-the-full-issuer-url-rejected-while-the-issuer-host-vends cognito-identity.get-id-with-the-pools-own-developer-token-as-a-login-rejected cognito-identity.get-open-id-token-merges-a-guest-into-the-signed-in-identity-and-returns-the-owner cognito-identity.get-credentials-for-identity-on-a-guest-with-a-held-login-vends-the-owners-authenticated-role cognito-identity.get-credentials-for-identity-once-its-user-pool-provider-is-removed-rejected cognito-identity.get-open-id-token-signature-verifies-against-issuer-jwks cognito-identity.set-identity-pool-roles-role-mapping-key-length-bound-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity.basic-flow-guest-token-redeemed-through-get-credentials-vends-the-guest-role|run#31|AssertionError|assert resource[1] == guest_role, (
Issue-Key: cognito-identity.guest-token-presented-for-another-guest-identity-rejected|_vend#14|Timeout|time.sleep(pause)
Issue-Key: cognito-identity.get-open-id-token-cognito-issued-login-token-rejected|run#20|AssertionError|assert got == ("NotAuthorizedException", "Invalid login token. Can't pass in a Cognito token."), (
Issue-Key: cognito-identity.logins-keyed-by-the-full-issuer-url-rejected-while-the-issuer-host-vends|run#38|AssertionError|assert got == FULL_ISSUER_REFUSAL, (
Issue-Key: cognito-identity.get-id-with-the-pools-own-developer-token-as-a-login-rejected|_rejected#21|AssertionError|raise AssertionError(f"expected a refusal, the call returned keys {sorted(answer)!r}")
Issue-Key: cognito-identity.get-open-id-token-merges-a-guest-into-the-signed-in-identity-and-returns-the-owner|run#20|AssertionError|assert merged["IdentityId"] == owner_id, (
Issue-Key: cognito-identity.get-credentials-for-identity-on-a-guest-with-a-held-login-vends-the-owners-authenticated-role|run#20|AssertionError|assert merged["IdentityId"] == owner, (
Issue-Key: cognito-identity.get-credentials-for-identity-once-its-user-pool-provider-is-removed-rejected|_grade_credentials#22|AssertionError|assert re.fullmatch(r"ASIA[A-Z0-9]{16}", creds.get("AccessKeyId", "")), (
Issue-Key: cognito-identity.get-open-id-token-signature-verifies-against-issuer-jwks|run#13|PublishedUrlRejected|discovery = _get_json(ctx, ctx.endpoint_url(issuer) + "/.well-known/openid-configuration")
Issue-Key: cognito-identity.set-identity-pool-roles-role-mapping-key-length-bound-rejected|run#15|AssertionError|assert code == "ValidationException", f"a {len(key)}-character key was refused with {code!r}: {message!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: 3788fd3a40633bb321950c4849a397654842048a

# cognito-identity: 7 net-new root causes in Logins handling — pool-issued tokens are treated as authenticated logins and not refused, guest identities are not absorbed by the login's owner, vended key ids are not ASIA, the token issuer publishes no reachable JWKS, and RoleMappings key-length refusals are misclassified

> _Note: this issue was identified against the code base at commit `3788fd3a40633bb321950c4849a397654842048a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Resolution note: causes 1, 2, 3, 4, 6 and 7 are fixed and their replay keys pass. Cause 5 (`Credentials.AccessKeyId` is not an `ASIA…` key id) is NOT fixed here and its key — `cognito-identity.get-credentials-for-identity-once-its-user-pool-provider-is-removed-rejected` — still fails: the key id is minted by the read-only credential store (`vendor/server/src/aws_credentials.rs`, which prefixes `EMULATOR` deliberately, with `CredentialKind` sealed in `vendor/server/src/credential_store.rs`), so no service crate can mint one of that class. That cause is owned by the open issue `20261125T014344Z-cognito-identity-getcredentialsforidentity-vends-a-credentials-accesskeyid-that.md`, which is filed for this same shared minting path._

## Operation
GetCredentialsForIdentity

## Description
This issue bundles 7 net-new root causes in cognito-identity's handling of the Logins map, identity resolution and credential vending. Each cause is numbered and carries its own failing check ids; all seven must be closed before submitting. (Open issue 20261029T230931Z-cognito-identity-identity-merge-and-login-list-state.md describes merge/login bookkeeping from the wire corpus and open issues 20261125T014344Z / 20261204T203645Z / 20261209T003506Z describe EMULATOR-prefixed key ids on other paths — none of them covers the checks listed here, which are not marked owned by the replay.)

Cause 1 of 7: a pool-issued GetOpenIdToken token presented back in Logins is treated as an AUTHENTICATED login.
AWS: a basic-flow token the pool itself minted for an unauthenticated (guest) identity, presented to GetCredentialsForIdentity under its issuer key, still vends the pool's "unauthenticated" role — the identity's amr stays unauthenticated, so the Roles map's unauthenticated entry is selected. A pool that has only the unauthenticated role configured therefore vends successfully (Smithy: GetCredentialsForIdentity, Logins target LoginsMap, errors include InvalidIdentityPoolConfigurationException for a pool with no usable role).
Emulator: the same token selects the AUTHENTICATED role. With both roles configured the session assumes the authenticated role; with only the unauthenticated role configured the call is refused InvalidIdentityPoolConfigurationException on every attempt, so a client retrying that code (the documented propagation signal) never succeeds — the check exhausted its retry budget and timed out.
Why: a guest session is granted the authenticated role's permissions — a privilege escalation across the exact boundary an identity pool exists to draw — or, on a guest-only pool, guests can obtain no credentials at all.
Fix: the role-selection step of the GetCredentialsForIdentity handler — a Logins entry whose token the pool itself issued must not promote the identity to authenticated.
Traces: cognito-identity.basic-flow-guest-token-redeemed-through-get-credentials-vends-the-guest-role, cognito-identity.guest-token-presented-for-another-guest-identity-rejected.

Cause 2 of 7: a Cognito-issued token in Logins is refused with the wrong message.
AWS: presenting a token the pool itself minted as a Logins value to GetOpenIdToken — whether keyed by the bare issuer host or by the full issuer URL including the scheme — is refused 403 NotAuthorizedException with the message "Invalid login token. Can't pass in a Cognito token." (Smithy: GetOpenIdToken error NotAuthorizedException, httpError 403; the message is recorded behavior). The whole message is fixed text, with no values taken from the request.
Emulator: the same calls are refused NotAuthorizedException but with the wrong message — "Logins don't match. Please include at least one valid login for this identity or identity pool." when the token is keyed by the issuer host, and "Token is not from a supported provider of this identity pool." when it is keyed by the full iss URL.
Why: the status and code are right but the message names a different fault, so a client (or a human reading a log) is told its login list is incomplete or its provider is unregistered when the real fault is that a Cognito token may never be used as a login — and message-matching clients branch wrongly.
Fix: the login-classification step shared by GetOpenIdToken/GetCredentialsForIdentity — recognise a pool-issued token under any issuer-derived key and emit the Cognito-token message.
Traces: cognito-identity.get-open-id-token-cognito-issued-login-token-rejected, cognito-identity.logins-keyed-by-the-full-issuer-url-rejected-while-the-issuer-host-vends.

Cause 3 of 7: GetId accepts the pool's own developer token as a login.
AWS: GetId with a Logins entry whose value is a token the pool itself issued for a developer identity is REFUSED — the call returns an error, never an IdentityId (Smithy: GetId errors include NotAuthorizedException 403 and InvalidParameterException 400; recorded behavior is a refusal).
Emulator: the call succeeds and returns an IdentityId (the response carried keys ['IdentityId','ResponseMetadata']).
Why: a pool-issued token is accepted as proof of a federated login, so a caller holding any token the pool ever minted can mint or claim identities that the provider never authenticated.
Fix: the GetId handler's Logins validation — reject pool-issued tokens before resolving an identity.
Traces: cognito-identity.get-id-with-the-pools-own-developer-token-as-a-login-rejected.

Cause 4 of 7: a login presented on a guest identity is not absorbed by the identity that already holds that login.
AWS: when a login is already linked to an identity and the same login is presented with a different (guest) IdentityId, Cognito MERGES the guest into the owning identity: GetOpenIdToken and GetCredentialsForIdentity answer with the OWNER's IdentityId (not the id passed in), and the credentials are the owner's authenticated-role session (recorded behavior; the model only says the response carries IdentityId).
Emulator: both operations answer with the IdentityId that was passed in, so no merge happens and the guest keeps a separate identity while the owner's link is ignored.
Why: a client that signs a user in from a device that already had a guest identity ends up with two identities for one user; the guest id never gains the user's authenticated role, and per-identity data stored under the owner's id is unreachable.
Fix: the identity-resolution step shared by GetId/GetOpenIdToken/GetCredentialsForIdentity and the identity state that records login ownership.
Traces: cognito-identity.get-open-id-token-merges-a-guest-into-the-signed-in-identity-and-returns-the-owner, cognito-identity.get-credentials-for-identity-on-a-guest-with-a-held-login-vends-the-owners-authenticated-role.

Cause 5 of 7: Credentials.AccessKeyId is not an STS temporary-credential key id.
AWS: GetCredentialsForIdentity returns an STS session, so Credentials.AccessKeyId is a 20-character temporary key id matching ASIA[A-Z0-9]{16} (Smithy: GetCredentialsForIdentity output Credentials.AccessKeyId, a string; the ASIA class is recorded behavior).
Emulator: the vended AccessKeyId does not match that form (the replay reports "access key id is not a 20-character temporary key id" for a user-pool login on a listed provider).
Why: SDKs and policy code that classify credentials by key-id prefix treat the session as long-lived IAM user credentials, and any downstream signing or logging that asserts the ASIA class rejects it.
Fix: the credential minting the GetCredentialsForIdentity handler delegates to (the STS session factory), so that the key id is generated in the temporary-credential class. Related open issues already filed for other call paths: 20261125T014344Z, 20261204T203645Z, 20261209T003506Z.
Traces: cognito-identity.get-credentials-for-identity-once-its-user-pool-provider-is-removed-rejected.

Cause 6 of 7: the OpenID token's issuer publishes no OIDC discovery document or JWKS reachable from the emulator.
AWS: the token GetOpenIdToken mints carries an iss claim whose host serves /.well-known/openid-configuration, that document names the same issuer, and its jwks_uri publishes the RSA key whose kid signs the token, so the RS512 signature verifies against a published key (recorded behavior; the model only declares Token as an OIDCToken string).
Emulator: iss is the public AWS hostname https://cognito-identity.amazonaws.com, which is not one of the emulator's own hosts, so the discovery fetch is refused before any request is made — the emulator announces an address other than the one it is reached on, and no discovery document or JWKS is served on its own listener.
Why: a client that validates the token offline — the whole point of the basic flow — cannot fetch the signing key, so every pool-issued token fails verification.
Fix: the GetOpenIdToken handler's issuer/claims construction plus the OIDC discovery and JWKS endpoints the pool must serve on the emulator's own listener.
Traces: cognito-identity.get-open-id-token-signature-verifies-against-issuer-jwks.

Cause 7 of 7: SetIdentityPoolRoles misclassifies an out-of-bounds RoleMappings key.
AWS: the RoleMappings map key is length-bounded at the wire at 1..2048 characters. A key of 129 or 2048 characters passes the length rule and is refused only as an unconfigured provider, with 400 InvalidParameterException and the message "(<key>) is not a valid RoleMapping ProviderName or is not a configured provider." A 2049-character key or an empty key is refused by the LENGTH rule instead, with ValidationException and the message, in fixed text: "1 validation error detected: Value '{<key>=com.amazonaws.cognito.identity.model.RoleMapping@<hash>}' at 'roleMappings' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 2048, Member must have length greater than or equal to 1]" — the key and the object hash are the only variable parts (Smithy: RoleMappingMap key IdentityProviderName @length 1..128; the 2048 wire bound and the message are recorded behavior).
Emulator: a 2049-character key is refused with InvalidParameterException and the unconfigured-provider message, i.e. the length violation is reported as a provider-configuration fault and never as ValidationException.
Why: a client cannot tell a too-long key from a key naming an unregistered provider, so a request that is malformed is retried against provider configuration instead of being fixed, and ValidationException-specific handling never fires. Related open issue 20261216T191320Z-cognito-identity-input-constraint-refusal-reports-diverge-in.md covers other members, not this map key.
Fix: SetIdentityPoolRoles input validation — apply the RoleMappings key length bound before the configured-provider lookup and raise ValidationException with the map-key constraint message.
Traces: cognito-identity.set-identity-pool-roles-role-mapping-key-length-bound-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 (cognito-identity 305/331):
- basic-flow-guest-token-redeemed-through-get-credentials-vends-the-guest-role: AssertionError "the guest token's session assumed the authenticated role, expected the pool's unauthenticated role".
- guest-token-presented-for-another-guest-identity-rejected: "Check timed out after 60.0s" — the harness's GetCredentialsForIdentity retry loop (retries only on InvalidIdentityPoolConfigurationException, 10 attempts with 2→8s backoff) never got a success for a guest identity redeeming its own pool-issued token against a pool whose Roles map holds only "unauthenticated".
- get-open-id-token-cognito-issued-login-token-rejected: got ('NotAuthorizedException', "Logins don't match. Please include at least one valid login for this identity or identity pool."), expected ('NotAuthorizedException', "Invalid login token. Can't pass in a Cognito token.").
- logins-keyed-by-the-full-issuer-url-rejected-while-the-issuer-host-vends: got ('NotAuthorizedException', 'Token is not from a supported provider of this identity pool.'), expected ('NotAuthorizedException', "Invalid login token. Can't pass in a Cognito token.").
- get-id-with-the-pools-own-developer-token-as-a-login-rejected: "expected a refusal, the call returned keys ['IdentityId', 'ResponseMetadata']".
- get-open-id-token-merges-a-guest-into-the-signed-in-identity-and-returns-the-owner: "the merge returned the identity passed in, not the identity that owns the login".
- get-credentials-for-identity-on-a-guest-with-a-held-login-vends-the-owners-authenticated-role: "the guest id with the member's login answered for the guest, not the owner".
- get-credentials-for-identity-once-its-user-pool-provider-is-removed-rejected: "the listed provider: access key id is not a 20-character temporary key id" (assertion re.fullmatch(r"ASIA[A-Z0-9]{16}", AccessKeyId)).
- get-open-id-token-signature-verifies-against-issuer-jwks: PublishedUrlRejected — "endpoint_url was given https://cognito-identity.amazonaws.com (published by the emulator or built by the check): its host is not one of the emulator's own hosts"; the token's iss claim is that host, so /.well-known/openid-configuration and jwks_uri are unreachable.
- set-identity-pool-roles-role-mapping-key-length-bound-rejected: "a 2049-character key was refused with 'InvalidParameterException': '(<key>) is not a valid RoleMapping ProviderName or is not a configured provider.'", expected code 'ValidationException' with the 'Map keys must satisfy constraint: [Member must have length less than or equal to 2048, Member must have length greater than or equal to 1]' message. Keys of 129 and 2048 characters passed.
Smithy (com.amazonaws.cognitoidentity): GetCredentialsForIdentity{IdentityId required, Logins LoginsMap 0..10, CustomRoleArn} -> {IdentityId, Credentials}, errors InvalidIdentityPoolConfigurationException 400 / NotAuthorizedException 403 / InvalidParameterException 400; GetId errors NotAuthorizedException 403, InvalidParameterException 400; GetOpenIdToken -> {IdentityId, Token: OIDCToken}; RoleMappingMap key IdentityProviderName @length 1..128, map @length 0..10.

## Steps to Reproduce
1. Create a guest-enabled pool with AllowClassicFlow, set only Roles={'unauthenticated': <role>}, GetId, GetOpenIdToken, then GetCredentialsForIdentity with Logins={<iss host>: <token>} — AWS vends the unauthenticated role; the emulator refuses InvalidIdentityPoolConfigurationException. With both roles configured it assumes the authenticated role (cognito-identity.basic-flow-guest-token-redeemed-through-get-credentials-vends-the-guest-role, cognito-identity.guest-token-presented-for-another-guest-identity-rejected).
2. Call GetOpenIdToken with Logins keyed by the token's issuer host, and again keyed by the full https:// issuer URL, and compare the refusal message (cognito-identity.get-open-id-token-cognito-issued-login-token-rejected, cognito-identity.logins-keyed-by-the-full-issuer-url-rejected-while-the-issuer-host-vends).
3. Call GetId with Logins={<developer provider token key>: <pool-issued developer token>} and observe it returns an IdentityId (cognito-identity.get-id-with-the-pools-own-developer-token-as-a-login-rejected).
4. Link a login to identity A, call GetId for a fresh guest B, then GetOpenIdToken(IdentityId=B, Logins={provider: token}) and GetCredentialsForIdentity the same way; both must answer with A (cognito-identity.get-open-id-token-merges-a-guest-into-the-signed-in-identity-and-returns-the-owner, cognito-identity.get-credentials-for-identity-on-a-guest-with-a-held-login-vends-the-owners-authenticated-role).
5. Vend credentials for a user-pool login on a listed provider and match Credentials.AccessKeyId against ASIA[A-Z0-9]{16} (cognito-identity.get-credentials-for-identity-once-its-user-pool-provider-is-removed-rejected).
6. GetOpenIdToken for a guest, read the iss claim, GET <iss>/.well-known/openid-configuration and the jwks_uri it names, and verify the RS512 signature against the key whose kid matches the token header (cognito-identity.get-open-id-token-signature-verifies-against-issuer-jwks).
7. SetIdentityPoolRoles with RoleMappings keyed by a 2049-character string, and by an empty string (parameter validation off), and compare the error code and message (cognito-identity.set-identity-pool-roles-role-mapping-key-length-bound-rejected).
