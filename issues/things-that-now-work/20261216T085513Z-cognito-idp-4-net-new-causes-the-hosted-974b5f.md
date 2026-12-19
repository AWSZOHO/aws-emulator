Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.hosted-ui-authorize-with-a-near-match-of-the-listed-callback-rejected cognito-idp.oauth2-authorize-with-an-undefined-resource-server-scope-rejected cognito-idp.oauth2-revoke-with-a-wrong-client-secret-rejected-and-revokes-nothing cognito-idp.oauth2-token-refresh-grant-with-a-wrong-client-secret-rejected cognito-idp.user-attribute-verification-flow cognito-idp.verify-user-attribute-email-alias-held-by-another-user-rejected cognito-idp.verify-user-attribute-moves-email-alias-from-its-holder cognito-idp.revoke-token-in-inactive-replica-region-rejected cognito-idp.token-device-calls-outside-the-pool-region-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.hosted-ui-authorize-with-a-near-match-of-the-listed-callback-rejected|_get#13|EgressRefused|with opener.open(url, timeout=30) as resp: # customer-built AWS host
Issue-Key: cognito-idp.oauth2-authorize-with-an-undefined-resource-server-scope-rejected|_get#18|EgressRefused|with opener.open(url, timeout=30) as resp: # customer-built AWS host
Issue-Key: cognito-idp.oauth2-revoke-with-a-wrong-client-secret-rejected-and-revokes-nothing|_send#25|EgressRefused|with urllib.request.urlopen(req, timeout=30, context=tls) as resp:
Issue-Key: cognito-idp.oauth2-token-refresh-grant-with-a-wrong-client-secret-rejected|_post#24|EgressRefused|with urllib.request.urlopen(req, timeout=30, context=tls) as resp:
Issue-Key: cognito-idp.user-attribute-verification-flow|next_code#39|AssertionError|assert m.get("ok") is True, (
Issue-Key: cognito-idp.verify-user-attribute-email-alias-held-by-another-user-rejected|_read#42|AssertionError|raise AssertionError(f"encrypted code ends early at byte {pos} (needs {n})")
Issue-Key: cognito-idp.verify-user-attribute-moves-email-alias-from-its-holder|_read#42|AssertionError|raise AssertionError(f"encrypted code ends early at byte {pos} (needs {n})")
Issue-Key: cognito-idp.revoke-token-in-inactive-replica-region-rejected|_refused#25|AssertionError|raise AssertionError(f"expected a refusal, the call returned keys {sorted(answer)!r}")
Issue-Key: cognito-idp.token-device-calls-outside-the-pool-region-rejected|_refusal#20|AssertionError|raise AssertionError(f"expected the call to be refused, it succeeded with {got!r}")
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 4b1f140e5e56716ae35cc5d06e9a511154a45794

# cognito-idp: 4 net-new causes — the hosted-UI/OAuth2 prefix domain is still not an address the emulator serves, the CustomEmailSender request.code is not a decryptable Encryption SDK message, an INACTIVE replica Region accepts RevokeToken, and token-authenticated device calls are served outside the pool's Region

> _Note: this issue was identified against the code base at commit `4b1f140e5e56716ae35cc5d06e9a511154a45794`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPoolDomain

## Description
Four net-new root causes in the cognito-idp emulator, each grounded in failing behavioral checks from the replay report. None of the nine checks below is marked ALREADY FILED or OWNED by an open issue.

=== Cause 1 of 4: the pool's hosted-UI / OAuth2 prefix domain is not an address the emulator serves, so four more hosted-UI/OAuth2 refusal paths are unreachable (4 checks) ===

AWS: Smithy — CreateUserPoolDomain{Domain @length 1..63 @pattern ^[a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?$, UserPoolId, ManagedLoginVersion?, CustomDomainConfig?} -> {CloudFrontDomain, ManagedLoginVersion}; errors InvalidParameterException(400), ResourceNotFoundException(404), LimitExceededException(400), NotAuthorizedException(403). The hosted endpoints themselves are not modelled shapes — recorded behavior only. Recorded behavior: once a prefix domain exists, that one https host serves the pool's hosted-UI/OAuth2 surface, and specifically these refusal paths: (a) GET {domain}/oauth2/authorize with a NEAR MATCH of a listed callback — the same URL with an added query string, a changed path case, or the parent path — 302s to {domain}/error with error=redirect_mismatch and never to the near-match URL, while the listed URL and the same URL with only a trailing slash are sent on to {domain}/login carrying redirect_uri exactly as sent; (b) GET {domain}/oauth2/authorize asking only for a scope the pool's resource server does not define 302s to the LISTED callback with error=invalid_scope and the request's state, never to the sign-in page, while the resource server's defined scope on the same client is sent on to /login; (c) POST {domain}/oauth2/revoke with a wrong client secret is refused (HTTP 401, error invalid_client) and revokes nothing — the refresh token still mints tokens afterwards; (d) POST {domain}/oauth2/token grant_type=refresh_token with a wrong client secret is refused with HTTP 401 and error invalid_client. For an emulator the requirement is reachability first: a pool domain must be an address the emulator is reached on, and these paths must answer there with those statuses and OAuth error codes.

Emulator: the prefix domain is not served at all. Every request a client builds on the documented host <prefix>.auth.<region>.amazoncognito.com leaves the endpoint under test and is refused before anything is sent: `CapabilityNotOffered: the target serves no address for <prefix>.auth.<region>.amazoncognito.com` / `simparity.egress.EgressRefused: egress refused: '<prefix>.auth.<region>.amazoncognito.com' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on`. The <prefix> label is a per-run generated value and is not the requirement; the HOST FORM <prefix>.auth.<region>.amazoncognito.com and the fact that it is not an emulator-served address are the divergence. No HTTP status, error code or body is produced because no request reaches the emulator.

Why: a client that follows the documented path cannot reach the emulator's hosted surface at all, so none of the redirect_mismatch, invalid_scope or invalid_client refusals can be observed. Near-match callback validation (the main open-redirect guard) and client-secret authentication on /oauth2/revoke and the refresh grant are indistinguishable from a service with no OAuth2 surface, and a client's negative-path error handling is validated against nothing.

Fix: hosted-UI domain host minting and routing in the cognito-idp crate — the CreateUserPoolDomain/DescribeUserPoolDomain handlers plus the hosted-UI/OAuth2 endpoint routing (/oauth2/authorize, /login, /oauth2/token, /oauth2/revoke): a pool domain must resolve to the address the emulator is reached on, and those paths must answer there with the redirects and OAuth error codes above. Related OPEN issues describe the same host defect but carry none of the four check keys below: 20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md, 20261125T015700Z-cognito-idp-reopens-the-pool-s-hosted-ui-oauth2-domain.md, 20261117T112621Z-apigateway-cognito-identity-cognito-idp-the-pool-s.md.

Traces (check ids): cognito-idp.hosted-ui-authorize-with-a-near-match-of-the-listed-callback-rejected, cognito-idp.oauth2-authorize-with-an-undefined-resource-server-scope-rejected, cognito-idp.oauth2-revoke-with-a-wrong-client-secret-rejected-and-revokes-nothing, cognito-idp.oauth2-token-refresh-grant-with-a-wrong-client-secret-rejected.

=== Cause 2 of 4: the CustomEmailSender trigger's request.code is not a decryptable AWS Encryption SDK message, so the attribute-verification code can never be recovered (3 checks) ===

AWS: Smithy — GetUserAttributeVerificationCode{AccessToken, AttributeName, ClientMetadata?} -> {CodeDeliveryDetails}; VerifyUserAttribute{AccessToken, AttributeName, Code @length 1..2048 @pattern ^[\S]+$} -> {} with errors CodeMismatchException(400), ExpiredCodeException(400), AliasExistsException(400). The CustomEmailSender payload is not a modelled shape — recorded behavior only, documented at https://docs.aws.amazon.com/cognito/latest/developerguide/user-pool-lambda-custom-email-sender.html: when a pool has a CustomEmailSender Lambda and a KMS key configured, Cognito invokes that Lambda with triggerSource CustomEmailSender_UpdateUserAttribute / CustomEmailSender_VerifyUserAttribute and request.code set to a base64 AWS Encryption SDK message that the Lambda decrypts with that KMS key to obtain the plaintext code. That message is a well-formed Encryption SDK frame: version byte 1 or 2, a u16 algorithm-suite id, a 16- or 32-byte message id, a u16 AAD length followed by the serialised encryption context, a u16 encrypted-data-key count with at least one aws-kms provider EDK, a content-type byte, a u32 frame length, a 32-byte key commitment for v2, a header authentication tag, and then a body whose declared frame length matches the bytes present. The header tag must authenticate under the HKDF-derived key, and the body must AES-GCM-decrypt to the plaintext code.

Emulator: the blob the emulator puts in request.code is not such a message. In two checks the parse walks the header and then the body frame's declared length points far beyond the blob — a 302-byte value whose length field reads as hundreds of millions of bytes: `AssertionError: encrypted code ends early at byte 302 (needs 435485232)` and `AssertionError: encrypted code ends early at byte 302 (needs 3503252640)`. (302, and the two length values, are per-run artefacts of reading unstructured bytes as a length field; the defect is that the value is not an Encryption SDK message.) In the third check a real Node Lambda using the same format fails authentication outright: `AssertionError: the CustomEmailSender trigger could not decrypt request.code: 'Error: Unsupported state or unable to authenticate data\n    at cipherFailure (node:internal/crypto:254:24) ... at gcmDecrypt (file:///var/task/index.mjs:32:41) at decryptCode (file:///var/task/index.mjs:107:105)'`.

Why: a client that uses the documented CustomEmailSender integration — the only supported way to take over code delivery — can never recover the code Cognito issued. Every flow behind it is dead: UpdateUserAttributes leaving email pending-unverified then verifying it, resending with GetUserAttributeVerificationCode, VerifyUserAttribute refusing a wrong code with CodeMismatchException, VerifyUserAttribute refusing a code when the email alias is held by another user with AliasExistsException, and VerifyUserAttribute moving an email alias from its previous holder. None of those can be reached, because no real code is ever obtainable.

Fix: the CustomEmailSender invocation path in the cognito-idp crate — the code-sealing step that fills request.code must emit a real AWS Encryption SDK message encrypted under the pool's configured KMS key (correct version/suite header, an aws-kms EDK for that key, the encryption context in the AAD, a key commitment for v2, a header tag that authenticates, and a body frame whose declared length matches the bytes emitted), so a standard Encryption SDK reader or a KMS Decrypt of the wrapped data key recovers the plaintext code. Related OPEN issues report the same malformed blob under OTHER service headings and do not carry these three check keys: 20261215T200421Z-cognito-idp-kms-lambda-sqs-2-causes-the.md, 20261215T200421Z-cognito-idp-iam-kms-lambda-sqs-sts-the.md, 20261025T062108Z-cognito-idp-two-causes-verifyuserattribute-answers-501-notimplemented.md.

Traces (check ids): cognito-idp.user-attribute-verification-flow, cognito-idp.verify-user-attribute-email-alias-held-by-another-user-rejected, cognito-idp.verify-user-attribute-moves-email-alias-from-its-holder.

=== Cause 3 of 4: an INACTIVE replica Region accepts RevokeToken instead of refusing it with OperationNotEnabledException (1 check) ===

AWS: Smithy — RevokeToken{Token (required), ClientId (required), ClientSecret?, RevokeAssociatedSessions?} -> {} and it models OperationNotEnabledException with httpError 400, documented as "thrown when an operation is not available in the current region or for the current user pool configuration ... when attempting to perform operations that are not supported in secondary replica regions." Recorded behavior: for a multi-Region pool whose replica in another Region is INACTIVE, that Region still serves reads of the replicated app client (DescribeUserPoolClient answers 200 with EnableTokenRevocation=true) but refuses RevokeToken with HTTP 400, error code `OperationNotEnabledException` and the message `This operation is not enabled in this region for this User Pool` — that message is entirely fixed text for this error class, with no request- or state-derived parts. The refusal changes nothing: the refresh token still mints an access token afterwards. The identical RevokeToken in the PRIMARY Region succeeds, after which refreshing is refused with NotAuthorizedException / `Refresh Token has been revoked`.

Emulator: the replica Region accepts the revocation. RevokeToken(Token=<refresh>, ClientId=<client>) against the INACTIVE replica-Region endpoint answers HTTP 200 with an empty body instead of 400 OperationNotEnabledException: `AssertionError: expected a refusal, the call returned keys ['ResponseMetadata']`. No region-role gate is applied to RevokeToken on a replicated pool.

Why: a client driving a multi-Region pool sees a token revocation silently "succeed" in a Region where AWS refuses it, so token state diverges between Regions, OperationNotEnabledException handling is never exercised, and failover/DR logic that assumes a non-active replica is not a write target is validated against behavior AWS does not have.

Fix: region-role enforcement in the cognito-idp crate's replica state plus the RevokeToken handler — a request served by a Region that holds only a non-ACTIVE replica of the pool must be refused with OperationNotEnabledException(400) and that fixed message, and must revoke nothing. Related OPEN issues gate other operations only and do not carry this key: 20261208T134020Z-cognito-idp-an-active-replica-region-accepts-deleteuserattributes.md (DeleteUserAttributes), 20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md (ChangePassword/AdminUpdateDeviceStatus).

Traces (check ids): cognito-idp.revoke-token-in-inactive-replica-region-rejected.

=== Cause 4 of 4: token-authenticated device calls sent to a Region that does not hold the pool are served instead of refused with ResourceNotFoundException (1 check) ===

AWS: Smithy — ListDevices{AccessToken (required), Limit?, PaginationToken?} -> {Devices, PaginationToken} with errors including ResourceNotFoundException(404 modelled); UpdateDeviceStatus and ForgetDevice carry the same error. Recorded behavior: a user pool exists only in the Region it was created in. An access token minted by the pool, presented to a cognito-idp endpoint in a DIFFERENT Region that holds no such pool, is refused: ListDevices, UpdateDeviceStatus and ForgetDevice each answer HTTP 400 with error code `ResourceNotFoundException` and the message `User pool <pool-id> does not exist.` — fixed text `User pool ` + the pool id taken from the token/request + the fixed text ` does not exist.` Nothing is mutated: the device is still listed at home. The same calls in the pool's own Region succeed, and after a home ForgetDevice, GetDevice there answers HTTP 400 ResourceNotFoundException / `Device does not exist.`

Emulator: the foreign-Region endpoint serves the call as if the pool lived there. ListDevices(AccessToken=<home-pool token>) against the other Region answers HTTP 200 with the full device list: `AssertionError: expected the call to be refused, it succeeded with {'Devices': [{'DeviceKey': '<region>_<uuid>', 'DeviceAttributes': [...], ...}], 'ResponseMetadata': {..., 'HTTPStatusCode': 200, ...}}`. (The device key, attribute values, timestamps and request id in that body are per-run values; the HTTP 200 where AWS answers 400 ResourceNotFoundException is the divergence.) The emulator keeps one Region-agnostic pool store, so every Region answers for every pool.

Why: a client cannot tell a Region that hosts a pool from one that does not. Cross-Region mistakes (a misconfigured client Region, a stale endpoint override) succeed silently instead of failing loudly, multi-Region routing and the ResourceNotFoundException path are untestable, and device state appears to exist in Regions where AWS reports no such pool.

Fix: Region scoping of pool lookup in the cognito-idp crate's token-authenticated device handlers (ListDevices, UpdateDeviceStatus, ForgetDevice, GetDevice) and the shared pool-resolution helper they use — a pool id whose Region prefix is not the serving Region, and which the serving Region holds no (replica of a) pool for, must be refused with HTTP 400 ResourceNotFoundException / `User pool <pool-id> does not exist.` and must mutate nothing. Related OPEN issue 20261210T025848Z-cognito-idp-not-found-refusals-use-the-wrong-error-code.md concerns the wording of not-found refusals that ARE emitted, not this missing refusal, and does not carry this key.

Traces (check ids): cognito-idp.token-device-calls-outside-the-pool-region-rejected.

## Evidence
Cause 1 (4 checks) — identical pre-flight egress refusal, differing only in the per-run domain prefix (sim2real-nearcb-…, sim2real-azscope-…, sim2real-rvsecret-…, sim2real-rfsecret-…):
```
Error: CapabilityNotOffered: the target serves no address for <prefix>.auth.us-west-2.amazoncognito.com
File "egress.py", line 367, in _hook
  refuse(host, endpoint_host)
File "egress.py", line 317, in refuse
  raise EgressRefused(
simparity.egress.EgressRefused: egress refused: '<prefix>.auth.us-west-2.amazoncognito.com' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on
```
Expected: after CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<pool>) the domain is an address the emulator serves and answers there — /oauth2/authorize with an added query, a changed path case or the parent path of a listed callback -> 302 to the domain's /error page with error=redirect_mismatch (the listed URL and the same URL with a trailing slash -> 302 to /login with redirect_uri unchanged); /oauth2/authorize with only an undefined resource-server scope -> 302 to the LISTED callback with error=invalid_scope and the request's state (the defined scope -> /login); /oauth2/revoke with a wrong client secret -> HTTP 401 error invalid_client and nothing revoked; /oauth2/token grant_type=refresh_token with a wrong client secret -> HTTP 401 error invalid_client.
Actual: no request is made at all — the announced domain host is outside the endpoint under test, so no status, error code or body exists.

Cause 2 (3 checks):
```
File "check_cognito_idp_verify_user_attribute_email_alias_held_by_another_user_rejected.py", line 186, in _decrypt_code
  body, pos = _read(blob, pos, length + 16)
AssertionError: encrypted code ends early at byte 302 (needs 435485232)

File "check_cognito_idp_verify_user_attribute_moves_email_alias_from_its_holder.py", line 177, in _decrypt_code
  body, pos = _read(blob, pos, length + 16)
AssertionError: encrypted code ends early at byte 302 (needs 3503252640)

File "check_cognito_idp_user_attribute_verification_flow.py", line 608, in next_code
  assert m.get("ok") is True
AssertionError: the CustomEmailSender trigger could not decrypt request.code: 'Error: Unsupported state or unable to authenticate data\n    at cipherFailure (node:internal/crypto:254:24)\n    at gcmDecrypt (file:///var/task/index.mjs:32:41)\n    at decryptCode (file:///var/task/index.mjs:107:105)'
```
Expected: request.code is base64 of a well-formed AWS Encryption SDK message under the pool's KMS key — version 1 or 2, a supported algorithm suite, a 16/32-byte message id, the encryption context in the AAD, at least one aws-kms EDK, a key commitment for v2, a header tag that authenticates under the HKDF-derived key, and a body frame whose declared length matches the bytes present — so KMS Decrypt of the wrapped data key plus AES-GCM yields the plaintext verification code.
Actual: the blob is not such a message: the body-frame length field reads as hundreds of millions of bytes on a ~300-byte value (the 302 and the two large numbers are per-run artefacts), and a real Node Encryption-SDK reader fails GCM authentication outright.

Cause 3 (1 check):
```
File "check_cognito_idp_revoke_token_in_inactive_replica_region_rejected.py", line 212, in run
  got = _refused(lambda: away_idp.revoke_token(Token=refresh, ClientId=client_id))
File "check_cognito_idp_revoke_token_in_inactive_replica_region_rejected.py", line 36, in _refused
  raise AssertionError(f"expected a refusal, the call returned keys {sorted(answer)!r}")
AssertionError: expected a refusal, the call returned keys ['ResponseMetadata']
```
Expected: RevokeToken issued to the INACTIVE replica Region -> HTTP 400, code `OperationNotEnabledException`, message `This operation is not enabled in this region for this User Pool` (all fixed text), with nothing revoked — the refresh token still mints an access token in the primary Region; the same RevokeToken in the primary Region succeeds, after which refreshing is refused NotAuthorizedException / `Refresh Token has been revoked`.
Actual: the INACTIVE replica Region answers HTTP 200 with an empty body (only ResponseMetadata) and the call is accepted.

Cause 4 (1 check):
```
File "check_cognito_idp_token_device_calls_outside_the_pool_region_rejected.py", line 112, in run
  listed_far, listed_status = _refusal(lambda: far.list_devices(AccessToken=token), pool_id)
File "check_cognito_idp_token_device_calls_outside_the_pool_region_rejected.py", line 26, in _refusal
  raise AssertionError(f"expected the call to be refused, it succeeded with {got!r}")
AssertionError: expected the call to be refused, it succeeded with {'Devices': [{'DeviceKey': 'us-west-2_89ec9700-3c00-45fc-8176-6b0602110138', 'DeviceAttributes': [{'Name': 'device_name', 'Value': 'kitchen-tablet'}, {'Name': 'device_status', 'Value': 'valid'}, {'Name': 'last_ip_used', 'Value': '127.0.0.1'}], 'DeviceCreateDate': …, 'DeviceLastModifiedDate': …, 'DeviceLastAuthenticatedDate': …}], 'ResponseMetadata': {'RequestId': '…', 'HTTPStatusCode': 200, …}}
```
Expected: ListDevices, UpdateDeviceStatus and ForgetDevice with the home pool's access token, sent to a Region that holds no such pool -> HTTP 400, code `ResourceNotFoundException`, message `User pool <pool-id> does not exist.` (fixed `User pool ` + the pool id from the request + fixed ` does not exist.`), with the device still listed at home.
Actual: the foreign Region answers HTTP 200 and returns the home pool's device list. (The device key, device attributes, timestamps, request id and 127.0.0.1 shown are per-run values and are not the requirement; the 200-instead-of-400 is.)

## Steps to Reproduce
Cause 1:
1. CreateUserPool; CreateResourceServer with one defined scope (for the invalid_scope case); CreateUserPoolClient with AllowedOAuthFlowsUserPoolClient=true, AllowedOAuthFlows, AllowedOAuthScopes, CallbackURLs=[https://example.com/app/return] and GenerateSecret=true for the secret cases.
2. CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<pool>) and wait for DescribeUserPoolDomain Status=ACTIVE.
3. On the pool's domain host, drive: GET /oauth2/authorize with redirect_uri = the listed callback plus a query string, with its path case changed, and with its parent path (expect 302 to /error with error=redirect_mismatch), and with the listed URL and the listed URL plus a trailing slash (expect 302 to /login); GET /oauth2/authorize with scope = an undefined resource-server scope (expect 302 to the listed callback with error=invalid_scope and the state); POST /oauth2/revoke and POST /oauth2/token grant_type=refresh_token with a wrong client secret (expect HTTP 401 invalid_client, nothing revoked).
   Actual: the announced domain host is not an address the emulator serves, so every one of those calls is refused at egress and never made.

Cause 2:
1. Create a KMS key; create a Lambda whose handler forwards event.request.code (or decrypts it with the Encryption SDK) and configure it as the pool's CustomEmailSender with that key (LambdaConfig.CustomEmailSender + KMSKeyID).
2. CreateUserPool with email as a verified/alias attribute, CreateUserPoolClient, AdminCreateUser + AdminSetUserPassword(Permanent=true), sign in for an AccessToken.
3. UpdateUserAttributes(AccessToken, email=<new>) — expect the attribute pending and unverified — then GetUserAttributeVerificationCode(AccessToken, AttributeName=email).
4. Read request.code from the CustomEmailSender invocation and decrypt it: base64-decode, parse the AWS Encryption SDK header, KMS Decrypt the aws-kms EDK with the encryption context, derive the key and AES-GCM-decrypt the header tag and the body frame.
   Expected: the plaintext verification code, which then drives VerifyUserAttribute (wrong code -> 400 CodeMismatchException; real code -> verified; alias held by another user -> 400 AliasExistsException; alias moved from its previous holder).
   Actual: the blob is not a decryptable Encryption SDK message — the body frame's declared length exceeds the blob, and a real reader fails GCM authentication.

Cause 3:
1. Create a multi-Region KMS key and replicate it to <away>.
2. CreateUserPool(UserPoolTier=ESSENTIALS, KeyConfiguration=CUSTOMER_MANAGED_KEY with that key); CreateUserPoolClient(ExplicitAuthFlows=[ALLOW_ADMIN_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH], EnableTokenRevocation=true); AdminCreateUser + AdminSetUserPassword(Permanent=true); AdminInitiateAuth(ADMIN_USER_PASSWORD_AUTH) for a RefreshToken.
3. CreateUserPoolReplica(UserPoolId, RegionName=<away>); wait for ListUserPoolReplicas to settle, and UpdateUserPoolReplica(Status=INACTIVE) if it came up ACTIVE; wait until DescribeUserPoolClient in <away> answers 200.
4. Against the <away> endpoint: RevokeToken(Token=<refresh>, ClientId=<client>).
   Expected: HTTP 400 OperationNotEnabledException `This operation is not enabled in this region for this User Pool`, and the refresh token still works in the primary Region. Actual: HTTP 200, empty body.

Cause 4:
1. CreateUserPool with DeviceConfiguration that always remembers devices; CreateUserPoolClient(ALLOW_ADMIN_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH); AdminCreateUser + AdminSetUserPassword(Permanent=true); AdminInitiateAuth for an AccessToken and NewDeviceMetadata.DeviceKey; ConfirmDevice; confirm ListDevices at home lists the key.
2. Build a cognito-idp client for a DIFFERENT Region (one holding no replica of this pool) and call ListDevices(AccessToken=<the home token>), then UpdateDeviceStatus and ForgetDevice with the same token and device key.
   Expected: each -> HTTP 400 ResourceNotFoundException `User pool <pool-id> does not exist.`, with the device still listed at home. Actual: ListDevices answers HTTP 200 with the home pool's device list.
