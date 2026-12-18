Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__sts.recursive-scoped-credentials-keep-the-parent-session-token-issue-time iam__sts.role-session-assume-role-on-a-service-linked-role-rejected
Issue-Key: iam__sts.role-session-assume-role-on-a-service-linked-role-rejected|run#29|AssertionError|assert (code, message) == ("AccessDenied", _assume_denial(message, hop_arn, slr_arn)), (
Issue-Related: 20261216T210048Z-cognito-identity-iam-sts-cognito-identity-sessions-iam-policy-variables-are-not.md
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0bf892f1aa53404cc8d82ace6c0633f2710ec14d

# sts: aws:TokenIssueTime is not bound to the session's issue instant, and the AssumeRole denial for a service-linked role omits the authorization-details pointer (2 causes)

> _Note: this issue was identified against the code base at commit `0bf892f1aa53404cc8d82ace6c0633f2710ec14d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
Cause 1 of 2 — a condition on aws:TokenIssueTime does not reflect when the role session was issued.
AWS: STS stamps every role session with aws:TokenIssueTime, and scoped credentials minted from that session inherit it, so an Allow of iam:GetRole conditioned on DateLessThan aws:TokenIssueTime <cutoff> matches a session issued before the cutoff (and its scope-down layers, whenever those were minted) and does not match a session issued after it. Recorded behavior only (condition-key population is not expressed in the Smithy model).
Emulator: the key behaves as if unbound or carrying some other instant: the conditioned Allow does NOT match the early session — GetRole with credentials issued before the cutoff is refused with AccessDenied, "User: <session arn> is not authorized to perform: iam:GetRole on resource: role <role> because no identity-based policy allows the iam:GetRole action" — so the positive control of the gate fails.
Why: aws:TokenIssueTime is the documented mechanism for revoking credentials issued before a point in time; a policy using it grants nothing (and, from the sibling sts check, also denies sessions it should not), so credential revocation cannot be modelled at all.
Fix: STS session issuance and the IAM request-context builder — record the session's issue instant and bind it as aws:TokenIssueTime for the session and for every GetScopedCredentials layer derived from it.
Traces: iam__sts.recursive-scoped-credentials-keep-the-parent-session-token-issue-time

Cause 2 of 2 — the AssumeRole denial on a service-linked role stops at the refusal sentence.
AWS: an AssumeRole refused because the target role's trust admits only its service answers AccessDenied with "User: <session arn> is not authorized to perform: sts:AssumeRole on resource: <role arn>" followed by the per-request authorization-details pointer ". Go to <console link>/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>", where the link and the id are per-request values and the same id appears twice. The emulator already appends this suffix on IAM denials, so the text exists in the build.
Emulator: the message is 'User: arn:aws:sts::<account>:assumed-role/<caller role>/<session> is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::<account>:role/aws-service-role/<service>/<slr name>' with no pointer suffix.
Why: the denial text differs from AWS's for the same refusal class, and a client that follows the pointer to diagnose a cross-role denial has nothing to follow.
Fix: the STS AssumeRole denial serializer — append the authorization-details pointer.
Traces: iam__sts.role-session-assume-role-on-a-service-linked-role-rejected

## Evidence
- recursive-scoped-credentials-keep-the-parent-session-token-issue-time: botocore ClientError (AccessDenied) when calling GetRole: 'User: arn:aws:sts::<account>:assumed-role/<role>/<early session> is not authorized to perform: iam:GetRole on resource: role <role> because no identity-based policy allows the iam:GetRole action' — raised on the positive control, the early session whose issue time precedes the DateLessThan cutoff in the role's inline Allow.
- role-session-assume-role-on-a-service-linked-role-rejected: AssertionError: assuming the service-linked role from a role session gave 'AccessDenied': 'User: ... is not authorized to perform: sts:AssumeRole on resource: arn:aws:iam::<account>:role/aws-service-role/autoscaling.amazonaws.com/AWSServiceRoleForAutoScaling_<suffix>' — expected the same head plus '. Go to <link> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>'. The positive control (chaining into a role that trusts the account) succeeded.

## Steps to Reproduce
Cause 1: create a role trusting the account; attach an inline policy allowing sts:GetScopedCredentials on * and iam:GetRole on the role with Condition DateLessThan aws:TokenIssueTime = <session issue time + 20s>; AssumeRole (the 'early' session), wait past the cutoff, then call GetRole with the early session's credentials — observe AccessDenied.
Cause 2: CreateServiceLinkedRole(AWSServiceName=autoscaling.amazonaws.com, CustomSuffix=...); create a caller role allowed sts:AssumeRole on that SLR ARN; AssumeRole into the caller role and AssumeRole the SLR — read the denial message, which carries no authorization-details pointer.
