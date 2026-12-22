Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity.get-open-id-token-jwt-structure cognito-identity.deep-cognito-identity-2-oidc-token-integrity-sts-detects-one-byte-tamper cognito-identity.get-open-id-token-for-developer-identity-without-the-developer-login-rejected cognito-identity.get-credentials-for-identity-once-its-user-pool-provider-is-removed-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity.get-open-id-token-jwt-structure|run#14|AssertionError|assert "cognito-identity" in claims["iss"], f"unexpected iss claim: {claims.get('iss')}"
Issue-Key: cognito-identity.deep-cognito-identity-2-oidc-token-integrity-sts-detects-one-byte-tamper|_assert_global_issuer#28|AssertionError|assert (parts is not None and parts.scheme == "https" and labels[0] == ISSUER_LABEL
Issue-Key: cognito-identity.get-open-id-token-for-developer-identity-without-the-developer-login-rejected|run#23|AssertionError|assert issuer.scheme == "https" and issuer.hostname.split(".")[0] == "cognito-identity", (
Issue-Key: cognito-identity.get-credentials-for-identity-once-its-user-pool-provider-is-removed-rejected|_grade_credentials#22|AssertionError|assert re.fullmatch(r"ASIA[A-Z0-9]{16}", creds.get("AccessKeyId", "")), (
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: acb467a105dae11a16caddae6cffe5ca41632815

# cognito-identity: 2 net-new root causes — OIDC tokens carry iss = the emulator's own listener authority instead of the global cognito-identity issuer, and GetCredentialsForIdentity vends a non-STS AccessKeyId

> _Note: this issue was identified against the code base at commit `acb467a105dae11a16caddae6cffe5ca41632815`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIdToken

## Description
Two distinct net-new root causes in the cognito-identity emulator, both reached through the token/credential vending path. Both must be closed before this issue is submitted.

=== Cause 1 of 2: the `iss` claim of every OpenID token this service mints is the emulator's own listener authority, not the partition-global Cognito Identity issuer ===
Failing checks: cognito-identity.get-open-id-token-jwt-structure, cognito-identity.deep-cognito-identity-2-oidc-token-integrity-sts-detects-one-byte-tamper, cognito-identity.get-open-id-token-for-developer-identity-without-the-developer-login-rejected

AWS: Smithy: GetOpenIdToken -> GetOpenIdTokenResponse.Token (target OIDCToken, @sensitive); GetOpenIdTokenForDeveloperIdentity -> GetOpenIdTokenForDeveloperIdentityResponse.Token (same target). The model types the member as an opaque string and says nothing about its claims, so the claim contract is recorded behavior only: the recordings show the returned value is a 3-segment JWS whose payload `iss` is the partition-global Cognito Identity issuer — scheme `https`, host whose FIRST DNS label is `cognito-identity` followed by the partition's own domain, and NO path, query or fragment. The issuer is partition-global, not regional: the request's region does NOT appear as a host label (the regional identity pool travels in a separate claim, and the pool id itself is carried in `aud`). The host's domain suffix is the target partition's domain and is therefore environment-derived, not a literal; the requirement is the shape `https://cognito-identity.<partition-domain>` with no path. Consequently a relying party (sts:AssumeRoleWithWebIdentity against a trust policy whose Federated principal is `cognito-identity.amazonaws.com`) can match the token's issuer to that principal.

Emulator: the payload's `iss` is the bare listener address the client happened to dial — `https://127.0.0.1:<port>` (observed e.g. `https://127.0.0.1:34785`, `https://127.0.0.1:33801`, `https://127.0.0.1:40311`; the host/port are per-run values and are NOT part of the requirement). The first host label is an IP literal rather than the `cognito-identity` service label, so none of the three structural requirements hold. The same wrong value appears for both GetOpenIdToken and GetOpenIdTokenForDeveloperIdentity, which is why this is one cause and not two: the token builder derives `iss` from the inbound request authority instead of from the service's fixed issuer identity.

Why: a client that validates the token the way AWS's own consumers do — checking `iss` against the Cognito Identity issuer, or fetching that issuer's OpenID discovery document — rejects every token the emulator mints. Federation to STS through a `cognito-identity.amazonaws.com` Federated trust principal cannot be modelled at all, and any OIDC library configured for the real issuer fails before it ever looks at the signature. The token is also no longer portable across the region label, since it now encodes the caller's dial address.

Fix: the OIDC token builder/serializer shared by the GetOpenIdToken and GetOpenIdTokenForDeveloperIdentity handlers — it must emit a fixed service issuer (`https://cognito-identity.<domain>`, no path/query/fragment, no region label) rather than reflecting the inbound request's Host/authority.

Related open issue (does NOT cover these checks): 20261222T141738Z-cognito-identity-sts-cognito-identity-the-oidc-token-getopenidtokenfordeveloperidentity-mints-carries.md carries the same symptom under the cognito-identity__sts heading; it owns only that check's replay key, so the three cognito-identity checks above are filed here.

=== Cause 2 of 2: GetCredentialsForIdentity vends a Credentials.AccessKeyId that is not an STS temporary-credential key id ===
Failing check: cognito-identity.get-credentials-for-identity-once-its-user-pool-provider-is-removed-rejected

AWS: Smithy: GetCredentialsForIdentity -> GetCredentialsForIdentityResponse.Credentials (shape Credentials, members AccessKeyId/SecretKey/SessionToken/Expiration). The model places no pattern on AccessKeyId, so the format is recorded behavior only: the credentials are STS temporary credentials, and their AccessKeyId is a 20-character temporary-credential key id — the `ASIA` class prefix followed by 16 uppercase-alphanumeric characters (`ASIA[A-Z0-9]{16}`). The 16 trailing characters are per-run values and are not part of the requirement; the length and the `ASIA` class are.

Emulator: the vended Credentials.AccessKeyId is not a 20-character temporary key id and does not carry the `ASIA` class prefix (the emulator emits its own emulator-class prefix), so the check's `ASIA[A-Z0-9]{16}` full match fails on the very first, positive leg — the one where the user-pool provider is still listed and credentials are supposed to be vended normally.

Why: a client that classifies credentials by key-id prefix — anything that distinguishes long-term (`AKIA`) from temporary (`ASIA`) credentials, decides whether a SessionToken is required, or asserts on credential class in tests — misclassifies every Cognito-vended session. Tooling that validates key-id length before signing refuses the credentials outright.

Fix: the credential minting path behind the GetCredentialsForIdentity handler (the STS session vendor it delegates to) must issue a 20-character `ASIA`-class key id for the temporary session, as it already does for the Expiration/SessionToken members.

Related open issues (none owns this check's replay key): 20261125T014344Z-cognito-identity-getcredentialsforidentity-vends-a-credentials-accesskeyid-that.md, 20261204T203645Z-cognito-identity-getcredentialsforidentity-vends-credentials-accesskeyid-with-the.md and 20261209T003506Z-cognito-identity-getcredentialsforidentity-vends-a-credentials-accesskeyid-with.md report the same class of defect from other checks; this check is filed here because no open issue carries it.

## Evidence
Cause 1 — expected vs actual `iss`:
  expected: an https URL whose first host label is `cognito-identity`, followed by the partition domain, with no path/query/fragment and no region label
  actual:   `https://127.0.0.1:34785` (check get-open-id-token-jwt-structure)
            `https://127.0.0.1:33801` (check deep-cognito-identity-2-oidc-token-integrity-sts-detects-one-byte-tamper)
            `https://127.0.0.1:40311` (check get-open-id-token-for-developer-identity-without-the-developer-login-rejected)
  (the hosts and ports are per-run values; the divergence is that the first label is an IP literal rather than the `cognito-identity` service label, and that the authority is the inbound request's own)

  Replay assertions:
    check_cognito_identity_get_open_id_token_jwt_structure.py:75
      AssertionError: unexpected iss claim: https://127.0.0.1:34785
    check_cognito_identity_deep_cognito_identity_2_oidc_token_integrity_sts_detects_one_byte_tamper.py:43
      AssertionError: iss must be the global https://cognito-identity.<domain> issuer, got 'https://127.0.0.1:33801'
    check_cognito_identity_get_open_id_token_for_developer_identity_without_the_developer_login_rejected.py:133
      AssertionError: the developer token's iss is 'https://127.0.0.1:40311', not the identity service's https issuer

Cause 2 — expected vs actual Credentials.AccessKeyId:
  expected: a 20-character STS temporary-credential key id matching `ASIA[A-Z0-9]{16}`
  actual:   a key id that is neither 20 characters nor `ASIA`-prefixed (emulator-class prefix)

  Replay assertion:
    check_cognito_identity_get_credentials_for_identity_once_its_user_pool_provider_is_removed_rejected.py:73
      assert re.fullmatch(r"ASIA[A-Z0-9]{16}", creds.get("AccessKeyId", ""))
      AssertionError: the listed provider: access key id is not a 20-character temporary key id
  The failure is on the positive leg (provider still listed), reached from run() line 160 before the removal leg is exercised, so the removal refusal itself was never graded.

## Steps to Reproduce
Cause 1:
1. CreateIdentityPool with AllowUnauthenticatedIdentities=true (and, for the developer leg, a DeveloperProviderName).
2. GetId, then GetOpenIdToken(IdentityId=<id>) — or GetOpenIdTokenForDeveloperIdentity(IdentityPoolId=<pool>, Logins={<developerProviderName>: <user>}).
3. Base64url-decode the second segment of the returned Token and read the `iss` claim.
4. Observe `iss` is `https://<emulator-host>:<port>` (an IP-literal authority equal to the endpoint the client dialed) instead of an https URL whose first host label is `cognito-identity`, with no path.

Cause 2:
1. CreateIdentityPool, SetIdentityPoolRoles with an authenticated role, and register a user-pool identity provider on the pool.
2. Obtain an identity (GetId with the user-pool ID token in Logins) while that provider is still listed.
3. Call GetCredentialsForIdentity(IdentityId=<id>, Logins={<provider>: <idToken>}).
4. Inspect Credentials.AccessKeyId: it does not full-match `ASIA[A-Z0-9]{16}` — it is not a 20-character `ASIA`-class temporary key id.
