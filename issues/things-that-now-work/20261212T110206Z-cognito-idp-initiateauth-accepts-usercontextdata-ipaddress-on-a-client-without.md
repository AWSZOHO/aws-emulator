Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.deep-cognito-idp-3-enforce-risk-user-context-ip-blocked
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.deep-cognito-idp-3-enforce-risk-user-context-ip-blocked|run#20|AssertionError|assert twin_spoof == ("InvalidParameterException", "Cannot use IP Address passed into UserContextData"), (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: b53ff217de5c024df0447270e26421f0991121b0

# InitiateAuth accepts UserContextData.IpAddress on a client without EnablePropagateAdditionalUserContextData instead of refusing with InvalidParameterException

> _Note: this issue was identified against the code base at commit `b53ff217de5c024df0447270e26421f0991121b0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiateAuth

## Description
Cause 1 of 1: a user pool client created with EnablePropagateAdditionalUserContextData=false must refuse any caller-supplied UserContextData.IpAddress on InitiateAuth; the emulator silently accepts it and signs the user in.

AWS: Smithy (com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice) models InitiateAuth.UserContextData -> UserContextDataType (sensitive) and lists InvalidParameterException (client, httpError 400) among its errors. CreateUserPoolClientRequest.EnablePropagateAdditionalUserContextData is documented as the switch that decides whether "your application can include additional UserContextData in authentication requests. This data includes the IP address" and states that without it "you can't send the source IP address to Amazon Cognito threat protection features". Recorded behavior: against a PLUS-tier pool with UserPoolAddOns.AdvancedSecurityMode=ENFORCED and a risk configuration, InitiateAuth (USER_PASSWORD_AUTH) through the NON-propagating client carrying UserContextData={IpAddress:<addr>, EncodedData:""} is refused HTTP 400 with error code InvalidParameterException and message "Cannot use IP Address passed into UserContextData". That message is entirely fixed text for this error class — it interpolates no request or state value. The same sign-in with UserContextData omitted succeeds and returns AuthenticationResult.AccessToken. The sibling client with EnablePropagateAdditionalUserContextData=true is unaffected: a blocked-range IpAddress is refused NotAuthorizedException "Request not allowed due to security reasons." and a skipped-range IpAddress signs in — both of those the emulator already gets right in this check.

Emulator: the non-propagating client's InitiateAuth with UserContextData.IpAddress set returns 200 with tokens (the check's helper reports 'OK', i.e. AuthenticationResult.AccessToken present) rather than the 400/InvalidParameterException refusal. So the propagation flag is persisted correctly (DescribeUserPoolClient returns False, which the check asserts and passes) but is never consulted when UserContextData is present on an auth request.

Why: a client that has not been granted context propagation can inject an arbitrary source IP into the threat-protection evaluation path. Callers relying on AWS get a hard 400 telling them the flag is off, and adaptive-authentication decisions are made only on IPs the service itself observed. Against the emulator the spoofed IP is accepted, so (a) code that tests the guard rail sees no error and (b) risk decisions can be driven by caller-controlled data — a security-relevant fidelity gap, and any negative test of the flag passes vacuously.

Fix: InitiateAuth's request validation in the cognito-idp handler — before authenticating, when the request carries UserContextData with an IpAddress and the resolved app client's EnablePropagateAdditionalUserContextData is false/absent, raise InvalidParameterException (400) with the fixed message above. The same guard belongs on the sibling auth entry points that accept UserContextData (RespondToAuthChallenge, SignUp, ConfirmSignUp, ForgotPassword, ConfirmForgotPassword, ResendConfirmationCode) since they share the member, but only InitiateAuth is evidenced here.

Traces: cognito-idp.deep-cognito-idp-3-enforce-risk-user-context-ip-blocked (the two propagating-client assertions in that check pass; the failure is the non-propagating twin).

## Evidence
Failing check: [mismatch] cognito-idp.deep-cognito-idp-3-enforce-risk-user-context-ip-blocked

Assertion from the replay output:
  File "check_cognito_idp_deep_cognito_idp_3_enforce_risk_user_context_ip_blocked.py", line 81, in run
    assert twin_spoof == ("InvalidParameterException", "Cannot use IP Address passed into UserContextData")
  AssertionError: non-propagating twin: a caller-supplied UserContextData.IpAddress returned 'OK', expected InvalidParameterException

Expected (AWS): HTTP 400, Error.Code = InvalidParameterException, Error.Message = "Cannot use IP Address passed into UserContextData" (fixed text, no interpolated values).
Actual (emulator): HTTP 200 with AuthenticationResult containing AccessToken — the request is authenticated as though UserContextData were permitted.

Control observations in the same check that the emulator already matches: propagating client + blocked-range IP -> NotAuthorizedException "Request not allowed due to security reasons."; propagating client + skipped-range IP -> tokens; non-propagating client with UserContextData omitted -> tokens. Only the flag-off-with-IpAddress path diverges.

## Steps to Reproduce
1. CreateUserPool with UserPoolTier=PLUS and UserPoolAddOns={AdvancedSecurityMode: ENFORCED}.
2. SetRiskConfiguration with RiskExceptionConfiguration.BlockedIPRangeList=[<a /24>] and SkippedIPRangeList=[<another /24>].
3. CreateUserPoolClient with GenerateSecret=true, EnablePropagateAdditionalUserContextData=false, ExplicitAuthFlows=[ALLOW_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH]. (DescribeUserPoolClient confirms the flag is false.)
4. AdminCreateUser (MessageAction=SUPPRESS) then AdminSetUserPassword with Permanent=true.
5. InitiateAuth with AuthFlow=USER_PASSWORD_AUTH, that ClientId, AuthParameters={USERNAME, PASSWORD, SECRET_HASH}, and UserContextData={IpAddress: <any address>, EncodedData: ""}.
6. AWS: 400 InvalidParameterException "Cannot use IP Address passed into UserContextData". Emulator: 200 with AuthenticationResult.AccessToken.
7. Repeat step 5 with UserContextData omitted: both AWS and the emulator issue tokens, confirming the divergence is the missing guard, not the sign-in itself.
