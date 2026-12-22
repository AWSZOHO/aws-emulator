Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.admin-initiate-auth-custom-auth-on-a-client-without-the-flow-rejected cognito-idp.select-challenge-answer-naming-no-sign-in-factor-rejected cognito-idp.user-auth-software-token-mfa-as-preferred-first-factor-rejected cognito-idp.select-challenge-session-answered-through-client-without-user-auth-rejected cognito-idp.select-mfa-type-unoffered-email-answer-rejected cognito-idp.software-token-answer-after-the-token-is-deleted-mid-challenge-rejected cognito-idp.define-auth-challenge-unusable-output-refuses-custom-sign-in-rejected cognito-idp.password-verifier-answer-through-another-pools-client-rejected cognito-idp.password-verifier-answer-through-a-client-without-srp-flow-completes cognito-idp.forgot-password-user-migration-trigger-without-invoke-grant-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.admin-initiate-auth-custom-auth-on-a-client-without-the-flow-rejected|run#17|AssertionError|assert got == _FLOW_OFF, f"CUSTOM_AUTH on the client without the flow gave {got!r}, expected {_FLOW_OFF!r}"
Issue-Key: cognito-idp.select-challenge-answer-naming-no-sign-in-factor-rejected|run#15|AssertionError|assert got == (
Issue-Key: cognito-idp.user-auth-software-token-mfa-as-preferred-first-factor-rejected|run#16|AssertionError|assert got == expected, f"PREFERRED_CHALLENGE SOFTWARE_TOKEN_MFA answered {got!r}, expected {expected!r}"
Issue-Key: cognito-idp.select-challenge-session-answered-through-client-without-user-auth-rejected|run#16|AssertionError|assert got == expected, f"the session answered through the other client gave {got!r}, expected {expected!r}"
Issue-Key: cognito-idp.select-mfa-type-unoffered-email-answer-rejected|run#24|AssertionError|assert refused == ("NotAuthorizedException", "The chosen MFA method cannnot be triggered."), (
Issue-Key: cognito-idp.software-token-answer-after-the-token-is-deleted-mid-challenge-rejected|run#21|AssertionError|assert got == expected, f"answer after the token was deleted gave {got!r}, expected {expected!r}"
Issue-Key: cognito-idp.define-auth-challenge-unusable-output-refuses-custom-sign-in-rejected|run#26|AssertionError|assert got == _NO_JSON, f"a define step returning no output gave {got!r}, expected {_NO_JSON!r}"
Issue-Key: cognito-idp.password-verifier-answer-through-another-pools-client-rejected|run#16|AssertionError|assert got == ("UserNotFoundException", "User does not exist."), (
Issue-Key: cognito-identity-provider|RespondToAuthChallenge|NotAuthorizedException
Issue-Key: cognito-idp.forgot-password-user-migration-trigger-without-invoke-grant-rejected|run#21|AssertionError|assert (code, stem, named == app_id) == ("UserNotFoundException", _MIGRATION_REFUSAL, True), (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# cognito-idp: auth-challenge refusals use the wrong error code and message text across SELECT_CHALLENGE, SELECT_MFA_TYPE, PASSWORD_VERIFIER, CUSTOM_AUTH and the Lambda-trigger paths (10 causes)

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RespondToAuthChallenge

## Description
Ten net-new root causes, each a refusal of an auth-flow call whose error code and/or message differs from AWS. (The open issue 20261216T191428Z-cognito-idp-refusals-are-raised-with-the-wrong.md is a different, already-filed set; none of the checks below are listed as owned by it.)

Cause 1 of 10: AdminInitiateAuth CUSTOM_AUTH on a client without the flow.
AWS: InvalidParameterException with the message 'CUSTOM_AUTH is not enabled for the client.' (fixed text; the flow name is the variable part).
Emulator: ('InvalidParameterException', 'Auth flow not enabled for this client').
Fix: the AdminInitiateAuth flow-gate validation message.
Traces: cognito-idp.admin-initiate-auth-custom-auth-on-a-client-without-the-flow-rejected.

Cause 2 of 10: SELECT_CHALLENGE answered with a factor that is not a sign-in factor.
AWS: InvalidParameterException 'The selected challenge must be one of the supported challenges. [<comma-separated selectable challenges>]' — the bracketed list is taken from the pool's selectable factors.
Emulator: ('InvalidParameterException', 'The selected challenge is not available.').
Fix: the SELECT_CHALLENGE answer validation message.
Traces: cognito-idp.select-challenge-answer-naming-no-sign-in-factor-rejected.

Cause 3 of 10: InitiateAuth USER_AUTH with an unsupported PREFERRED_CHALLENGE.
AWS: InvalidParameterException 'The preferred challenge must be one of the supported challenges. [PASSWORD, PASSWORD_SRP, SMS_OTP, EMAIL_OTP, WEB_AUTHN]' (fixed text, with the service's supported-factor list).
Emulator: ('InvalidParameterException', 'The selected challenge is not available.').
Fix: the USER_AUTH PREFERRED_CHALLENGE validation message.
Traces: cognito-idp.user-auth-software-token-mfa-as-preferred-first-factor-rejected.

Cause 4 of 10: a SELECT_CHALLENGE session answered through a client without USER_AUTH.
AWS: InvalidParameterException 'The SELECT_CHALLENGE challenge can only be used with the USER_AUTH AuthFlow.'
Emulator: ('NotAuthorizedException', 'Invalid session for the user.') — wrong code (403 vs 400) and wrong message.
Fix: the RespondToAuthChallenge challenge/flow compatibility check.
Traces: cognito-idp.select-challenge-session-answered-through-client-without-user-auth-rejected.

Cause 5 of 10: SELECT_MFA_TYPE answered with a method that was not offered.
AWS: NotAuthorizedException 'The chosen MFA method cannnot be triggered.' (AWS spells it with three n's — fixed text), and the user's MFA settings are unchanged.
Emulator: ('MFAMethodNotFoundException', 'No MFA method is configured for the user.').
Fix: the SELECT_MFA_TYPE answer handling.
Traces: cognito-idp.select-mfa-type-unoffered-email-answer-rejected.

Cause 6 of 10: a SOFTWARE_TOKEN_MFA answer after the user's token was deleted mid-challenge.
AWS: SoftwareTokenMFANotFoundException 'Software Token MFA does not exist for the user.' (Smithy: RespondToAuthChallenge errors include SoftwareTokenMFANotFoundException, httpError 400).
Emulator: ('MFAMethodNotFoundException', 'No MFA method is configured for the user.').
Fix: the SOFTWARE_TOKEN_MFA challenge-answer path's not-found classification.
Traces: cognito-idp.software-token-answer-after-the-token-is-deleted-mid-challenge-rejected.

Cause 7 of 10: a DefineAuthChallenge trigger returning unusable output.
AWS: InvalidLambdaResponseException 'Invalid lambda function output : Invalid JSON' (Smithy: RespondToAuthChallenge errors include InvalidLambdaResponseException, httpError 400).
Emulator: ('InvalidLambdaResponseException', 'Unrecognizable lambda output').
Fix: the DefineAuthChallenge response-validation message.
Traces: cognito-idp.define-auth-challenge-unusable-output-refuses-custom-sign-in-rejected.

Cause 8 of 10: a PASSWORD_VERIFIER answer replayed through another pool's app client.
AWS: UserNotFoundException 'User does not exist.' (HTTP 404) — the username does not exist in the other pool — and the original session stays answerable through its own client.
Emulator: ('NotAuthorizedException', 'Incorrect username or password.').
Fix: the PASSWORD_VERIFIER answer's user/pool resolution before password comparison.
Traces: cognito-idp.password-verifier-answer-through-another-pools-client-rejected.

Cause 9 of 10: a PASSWORD_VERIFIER answer through a client that does not enable the SRP flow.
AWS: the challenge answer COMPLETES and returns tokens — the flow gate is applied when the challenge is opened, not when an outstanding challenge is answered.
Emulator: RespondToAuthChallenge raises NotAuthorizedException 'Incorrect username or password.'
Why: a legitimate sign-in is refused with a credentials error that implicates the user's password.
Fix: the RespondToAuthChallenge PASSWORD_VERIFIER path (do not re-apply the client's ExplicitAuthFlows gate to an open challenge).
Traces: cognito-idp.password-verifier-answer-through-a-client-without-srp-flow-completes.

Cause 10 of 10: ForgotPassword for an unknown user with an UserMigration trigger the pool may not invoke.
AWS: UserNotFoundException whose message is the migration refusal and which names the app client that was used; the lambda invocation failure is not surfaced as the trigger's own error.
Emulator: ('UnexpectedLambdaException', 'UserMigration invocation failed due to error') and the message names a DIFFERENT app client than the one in the request.
Why: a client cannot tell 'no such user' from 'the pool cannot invoke the trigger', and the client id in the message is wrong, so the refusal points at the wrong application.
Fix: the ForgotPassword UserMigration trigger path — its error classification and the client id it reports.
Traces: cognito-idp.forgot-password-user-migration-trigger-without-invoke-grant-rejected.

## Evidence
1: got ('InvalidParameterException', 'Auth flow not enabled for this client'), expected ('InvalidParameterException', 'CUSTOM_AUTH is not enabled for the client.'). 2: got ('InvalidParameterException', 'The selected challenge is not available.'), expected ('InvalidParameterException', 'The selected challenge must be one of the supported challenges. [<selectable>]'). 3: got ('InvalidParameterException', 'The selected challenge is not available.'), expected ('InvalidParameterException', 'The preferred challenge must be one of the supported challenges. [PASSWORD, PASSWORD_SRP, SMS_OTP, EMAIL_OTP, WEB_AUTHN]'). 4: got ('NotAuthorizedException', 'Invalid session for the user.'), expected ('InvalidParameterException', 'The SELECT_CHALLENGE challenge can only be used with the USER_AUTH AuthFlow.'). 5: got ('MFAMethodNotFoundException', 'No MFA method is configured for the user.'), expected ('NotAuthorizedException', 'The chosen MFA method cannnot be triggered.'). 6: got ('MFAMethodNotFoundException', 'No MFA method is configured for the user.'), expected ('SoftwareTokenMFANotFoundException', 'Software Token MFA does not exist for the user.'). 7: got ('InvalidLambdaResponseException', 'Unrecognizable lambda output'), expected ('InvalidLambdaResponseException', 'Invalid lambda function output : Invalid JSON'). 8: got ('NotAuthorizedException', 'Incorrect username or password.'), expected ('UserNotFoundException', 'User does not exist.'). 9: RespondToAuthChallenge raised NotAuthorizedException 'Incorrect username or password.' where tokens were expected. 10: got 'UnexpectedLambdaException' with 'UserMigration invocation failed due to error' naming another app client; expected UserNotFoundException with the migration refusal naming the request's app client.

## Steps to Reproduce
1. Create a pool with USER_AUTH/SRP/CUSTOM_AUTH clients, a user with SMS+TOTP MFA, and DefineAuthChallenge/UserMigration triggers. 2. AdminInitiateAuth CUSTOM_AUTH on a client lacking ALLOW_CUSTOM_AUTH. 3. InitiateAuth USER_AUTH, answer SELECT_CHALLENGE with 'SECURITY_QUESTION'; and InitiateAuth USER_AUTH with PREFERRED_CHALLENGE=SOFTWARE_TOKEN_MFA. 4. Answer a SELECT_CHALLENGE session through a client without ALLOW_USER_AUTH. 5. Answer SELECT_MFA_TYPE with EMAIL_OTP when only SMS_MFA/SOFTWARE_TOKEN_MFA are offered. 6. Delete the user's software token mid-challenge and answer SOFTWARE_TOKEN_MFA. 7. Point DefineAuthChallenge at a function returning non-JSON and start CUSTOM_AUTH. 8. Replay a PASSWORD_VERIFIER answer through another pool's client; and answer PASSWORD_VERIFIER through a client without ALLOW_USER_SRP_AUTH. 9. Call ForgotPassword for an unknown user on a pool whose UserMigration trigger lacks lambda:InvokeFunction. Compare each code and message with the expected values above.
