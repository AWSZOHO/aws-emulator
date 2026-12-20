Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity__cognito-idp__iam.user-pool-access-token-rejected-where-its-id-token-vends-the-authenticated-role
Issue-Key: cognito-identity__cognito-idp__iam.user-pool-access-token-rejected-where-its-id-token-vends-the-authenticated-role|_refusal#26|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {sorted(result)!r}")
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# cognito-identity__cognito-idp__iam: GetId accepts a user-pool access token where only the pool's ID token vends the authenticated role

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetId

## Description
Cause 1 of 1: the Logins value is not checked for token class.
AWS: for a `cognito-idp.<region>.amazonaws.com/<poolId>` login, only the pool's ID token is accepted; the matching ACCESS token is refused with NotAuthorizedException (HTTP 400) and no identity is created, while the ID token for the same session goes on to vend the identity pool's authenticated role through GetCredentialsForIdentity.
Emulator: the call succeeded and returned ['IdentityId', 'ResponseMetadata'] — an identity was minted from the access token.
Why: the two token classes become interchangeable, so a client that mistakenly federates with an access token gets credentials from the emulator and a 400 from AWS; the authenticated-role mapping is exercised by a token AWS never admits.
Fix: the GetId handler's cognito-idp login validation (token_use must be 'id').
Traces: cognito-identity__cognito-idp__iam.user-pool-access-token-rejected-where-its-id-token-vends-the-authenticated-role.

## Evidence
Expected: a refusal (NotAuthorizedException). Actual: AssertionError: expected a refusal, but the call succeeded: ['IdentityId', 'ResponseMetadata'].

## Steps to Reproduce
1. Create a user pool + app client and an identity pool listing that pool/client with an authenticated IAM role. 2. Sign a user in (InitiateAuth) to get both tokens. 3. Call GetId with Logins={'cognito-idp.<region>.amazonaws.com/<poolId>': <AccessToken>}. 4. Observe an IdentityId is returned instead of NotAuthorizedException.
