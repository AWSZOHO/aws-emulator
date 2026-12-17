Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity__iam.cognito-trust-without-an-aud-condition-rejected-by-iam cognito-identity__iam.get-id-serves-a-caller-whose-iam-policy-denies-it-like-an-unsigned-guest
Issue-Key: cognito-identity__iam.cognito-trust-without-an-aud-condition-rejected-by-iam|_refusal#9|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {answer!r}")
Issue-Key: cognito-identity__iam.get-id-serves-a-caller-whose-iam-policy-denies-it-like-an-unsigned-guest|_explicit_refusal#20|Timeout|time.sleep(pause)
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# IAM accepts a cognito-identity federated trust policy with no aud condition, and Cognito GetId never answers for an IAM-denied caller

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRole

## Description
Two net-new root causes on the Cognito-identity / IAM boundary.

Cause 1 of 2: CreateRole accepts a `cognito-identity.amazonaws.com` federated trust policy that carries no `cognito-identity.amazonaws.com:aud` condition.
AWS: IAM refuses a role whose trust policy federates cognito-identity.amazonaws.com for sts:AssumeRoleWithWebIdentity without binding it to an identity pool through a `cognito-identity.amazonaws.com:aud` condition. The refusal is HTTP 400 with error code MalformedPolicyDocument and a message naming the missing condition for the Cognito federated principal (fixed text per that error class; the principal and condition key are the ones in the submitted document). Smithy (iam): CreateRole models MalformedPolicyDocumentException (awsQueryError code `MalformedPolicyDocument`, HTTP 400); the exact wording is recorded behavior only.
Emulator: the role is created — HTTP 200 with the Role object and the amr-only trust document (`ForAnyValue:StringLike {"cognito-identity.amazonaws.com:amr": "unauthenticated"}`) stored verbatim.
Why: the guardrail that stops a Cognito role from being assumable by ANY identity pool in ANY account is removed; a client validating its trust policies against the emulator ships a role AWS would have rejected.
Fix: the trust-policy validation in the iam CreateRole handler (the Cognito federated-principal rule).
Traces: cognito-identity__iam.cognito-trust-without-an-aud-condition-rejected-by-iam.

Cause 2 of 2: GetId for a caller whose IAM policy denies cognito-identity:GetId never answers.
AWS: GetId is served for such a caller exactly as it is for an unsigned guest — the identity-pool endpoint does not require the signer's IAM allow — and returns an IdentityId. Recorded behavior only.
Emulator: the check never completes and is killed by its budget (`Error: Check timed out after 60.0s`); no IdentityId is returned on that path.
Why: guest/unauthenticated Cognito flows hang instead of returning an identity, so no client that relies on them can proceed.
Fix: the cognito-identity GetId handler and its signing/authorization path.
Traces: cognito-identity__iam.get-id-serves-a-caller-whose-iam-policy-denies-it-like-an-unsigned-guest.

## Evidence
Cause 1 — expected: HTTP 400 `MalformedPolicyDocument` refusing the aud-less Cognito trust. Actual: `AssertionError: the request was expected to be refused but returned {'Role': {'RoleName': '<name>', 'AssumeRolePolicyDocument': {'Version': '2012-10-17', 'Statement': [{'Effect': 'Allow', 'Principal': {'Federated': 'cognito-identity.amazonaws.com'}, 'Action': 'sts:AssumeRoleWithWebIdentity', 'Condition': {'ForAnyValue:StringLike': {'cognito-identity.amazonaws.com:amr': 'unauthenticated'}}}]}, ...}, 'ResponseMetadata': {'HTTPStatusCode': 200}}`.
Cause 2 — expected: GetId returns an IdentityId. Actual: `Error: Check timed out after 60.0s`.
Role names, ids and timestamps are this run's values only.

## Steps to Reproduce
Cause 1: call iam:CreateRole with an AssumeRolePolicyDocument federating cognito-identity.amazonaws.com for sts:AssumeRoleWithWebIdentity and only an `amr` condition (no `cognito-identity.amazonaws.com:aud`). Observe HTTP 200.
Cause 2: create an identity pool allowing unauthenticated identities; sign GetId as a principal whose IAM policy explicitly denies cognito-identity:GetId. Observe that no IdentityId is ever returned.
