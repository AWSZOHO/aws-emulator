Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.deep-cognito-idp-3-enforce-user-auth-omitted-first-factor-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-identity-provider|InitiateAuth|InvalidParameterException
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 33aaa7c752d706899f7039e3783546374b5e8bdb

# REOPENS: InitiateAuth USER_AUTH with PREFERRED_CHALLENGE naming a factor the pool's SignInPolicy omits is refused 400 InvalidParameterException instead of answering SELECT_CHALLENGE

> _Note: this issue was identified against the code base at commit `33aaa7c752d706899f7039e3783546374b5e8bdb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiateAuth

## Description
REOPENS 20261214T131639Z-cognito-idp-3-net-new-causes-a-consumed.md: its fix left the call refused. That issue's Cause 2 of 3 named the InitiateAuth USER_AUTH / PREFERRED_CHALLENGE=WEB_AUTHN branch (then a 501 NotImplemented stub) and is now resolved; the branch answers for a pool that allows WEB_AUTHN, but the same call against a pool whose SignInPolicy no longer lists that factor is now refused with a 400 instead of answering.

Cause 1 of 1: InitiateAuth refuses an unavailable PREFERRED_CHALLENGE instead of falling back to SELECT_CHALLENGE.

AWS: Smithy InitiateAuthRequest.AuthParameters documents, for AuthFlow=USER_AUTH, `USERNAME` (required) and `PREFERRED_CHALLENGE`: "If you don't provide a value for PREFERRED_CHALLENGE, Amazon Cognito responds with the AvailableChallenges parameter that specifies the available sign-in methods." A PREFERRED_CHALLENGE the pool cannot offer is a preference the service does not honour, not a parameter error: the recording shows InitiateAuth(AuthFlow=USER_AUTH, AuthParameters={USERNAME, PREFERRED_CHALLENGE=WEB_AUTHN}) against a pool whose Policies.SignInPolicy.AllowedFirstAuthFactors was updated to ["PASSWORD"] answering HTTP 200 with ChallengeName=SELECT_CHALLENGE and an AvailableChallenges list that does NOT contain the omitted factor — even though the user still holds a passkey (GetUserAuthFactors still reports WEB_AUTHN in ConfiguredUserAuthFactors). The refusal for the omitted factor belongs one step later, on the SELECT_CHALLENGE answer: RespondToAuthChallenge(ChallengeName=SELECT_CHALLENGE, ChallengeResponses={USERNAME, ANSWER=<omitted factor>}) is InvalidParameterException with the message "The selected challenge is not available." — that sentence is fixed text in full, interpolating neither the factor named nor the pool.

Emulator: the InitiateAuth call itself is refused — botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the InitiateAuth operation: The selected challenge is not available. So the emulator raises the SELECT_CHALLENGE-answer refusal (crate::state::SELECTED_CHALLENGE_UNAVAILABLE_MESSAGE) at sign-in START, from the operation that is supposed to answer 200 with the fallback challenge. The check never reaches the SELECT_CHALLENGE leg that this message is actually owed by, so the omit-pool fallback (SELECT_CHALLENGE without WEB_AUTHN in AvailableChallenges) and the still-allowed PASSWORD factor's sign-in are never observed either.

Why: a client that always sends its user's last-used factor as PREFERRED_CHALLENGE (the pattern the member exists for) gets a hard 400 the moment an administrator narrows AllowedFirstAuthFactors, instead of the SELECT_CHALLENGE menu AWS answers with. There is no way to discover the remaining factors from the refusal, so sign-in for every such user breaks rather than degrading to another first factor.

Fix: the USER_AUTH branch of the InitiateAuth handler (services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/src/ops/initiate_auth.rs) — a PREFERRED_CHALLENGE that is not among the factors this pool/user can present must be DROPPED, not refused: answer ChallengeName=SELECT_CHALLENGE with AvailableChallenges restricted to the pool's AllowedFirstAuthFactors intersected with the user's configured factors. Keep SELECTED_CHALLENGE_UNAVAILABLE_MESSAGE only on the RespondToAuthChallenge SELECT_CHALLENGE answer path, where the recording shows it.

Traces: cognito-idp.deep-cognito-idp-3-enforce-user-auth-omitted-first-factor-rejected.

## Evidence
Expected (recorded AWS): InitiateAuth(ClientId=<omit-pool client>, AuthFlow='USER_AUTH', AuthParameters={'USERNAME': u, 'PREFERRED_CHALLENGE': 'WEB_AUTHN'}) -> HTTP 200, ChallengeName='SELECT_CHALLENGE', 'WEB_AUTHN' absent from AvailableChallenges; the InvalidParameterException 'The selected challenge is not available.' comes only from the later RespondToAuthChallenge(ChallengeName='SELECT_CHALLENGE', ChallengeResponses={'USERNAME': u, 'ANSWER': 'WEB_AUTHN'}).
Actual (emulator): botocore.errorfactory.InvalidParameterException: An error occurred (InvalidParameterException) when calling the InitiateAuth operation: The selected challenge is not available. Fixed text: 'The selected challenge is not available.' (whole message, no interpolated value) — correct text, wrong operation and wrong HTTP status (400 where the recording is 200). The twin pool that still allows WEB_AUTHN answers the WEB_AUTHN challenge normally, so only the omitted-factor case diverges.

## Steps to Reproduce
1. CreateUserPool (UserPoolTier=ESSENTIALS, Policies.SignInPolicy.AllowedFirstAuthFactors=['PASSWORD','WEB_AUTHN']), give it a prefix domain and SetUserPoolMfaConfig with WebAuthnConfiguration.RelyingPartyId=<domain>.auth.<region>.amazoncognito.com. 2. CreateUserPoolClient with ExplicitAuthFlows including ALLOW_USER_AUTH. 3. Create a confirmed user, sign in, StartWebAuthnRegistration + CompleteWebAuthnRegistration so the user holds a passkey. 4. UpdateUserPool with Policies.SignInPolicy.AllowedFirstAuthFactors=['PASSWORD'] (DescribeUserPool confirms it). 5. InitiateAuth(AuthFlow='USER_AUTH', AuthParameters={'USERNAME': u, 'PREFERRED_CHALLENGE': 'WEB_AUTHN'}) -> expect 200 with ChallengeName='SELECT_CHALLENGE' and no WEB_AUTHN in AvailableChallenges; observe 400 InvalidParameterException 'The selected challenge is not available.'. 6. Re-replay cognito-idp.deep-cognito-idp-3-enforce-user-auth-omitted-first-factor-rejected.
