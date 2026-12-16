Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-idp-admin-challenge-answer-for-missing-user
Issue-Step: task#8
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-idp-admin-challenge-answer-for-missing-user cognito-idp-acr-traj-forgot-password-without-app-client cognito-idp-confirmed-device-scoped-to-owner cognito-idp-mfa-preference-token-of-reregistered-unconfirmed-user cognito-idp-mfa-setup-session-verify-after-pool-deletion-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|AdminRespondToAuthChallenge|4xx->4xx|$.__type
Issue-Key: cognito-idp|AdminRespondToAuthChallenge|4xx->4xx|$.message
Issue-Key: cognito-idp|AdminRespondToAuthChallenge|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$.__type
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$.message
Issue-Key: cognito-idp|ForgotPassword|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|AdminForgetDevice|4xx->4xx|$.__type
Issue-Key: cognito-idp|AdminForgetDevice|4xx->4xx|$.message
Issue-Key: cognito-idp|AdminForgetDevice|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|AssociateSoftwareToken|4xx->4xx|$.__type
Issue-Key: cognito-idp|AssociateSoftwareToken|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-idp|VerifySoftwareToken|4xx->4xx|$.__type
Issue-Key: cognito-idp|VerifySoftwareToken|4xx->4xx|$.message
Issue-Key: cognito-idp|VerifySoftwareToken|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5b411c503ca19d77b54204d59fa91b59c7bbfe7d

# cognito-idp: refusals are raised with the wrong exception type and message

> _Note: this issue was identified against the code base at commit `5b411c503ca19d77b54204d59fa91b59c7bbfe7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AdminRespondToAuthChallenge

## Description
Five causes. On several refusal paths the emulator returns HTTP 400 with a *different* modelled exception than AWS, so the __type field, the x-amzn-errortype header and the message all name the wrong condition. These are net-new paths; the open issue 20261210T025848Z-cognito-idp-not-found-refusals-use-the-wrong-error-code.md covers other operations and does not carry these fixture steps.

Cause 1 of 5: AdminRespondToAuthChallenge for a user that does not exist reports NotAuthorizedException.
AWS: Smithy AdminRespondToAuthChallenge models UserNotFoundException. An admin challenge answer naming an absent user is refused with HTTP 400, __type 'UserNotFoundException', header x-amzn-errortype 'UserNotFoundException:' and the fixed message 'User does not exist.' (no variable parts).
Emulator: HTTP 400 with __type 'NotAuthorizedException', x-amzn-errortype 'NotAuthorizedException:' and message 'Incorrect username or password.'.
Why: admin tooling distinguishes a missing user (provision it) from bad credentials (do not retry); collapsing the former into the latter makes provisioning flows loop or give up.
Fix: AdminRespondToAuthChallenge's handler — resolve the user before scoring the challenge answer and raise UserNotFoundException when it is absent.
Traces: cognito-idp-admin-challenge-answer-for-missing-user#task#8, #task#10, #task#12.

Cause 2 of 5: ForgotPassword with a malformed ClientId reports a lookup failure instead of a validation failure.
AWS: Smithy ForgotPassword.ClientId -> ClientIdType, @required, @length 1..128, @pattern ^[\w+]+$; modelled error InvalidParameterException (400). A ClientId that violates the pattern is refused by framework validation *before* any client lookup: HTTP 400, __type 'InvalidParameterException', header 'InvalidParameterException:', message "<n> validation error detected: Value '<value>' at 'clientId' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" — fixed text with the count, the rejected value and the pattern ([\w+]+ as echoed) filled from the request and the model.
Emulator: HTTP 400 with __type 'ResourceNotFoundException' and message 'Username/client id combination not found.'.
Why: the caller is told the client does not exist when in fact the value can never be a client id, so it searches for or re-creates an app client instead of fixing the request.
Fix: ForgotPassword's input validation — run the modelled pattern check ahead of client resolution.
Traces: cognito-idp-acr-traj-forgot-password-without-app-client#task#4.

Cause 3 of 5: AdminForgetDevice for an unknown device reports UserNotFoundException.
AWS: Smithy AdminForgetDevice models both ResourceNotFoundException and UserNotFoundException; when the user exists but the DeviceKey is not a device of that user, the refusal is HTTP 400 with __type 'ResourceNotFoundException', header 'ResourceNotFoundException:' and the fixed message 'Device does not exist.'.
Emulator: HTTP 400 with __type 'UserNotFoundException' and message 'User does not exist.' even though the user does exist (the device belongs to another owner).
Why: device-cleanup code concludes the user is gone and deletes or re-creates the user, instead of simply skipping an unknown device.
Fix: AdminForgetDevice's handler — distinguish user lookup from device lookup and raise ResourceNotFoundException for the device.
Traces: cognito-idp-confirmed-device-scoped-to-owner#task#9.

Cause 4 of 5: AssociateSoftwareToken for an unconfirmed user reports NotAuthorizedException.
AWS: Smithy AssociateSoftwareToken models UserNotConfirmedException is not listed on this operation's error set, but the recording shows the refusal class for this path: HTTP 400 with __type 'UserNotConfirmedException' and header 'UserNotConfirmedException:' when the access token belongs to a user who has been re-registered and is not confirmed (recorded behavior only for the classification; message unchanged).
Emulator: HTTP 400 with __type 'NotAuthorizedException' and header 'NotAuthorizedException:'.
Why: an app that handles UserNotConfirmedException by resending a confirmation code instead treats the session as unauthorised and signs the user out, so TOTP enrolment can never be completed.
Fix: AssociateSoftwareToken's handler — check the user's confirmation status and classify the refusal accordingly.
Traces: cognito-idp-mfa-preference-token-of-reregistered-unconfirmed-user#task#13.

Cause 5 of 5: VerifySoftwareToken against a deleted pool reports CodeMismatchException.
AWS: Smithy VerifySoftwareToken models ResourceNotFoundException (and CodeMismatchException). When the session's user pool no longer exists, the refusal is HTTP 400 with __type 'ResourceNotFoundException', header 'ResourceNotFoundException:' and the message 'User pool <userPoolId> does not exist.' — fixed text around one variable part, the pool id from the request/session (the recorded id is one run's value).
Emulator: HTTP 400 with __type 'CodeMismatchException' and message 'Invalid code/session provided'.
Why: the client retries with a freshly generated TOTP code forever, because it is told the code was wrong rather than that the pool is gone.
Fix: VerifySoftwareToken's handler — resolve the pool from the session before validating the code.
Traces: cognito-idp-mfa-setup-session-verify-after-pool-deletion-rejected#task#11.

## Evidence
Replay of trace set simparity-wire-aws-v1 (all HTTP 400 both sides; only the classification diverges):
- AdminRespondToAuthChallenge (cognito-idp-admin-challenge-answer-for-missing-user#task#8, 3 affected steps): $.__type expected 'UserNotFoundException', got 'NotAuthorizedException'; $.message expected 'User does not exist.', got 'Incorrect username or password.'; $headers.x-amzn-errortype got 'NotAuthorizedException:'.
- ForgotPassword (cognito-idp-acr-traj-forgot-password-without-app-client#task#4): $.__type expected 'InvalidParameterException', got 'ResourceNotFoundException'; $.message expected "1 validation error detected: Value 'us-west-2_1849d1553' at 'clientId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w+]+", got 'Username/client id combination not found.'.
- AdminForgetDevice (cognito-idp-confirmed-device-scoped-to-owner#task#9): $.__type expected 'ResourceNotFoundException', got 'UserNotFoundException'; $.message expected 'Device does not exist.', got 'User does not exist.'.
- AssociateSoftwareToken (cognito-idp-mfa-preference-token-of-reregistered-unconfirmed-user#task#13): $.__type expected 'UserNotConfirmedException', got 'NotAuthorizedException'.
- VerifySoftwareToken (cognito-idp-mfa-setup-session-verify-after-pool-deletion-rejected#task#11): $.__type expected 'ResourceNotFoundException', got 'CodeMismatchException'; $.message expected 'User pool us-west-2_49f3d962d does not exist.', got 'Invalid code/session provided'.
Smithy: ForgotPassword.ClientId @pattern ^[\w+]+$ with InvalidParameterException(400); AdminForgetDevice models ResourceNotFoundException and UserNotFoundException; VerifySoftwareToken models ResourceNotFoundException and CodeMismatchException.

## Steps to Reproduce
1. Replay cognito-idp-admin-challenge-answer-for-missing-user steps task#8/task#10/task#12 — AdminRespondToAuthChallenge for an absent user must answer UserNotFoundException/'User does not exist.'.
2. Replay cognito-idp-acr-traj-forgot-password-without-app-client step task#4 — ForgotPassword with a pool-id-shaped ClientId must answer InvalidParameterException with the framework validation message for 'clientId'.
3. Replay cognito-idp-confirmed-device-scoped-to-owner step task#9 — AdminForgetDevice for another owner's device must answer ResourceNotFoundException/'Device does not exist.'.
4. Replay cognito-idp-mfa-preference-token-of-reregistered-unconfirmed-user step task#13 — AssociateSoftwareToken must answer UserNotConfirmedException.
5. Replay cognito-idp-mfa-setup-session-verify-after-pool-deletion-rejected step task#11 — VerifySoftwareToken must answer ResourceNotFoundException/'User pool <id> does not exist.'.
