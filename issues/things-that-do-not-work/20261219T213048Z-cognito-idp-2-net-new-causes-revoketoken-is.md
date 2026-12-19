Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.revoke-token-in-inactive-replica-region-rejected cognito-idp.token-device-calls-outside-the-pool-region-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.revoke-token-in-inactive-replica-region-rejected|_refused#25|AssertionError|raise AssertionError(f"expected a refusal, the call returned keys {sorted(answer)!r}")
Issue-Key: cognito-idp.token-device-calls-outside-the-pool-region-rejected|_refusal#20|AssertionError|raise AssertionError(f"expected the call to be refused, it succeeded with {got!r}")
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: b93af200e0244328ce817ff8fa7dbabf63365c12

# cognito-idp: 2 net-new causes — RevokeToken is served in an INACTIVE replica Region instead of OperationNotEnabledException, and token-based device calls are served in a Region where the pool does not exist

> _Note: this issue was identified against the code base at commit `b93af200e0244328ce817ff8fa7dbabf63365c12`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RevokeToken

## Description
Two net-new root causes, both in how the Cognito user-pool directory scopes a request to the Region it arrives in. Neither is covered by an open issue: the closest open one, 20261208T134020Z-cognito-idp-an-active-replica-region-accepts-deleteuserattributes.md, covers only DeleteUserAttributes in an ACTIVE replica Region and does not carry either replay key below.

Cause 1 of 2: RevokeToken in an INACTIVE replica Region succeeds instead of being refused with OperationNotEnabledException.
AWS: Smithy (cognito-idp) models RevokeToken with error OperationNotEnabledException, errorKind client, httpError 400. AWS multi-Region user pools serve only a documented subset of operations in a replica Region, and only while that replica is ACTIVE; a replica whose Status is INACTIVE serves no user-pool data-plane operation. Recorded behavior: the call is refused HTTP 400, code OperationNotEnabledException, message "This operation is not enabled in this region for this User Pool" — the whole sentence is fixed text, it interpolates nothing from the request. The refusal is also inert: after it the same refresh token still mints an access token through AdminInitiateAuth REFRESH_TOKEN_AUTH in the primary Region, and only the primary Region's RevokeToken revokes it (after which refreshing is refused HTTP 400 NotAuthorizedException, message "Refresh Token has been revoked" — again wholly fixed text).
Emulator: the RevokeToken sent to the replica Region returns 200 with an empty body (the check sees only ['ResponseMetadata'] keys), i.e. the replica Region accepts and performs the revocation.
Why: a client that keeps a session alive from the primary Region while probing a replica sees the opposite of AWS. Against AWS the stray revoke is a 400 and the session survives; against the emulator the session is silently destroyed, and code that treats OperationNotEnabledException as "retry in the primary Region" never gets that signal and instead believes revocation already happened everywhere.
Fix: the RevokeToken handler (and the shared replica/region admission check it should call before touching token state) in the cognito-idp crate — the request Region must be compared against the pool's primary Region and its replica Status, and a non-primary or non-ACTIVE Region must short-circuit to OperationNotEnabledException with the sentence above before any revocation is recorded.
Traces: cognito-idp.revoke-token-in-inactive-replica-region-rejected.

Cause 2 of 2: ListDevices / UpdateDeviceStatus / ForgetDevice are served in a Region where the user pool does not exist at all.
AWS: Smithy models ListDevices, UpdateDeviceStatus and ForgetDevice each with ResourceNotFoundException. A user pool exists only in the Region it was created in; an access token presented to a different Region's cognito-idp endpoint names a pool that endpoint does not hold. Recorded behavior: each of the three calls is refused with HTTP status 400 and code ResourceNotFoundException, message "User pool <pool-id> does not exist." — the fixed text is "User pool " + "." ... " does not exist." with the pool id taken from the token's pool claim, and the status is 400 even though the model defaults ResourceNotFoundException's httpError to 404. Nothing changes as a result: the device stays remembered and listed in the home Region. (The same recording also fixes GetDevice for a forgotten device: HTTP 400, ResourceNotFoundException, wholly fixed message "Device does not exist.")
Emulator: ListDevices sent to the second Region answers HTTP 200 and returns the home Region's device record verbatim (DeviceKey, device_name/device_status/last_ip_used attributes and the three timestamps), so the directory and its device state are visibly shared across Regions rather than scoped to the pool's own Region.
Why: cross-Region isolation is a correctness and security boundary. A client (or test) that proves a pool is reachable only from its own Region gets the opposite answer, and a device write (UpdateDeviceStatus / ForgetDevice) aimed at the wrong Region mutates the real pool instead of being refused, so a caller can forget a device from a Region AWS would never have accepted the call in.
Fix: the device handlers (ListDevices, UpdateDeviceStatus, ForgetDevice, GetDevice) and the token-to-pool resolution they share in the cognito-idp crate — resolving a pool from an access token must be restricted to the pools held by the request's Region and must raise ResourceNotFoundException with the sentence above when the Region does not hold it, before any device state is read or written.
Traces: cognito-idp.token-device-calls-outside-the-pool-region-rejected.

## Evidence
Cause 1 — check cognito-idp.revoke-token-in-inactive-replica-region-rejected:
  expected: ClientError, HTTP 400, Code=OperationNotEnabledException, Message="This operation is not enabled in this region for this User Pool"; then the refresh token still refreshes in the primary Region, and the primary Region's RevokeToken makes it fail with HTTP 400 NotAuthorizedException "Refresh Token has been revoked".
  actual: away_idp.revoke_token(Token=refresh, ClientId=client_id) returned 200 — AssertionError: expected a refusal, the call returned keys ['ResponseMetadata'].

Cause 2 — check cognito-idp.token-device-calls-outside-the-pool-region-rejected:
  expected: far.list_devices(AccessToken=token) (and update_device_status / forget_device in that same foreign Region) refused with HTTP 400, Code=ResourceNotFoundException, Message="User pool <pool-id> does not exist."
  actual: AssertionError: expected the call to be refused, it succeeded with {'Devices': [{'DeviceKey': '<region>_<uuid>', 'DeviceAttributes': [device_name=kitchen-tablet, device_status=valid, last_ip_used=...], 'DeviceCreateDate': ..., 'DeviceLastModifiedDate': ..., 'DeviceLastAuthenticatedDate': ...}], 'ResponseMetadata': {..., 'HTTPStatusCode': 200}} — the foreign Region returned the home Region's remembered device.

## Steps to Reproduce
Cause 1: in region A, create a KMS multi-Region key usable by cognito-idp in A and in region B; CreateUserPool (UserPoolTier=ESSENTIALS, KeyConfiguration=CUSTOMER_MANAGED_KEY with that key) and CreateUserPoolClient with ALLOW_ADMIN_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH and EnableTokenRevocation=true. AdminCreateUser + AdminSetUserPassword, then AdminInitiateAuth ADMIN_USER_PASSWORD_AUTH to obtain a refresh token. CreateUserPoolReplica(RegionName=B) and drive it to Status=INACTIVE via UpdateUserPoolReplica. Call RevokeToken(Token=<refresh>, ClientId=<client>) against the cognito-idp endpoint in B: expect HTTP 400 OperationNotEnabledException "This operation is not enabled in this region for this User Pool"; the emulator answers 200.

Cause 2: in region A, CreateUserPool with DeviceConfiguration {ChallengeRequiredOnNewDevice:false, DeviceOnlyRememberedOnUserPrompt:false} and a client with ALLOW_ADMIN_USER_PASSWORD_AUTH/ALLOW_REFRESH_TOKEN_AUTH. AdminCreateUser + AdminSetUserPassword, AdminInitiateAuth ADMIN_USER_PASSWORD_AUTH to get AccessToken and NewDeviceMetadata.DeviceKey, then ConfirmDevice. Send ListDevices(AccessToken=<token>) — and UpdateDeviceStatus / ForgetDevice with that DeviceKey — to the cognito-idp endpoint of a different region B, where the pool was never created: expect HTTP 400 ResourceNotFoundException "User pool <pool-id> does not exist."; the emulator serves the home Region's device list with HTTP 200.
