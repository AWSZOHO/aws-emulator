Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity__iam__sts.basic-flow-session-denied-a-role-tagged-for-another-identity-until-retagged cognito-identity__iam__sts.deleted-pool-mints-nothing-new-yet-an-earlier-token-still-assumes-its-role
Issue-Key: iam|GetRole|AccessDenied
Issue-Key: sts|AssumeRoleWithWebIdentity|InvalidIdentityToken
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# cognito-identity sessions: IAM policy variables are not substituted from the web-identity context, and a token minted before an identity pool is deleted stops validating (2 causes)

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRoleWithWebIdentity

## Description
Cause 1 of 2 — a policy variable ${cognito-identity.amazonaws.com:sub} inside a condition value is not resolved, so ABAC by identity never grants.
AWS: IAM substitutes policy variables in condition VALUES at evaluation time, taking ${cognito-identity.amazonaws.com:sub} from the federated session's request context; a session policy allowing iam:GetRole on role/<prefix>-* with Condition StringEquals {"aws:ResourceTag/<owner-key>": "${cognito-identity.amazonaws.com:sub}"} therefore grants the identity whose id the role is tagged with, and refuses every other identity of the same pool with AccessDenied "User: <session arn> is not authorized to perform: iam:GetRole on resource: role <role> because no identity-based policy allows the iam:GetRole action" (plus AWS's per-request authorization-details pointer). Recorded behavior only (policy evaluation is not in the Smithy model).
Emulator: the positive control fails — the guest session whose identity id IS the role's tag value is refused with that same implicit-deny AccessDenied, so the variable is compared literally (or the key is unbound) and the Allow matches no request at all.
Why: every attribute-based access-control policy written against the Cognito identity id grants nothing, so a client cannot distinguish "my ABAC policy is wrong" from "the variable is never substituted", and the per-identity isolation it is testing cannot be exercised.
Fix: IAM policy evaluation — policy-variable substitution in condition values, using the federated request context STS records on an AssumeRoleWithWebIdentity session.
Traces: cognito-identity__iam__sts.basic-flow-session-denied-a-role-tagged-for-another-identity-until-retagged

Cause 2 of 2 — an OpenID token minted before the identity pool was deleted is rejected by AssumeRoleWithWebIdentity.
AWS: deleting an identity pool stops it minting anything new, but a token already issued keeps validating until it expires, so AssumeRoleWithWebIdentity with that token still returns credentials for the role its trust policy admits.
Emulator: AssumeRoleWithWebIdentity raises InvalidIdentityToken, "The web identity token provided could not be validated. See the AssumeRoleWithWebIdentity documentation for requirements."
Why: a client cannot observe or reason about the real credential-lifetime boundary (token expiry, not pool deletion); code that relies on an in-flight token surviving a pool teardown breaks only against the emulator.
Fix: STS AssumeRoleWithWebIdentity token validation for cognito-identity tokens — validate the token's own signature and expiry rather than resolving the pool record at use time.
Traces: cognito-identity__iam__sts.deleted-pool-mints-nothing-new-yet-an-earlier-token-still-assumes-its-role

## Evidence
Cause 1: botocore ClientError (AccessDenied) when calling GetRole: 'User: arn:aws:sts::<account>:assumed-role/<prefix>-guest/guest-1 is not authorized to perform: iam:GetRole on resource: role <prefix>-target because no identity-based policy allows the iam:GetRole action' — raised on the POSITIVE control, i.e. after TagRole set the target role's owner tag to exactly that session's identity id.
Cause 2: botocore.errorfactory.InvalidIdentityTokenException: An error occurred (InvalidIdentityToken) when calling the AssumeRoleWithWebIdentity operation: The web identity token provided could not be validated. See the AssumeRoleWithWebIdentity documentation for requirements.

## Steps to Reproduce
Cause 1: create an identity pool allowing unauthenticated identities; create a target role and a guest role (both trusting cognito-identity.amazonaws.com with aud=<pool id>, amr=unauthenticated); give the guest role an inline Allow of iam:GetRole on role/<prefix>-* with Condition StringEquals {"aws:ResourceTag/<owner>": "${cognito-identity.amazonaws.com:sub}"}; GetId + GetOpenIdToken + AssumeRoleWithWebIdentity as a guest; TagRole the target with <owner>=<that identity id>; call GetRole as the session — observe AccessDenied.
Cause 2: mint an OpenID token for a pool identity, DeleteIdentityPool, then call AssumeRoleWithWebIdentity with the already-minted token — observe InvalidIdentityToken instead of credentials.
