Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.initiate-auth-context-ip-address-over-131072-chars-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-identity-provider|InitiateAuth|InvalidParameterException
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 0689616f12f960ca28a9ed102d01917480141f60

# InitiateAuth refuses any caller-supplied UserContextData.IpAddress with InvalidParameterException "Cannot use IP Address passed into UserContextData" on a pool with no threat protection, instead of accepting it and issuing tokens

> _Note: this issue was identified against the code base at commit `0689616f12f960ca28a9ed102d01917480141f60`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiateAuth

## Description
Cause 1 of 1: InitiateAuth rejects every request that carries UserContextData.IpAddress when the app client does not have EnablePropagateAdditionalUserContextData, even for a user pool with no threat protection configured at all (UserPoolTier=LITE, no UserPoolAddOns/AdvancedSecurityMode, no risk configuration). AWS accepts such a sign-in and issues tokens; the contextual data is simply unused. Failing check: cognito-idp.initiate-auth-context-ip-address-over-131072-chars-rejected.

AWS: Smithy (com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice) models InitiateAuth.UserContextData -> UserContextDataType (sensitive), whose member IpAddress targets StringType with @length min 0, max 131072, documented as "The source IP address of your user's device"; UserContextDataType itself is documented as data "used for evaluating the risk of an unexpected event by Amazon Cognito threat protection". The only length requirement on the member is that 131072-character bound, and the empty string is the documented minimum. Recorded behavior: against a LITE-tier pool (DeletionProtection=INACTIVE, no add-ons, no SetRiskConfiguration) and a client created with ExplicitAuthFlows=[ALLOW_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH] and no client secret (so EnablePropagateAdditionalUserContextData is absent/false), InitiateAuth(USER_PASSWORD_AUTH) carrying UserContextData={IpAddress: <131072 chars>} returns 200 with AuthenticationResult, and the resulting AccessToken resolves through GetUser to the user that signed in; the same call with IpAddress="" and with a plain dotted-quad address also returns 200 with tokens. Only an IpAddress of 131073 characters is refused, HTTP 400 InvalidParameterException with the standard length-validation message "1 validation error detected: Value at 'userContextData.ipAddress' failed to satisfy constraint: Member must have length less than or equal to 131072" — fixed text apart from the member path 'userContextData.ipAddress' and the limit 131072, both of which come from the model, and the count of validation errors detected.

Emulator: the FIRST, at-limit sign-in is refused: HTTP 400, Error.Code=InvalidParameterException, Error.Message="Cannot use IP Address passed into UserContextData" (botocore: "An error occurred (InvalidParameterException) when calling the InitiateAuth operation: Cannot use IP Address passed into UserContextData"). That refusal is emitted purely on the app client's propagation flag being off, with no regard for whether the pool has threat protection enabled, so it also fires on the "" and dotted-quad sign-ins. Because the refusal happens on the first call, the emulator's handling of the length constraint itself is never reached and is unverified by this check: the 131073-character case must still produce the length-validation message quoted above, not "Cannot use IP Address passed into UserContextData".

Related, NOT a duplicate: the open issue 20261212T110206Z-cognito-idp-initiateauth-accepts-usercontextdata-ipaddress-on-a-client-without.md asks for exactly this refusal, but only in the context it recorded — a PLUS-tier pool with UserPoolAddOns.AdvancedSecurityMode=ENFORCED and a risk configuration, where a non-propagating client's caller-supplied IP would otherwise feed the threat-protection evaluation. The guard as implemented is unconditional and so over-refuses on pools where no threat protection exists. Both recordings are satisfied by gating the refusal on threat protection being active for the pool (advanced security / PLUS-tier add-on present) AND the client's EnablePropagateAdditionalUserContextData being false; where threat protection is not active, UserContextData.IpAddress is accepted and ignored, subject only to the modeled @length bound.

Why: a client that relies on AWS can pass UserContextData.IpAddress on ordinary sign-ins against any pool — SDK helpers and server-side apps populate it routinely — and gets tokens. Against the emulator every such sign-in fails with a 400 on a pool that has no threat protection, so plain username/password authentication is unavailable to those callers and the error they see names a configuration flag that is irrelevant to their pool. It also masks the real length validation: a caller cannot discover the 131072-character bound because every value, in-bound or not, returns the same unrelated error.

Fix: InitiateAuth's request validation in the cognito-idp handler — the UserContextData guard added for the threat-protection case must first resolve the pool's threat-protection state and only refuse when it is active and the resolved app client's EnablePropagateAdditionalUserContextData is false; otherwise accept UserContextData and continue authenticating. The modeled @length (0..131072) check on userContextData.ipAddress belongs in the same validation step, ahead of authentication, and must emit the standard length-validation message. The sibling entry points that accept UserContextData (RespondToAuthChallenge, SignUp, ConfirmSignUp, ForgotPassword, ConfirmForgotPassword, ResendConfirmationCode) share the member and the same gating.

Traces: cognito-idp.initiate-auth-context-ip-address-over-131072-chars-rejected.

## Evidence
Failing check: [error] cognito-idp.initiate-auth-context-ip-address-over-131072-chars-rejected

Replay output:
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the InitiateAuth operation: Cannot use IP Address passed into UserContextData

The exception is raised by the check's first sign_in("7" * 131072) call, before any assertion runs.

Expected (AWS):
- InitiateAuth with UserContextData={IpAddress: 131072 chars} -> HTTP 200, AuthenticationResult present; GetUser(AccessToken) returns Username = the signed-in user.
- InitiateAuth with UserContextData={IpAddress: ""} -> HTTP 200 with AuthenticationResult.
- InitiateAuth with UserContextData={IpAddress: "192.0.2.44"} -> HTTP 200 with AuthenticationResult.
- InitiateAuth with UserContextData={IpAddress: 131073 chars} -> HTTP 400, Error.Code=InvalidParameterException, Error.Message="1 validation error detected: Value at 'userContextData.ipAddress' failed to satisfy constraint: Member must have length less than or equal to 131072".

Actual (emulator): HTTP 400, Error.Code=InvalidParameterException, Error.Message="Cannot use IP Address passed into UserContextData" for the at-limit call (and therefore for every UserContextData.IpAddress value on this client), on a LITE-tier pool with no UserPoolAddOns and no risk configuration.

Model citation: UserContextDataType.IpAddress -> StringType, @length {min: 0, max: 131072}; UserContextDataType is @sensitive; InvalidParameterException is a client error with httpError 400.

## Steps to Reproduce
1. CreateUserPool with UserPoolTier=LITE, DeletionProtection=INACTIVE, no UserPoolAddOns and no SetRiskConfiguration call.
2. CreateUserPoolClient with ClientName=any, ExplicitAuthFlows=[ALLOW_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH], no GenerateSecret and no EnablePropagateAdditionalUserContextData (so the flag is false/absent).
3. AdminCreateUser (MessageAction=SUPPRESS), then AdminSetUserPassword with Permanent=true.
4. InitiateAuth with that ClientId, AuthFlow=USER_PASSWORD_AUTH, AuthParameters={USERNAME, PASSWORD}, UserContextData={IpAddress: "7" * 131072}.
   AWS: 200 with AuthenticationResult; GetUser on the returned AccessToken names the user. Emulator: 400 InvalidParameterException "Cannot use IP Address passed into UserContextData".
5. Repeat step 4 with UserContextData={IpAddress: ""} and with {IpAddress: "192.0.2.44"}: AWS returns tokens for both; the emulator returns the same 400.
6. Repeat step 4 with UserContextData={IpAddress: "7" * 131073}: AWS returns 400 InvalidParameterException "1 validation error detected: Value at 'userContextData.ipAddress' failed to satisfy constraint: Member must have length less than or equal to 131072".
7. Repeat step 4 with UserContextData omitted entirely: both AWS and the emulator issue tokens, confirming the refusal is triggered by the presence of UserContextData.IpAddress alone.
