Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeartifact__iam.domain-policy-grant-of-put-domain-permissions-policy-is-ignored-until-the-identity-policy-grants-it
Issue-Key: codeartifact__iam.domain-policy-grant-of-put-domain-permissions-policy-is-ignored-until-the-identity-policy-grants-it|run#28|AssertionError|assert got == expected, (
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: e6bdf7bc09e99b7ec9f685bb2db162498aca3371

# codeartifact__iam: a resource-policy Allow alone authorizes PutDomainPermissionsPolicy / PutRepositoryPermissionsPolicy — no identity-based policy is required, so a scoped-down role writes policies AWS refuses

> _Note: this issue was identified against the code base at commit `e6bdf7bc09e99b7ec9f685bb2db162498aca3371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutDomainPermissionsPolicy

## Description
Behavioral replay of simparity-behavioral-aws-v1 leaves codeartifact__iam at 0/2 (0%); neither failure is owned by an open issue. THIS ISSUE HAS 1 CAUSE.

Cause 1 of 1: for a principal in the same account, the emulator treats a CodeArtifact resource policy (domain or repository permissions policy) as sufficient authorization on its own; AWS requires an identity-based Allow as well.
AWS: Smithy PutDomainPermissionsPolicy and PutRepositoryPermissionsPolicy both model AccessDeniedException (403). Recorded behavior: for a principal in the SAME account as the resource, a resource-based policy grant does not by itself authorize an action — the request must also be allowed by the principal's identity-based policy. With the grant present only in the domain's (or repository's) permissions policy and nothing in the role's identity policy, the call is refused 403 AccessDeniedException with the message 'User: <assumed-role ARN of the caller> is not authorized to perform: codeartifact:PutDomainPermissionsPolicy on resource: <domain ARN> because no identity-based policy allows the codeartifact:PutDomainPermissionsPolicy action' (and the repository variant with codeartifact:PutRepositoryPermissionsPolicy and the repository ARN). The fixed text is 'User: ', ' is not authorized to perform: ', ' on resource: ', ' because no identity-based policy allows the ', ' action'; the caller ARN, action name and resource ARN are taken from the request and the caller's identity. Once the identity policy allows the action, the same call succeeds.
Emulator: HTTP 200 with the stored policy — {'policy': {'resourceArn': 'arn:aws:codeartifact:...:domain/<domain>', 'revision': '<opaque>', 'document': '<the put document>'}} — i.e. the resource policy's Allow is accepted as authorization and the caller's identity policy is never consulted for the action.
Why: this is an authorization bypass in the direction that matters. A role deliberately scoped down (read-only identity policy, resource policies used only for cross-account sharing) can rewrite the domain's and the repository's permissions policies on the emulator, which is exactly the escalation AWS's 'identity-based policy must also allow it' rule prevents. Anyone testing a least-privilege policy against the emulator gets a false pass, and the AccessDeniedException branch of these operations is never exercised.
Fix: the authorization step of the PutDomainPermissionsPolicy and PutRepositoryPermissionsPolicy handlers (shared CodeArtifact authorization path) — for a same-account principal, require an identity-based Allow for the action and refuse with the modelled AccessDeniedException sentence when there is none; a resource-policy Allow must not substitute for it.
Traces: codeartifact__iam.domain-policy-grant-of-put-domain-permissions-policy-is-ignored-until-the-identity-policy-grants-it, codeartifact__iam.repository-policy-grant-of-put-repository-permissions-policy-is-ignored-until-the-identity-policy-grants-it.

## Evidence
Suite: simparity-behavioral-aws-v1; codeartifact__iam 0/2 (0%).

domain-policy-grant-of-put-domain-permissions-policy-is-ignored-until-the-identity-policy-grants-it:
  with the grant only in the domain policy, the role's put answered {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'policy': {'resourceArn': 'arn:aws:codeartifact:us-west-2:000000000000:domain/ca-dp-30fe87a37e20', 'revision': 'gaLLW3ehETjVD+BNneISCTLvZ0UCtfa/XVim8LzRgog=', 'document': '{"Version":"2012-10-17","Statement":[{"Sid":"RoleGrant","Effect":"Allow","Principal":{"AWS":"arn:aws:iam::000000000000:role/ca-dp-role-f4ee81a7bb91"},"Action":["codeartifact:DescribeDomain","codeartifact:ListRepositoriesInDomain"],"Resource":"*"}]}'}}
  expected ('AccessDeniedException', 'User: arn:aws:sts::000000000000:assumed-role/ca-dp-role-f4ee81a7bb91/domain-writer is not authorized to perform: codeartifact:PutDomainPermissionsPolicy on resource: arn:aws:codeartifact:us-west-2:000000000000:domain/ca-dp-30fe87a37e20 because no identity-based policy allows the codeartifact:PutDomainPermissionsPolicy action')

repository-policy-grant-of-put-repository-permissions-policy-is-ignored-until-the-identity-policy-grants-it:
  with the grant only in the repository policy, the role's put answered 200 with policy.resourceArn 'arn:aws:codeartifact:us-west-2:000000000000:repository/ca-rp-e9b0fa7f3bf6/ca-rp-repo-b8921321191b'
  expected ('AccessDeniedException', 'User: arn:aws:sts::000000000000:assumed-role/ca-rp-role-bd84eb109f67/repo-writer is not authorized to perform: codeartifact:PutRepositoryPermissionsPolicy on resource: arn:aws:codeartifact:us-west-2:000000000000:repository/ca-rp-e9b0fa7f3bf6/ca-rp-repo-b8921321191b because no identity-based policy allows the codeartifact:PutRepositoryPermissionsPolicy action')

The account id, role names, session names, domain/repository names and policy revisions are per-run values filling the message template; the requirements are the 403 AccessDeniedException and the sentence's fixed text.

## Steps to Reproduce
1. Create a domain D (and a repository R in it).
2. Create an IAM role with a trust policy the test principal can assume and an identity policy that does NOT allow codeartifact:PutDomainPermissionsPolicy / codeartifact:PutRepositoryPermissionsPolicy (e.g. only read actions).
3. As the account principal, put_domain_permissions_policy(domain=D, policyDocument=<Allow the role codeartifact:DescribeDomain, codeartifact:ListRepositoriesInDomain>) — i.e. the resource policy grants the role something, but not the policy-write action, and the role's identity policy grants nothing.
4. Assume the role (session name 'domain-writer') and call put_domain_permissions_policy(domain=D, policyDocument=<any document>) -> expect 403 AccessDeniedException 'User: arn:aws:sts::<account>:assumed-role/<role>/domain-writer is not authorized to perform: codeartifact:PutDomainPermissionsPolicy on resource: <domain arn> because no identity-based policy allows the codeartifact:PutDomainPermissionsPolicy action'; observe HTTP 200 with the policy stored.
5. Add codeartifact:PutDomainPermissionsPolicy to the role's identity policy and repeat: the call must now succeed.
6. Repeat steps 3-5 against the repository with put_repository_permissions_policy (session name 'repo-writer') and the repository ARN.
