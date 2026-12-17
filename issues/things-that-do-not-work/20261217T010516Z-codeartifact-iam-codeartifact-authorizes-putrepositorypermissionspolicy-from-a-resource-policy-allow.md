Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codeartifact__iam.repository-policy-grant-of-put-repository-permissions-policy-is-ignored-until-the-domain-policy-grants-it
Issue-Key: codeartifact__iam.repository-policy-grant-of-put-repository-permissions-policy-is-ignored-until-the-domain-policy-grants-it|run#32|AssertionError|assert refused == denial, (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# CodeArtifact authorizes PutRepositoryPermissionsPolicy from a resource-policy allow alone, with no identity-based allow

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutRepositoryPermissionsPolicy

## Description
Cause 1 of 1: a CodeArtifact repository policy grant is treated as sufficient authorization on its own.
AWS: CodeArtifact requires an identity-based allow for the action; a grant that exists only in the repository's resource policy does not authorize the caller, and the request is refused with HTTP 403 and error code AccessDeniedException, message of the form `User: <caller-arn> is not authorized to perform: codeartifact:PutRepositoryPermissionsPolicy on resource: <repository-arn> because no identity-based policy allows the codeartifact:PutRepositoryPermissionsPolicy action` (fixed text exactly as quoted; <caller-arn> is the assumed-role session making the call and <repository-arn> is the repository named in the request). Smithy (codeartifact): PutRepositoryPermissionsPolicy models AccessDeniedException, so the shape is modeled; the wording is recorded behavior only.
Emulator: the call is served — HTTP 200 with the stored `policy` object (resourceArn, revision and the document). The role has no identity policy at all, only a repository-policy allow for DescribeRepository/ListPackages.
Why: a client reasoning about CodeArtifact's documented "identity policy AND resource policy" model gets the wrong answer: on the emulator a repository policy alone escalates a role into being able to rewrite that very policy, so every repository-policy grant becomes self-amplifying.
Fix: the authorization step of the codeartifact PutRepositoryPermissionsPolicy handler (and the shared CodeArtifact policy evaluation it uses) — a resource-policy allow must not substitute for the identity-based allow. See also the related open issue 20261216T233841Z-codeartifact-iam-a-resource-policy-allow-alone-authorizes.md, which covers the domain-policy leg of the same model; this check exercises the repository-policy leg and is not covered by it.
Traces: codeartifact__iam.repository-policy-grant-of-put-repository-permissions-policy-is-ignored-until-the-domain-policy-grants-it.

## Evidence
Expected (AWS): `('AccessDeniedException', 'User: arn:aws:sts::<account>:assumed-role/<role>/<session> is not authorized to perform: codeartifact:PutRepositoryPermissionsPolicy on resource: <repository-arn> because no identity-based policy allows the codeartifact:PutRepositoryPermissionsPolicy action')`.
Actual (emulator): HTTP 200 and the policy written: `{'policy': {'resourceArn': 'arn:aws:codeartifact:us-west-2:000000000000:repository/<domain>/<repo>', 'revision': '<rev>', 'document': '{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"AWS":"arn:aws:iam::000000000000:role/<role>"},"Action":["codeartifact:DescribeRepository","codeartifact:ListPackages"],"Resource":"*"}]}'}}`. Names, revisions and the account id are this run's values only.

## Steps to Reproduce
1. Create a CodeArtifact domain and repository.
2. Create a role with NO identity-based policy and assume it.
3. Put a repository permissions policy that allows that role only codeartifact:DescribeRepository and codeartifact:ListPackages.
4. As the role, call PutRepositoryPermissionsPolicy on the repository.
5. Observe HTTP 200 instead of 403 AccessDeniedException.
