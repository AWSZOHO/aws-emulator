Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.create-oidc-provider-with-both-subject-type-forms-rejected iam.create-service-linked-role-for-elasticfilesystem-with-a-custom-suffix-rejected iam.create-service-linked-role-for-replicator-lambda-with-a-custom-suffix-rejected iam.create-service-linked-role-for-vpcorigin-cloudfront-with-a-custom-suffix-rejected iam.root-path-aws-managed-policies-attach-to-role iam.update-role-signin-duration-with-reset-in-one-request-rejected
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.create-oidc-provider-with-both-subject-type-forms-rejected|run#7|AssertionError|raise AssertionError(f"a context provider with both subject-type forms was accepted: {accepted!r}")
Issue-Key: iam.create-service-linked-role-for-elasticfilesystem-with-a-custom-suffix-rejected|_refusal#7|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: iam.create-service-linked-role-for-replicator-lambda-with-a-custom-suffix-rejected|run#9|AssertionError|assert (code, message) == ("InvalidInput", want), (
Issue-Key: iam.create-service-linked-role-for-vpcorigin-cloudfront-with-a-custom-suffix-rejected|run#9|AssertionError|assert (code, message) == ("InvalidInput", want), (
Issue-Key: iam|GetPolicy|NoSuchEntity
Issue-Key: iam.update-role-signin-duration-with-reset-in-one-request-rejected|run#10|AssertionError|assert got == _REFUSAL, f"a value with its reset in one UpdateRole answered {got!r}, expected {_REFUSAL!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# IAM: OIDC context providers, service-linked-role custom suffixes, root-path AWS managed policies and the UpdateRole signin-duration refusal all diverge

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateServiceLinkedRole

## Description
Four net-new root causes in IAM.

Cause 1 of 4: CreateOpenIDConnectProvider accepts a context provider that carries both subject-type forms.
AWS: an OIDC context provider may declare its subject type in exactly one form; a request giving both is refused with HTTP 400 and error code `InvalidInput` (Smithy iam: InvalidInputException, awsQueryError code `InvalidInput`, HTTP 400), with a message naming the conflicting members (fixed text per that error class; the member names come from the request). No provider is created.
Emulator: the provider is created — HTTP 200 returning an `OpenIDConnectProviderArn` and the request's Tags.
Why: a caller can register a provider in a state AWS forbids, and the conflict surfaces nowhere.
Fix: the request validation of the iam CreateOpenIDConnectProvider handler.
Traces: iam.create-oidc-provider-with-both-subject-type-forms-rejected.

Cause 2 of 4: CreateServiceLinkedRole mishandles services that take no custom suffix.
AWS: for a service principal that accepts no custom suffix, CreateServiceLinkedRole with CustomSuffix is refused with HTTP 400, error code `InvalidInput` and the message `Custom suffix is not allowed for <service-principal>` — fixed text exactly as quoted with <service-principal> taken from the request's AWSServiceName — and no role is created. Smithy (iam) confirms InvalidInputException (awsQueryError `InvalidInput`) is the modeled error and that AccessDenied is not even a modeled error for this operation.
Emulator: two distinct wrong answers. For elasticfilesystem.amazonaws.com the suffixed role is CREATED (HTTP 200 returning `AWSServiceRoleForAmazonElasticFileSystem_<suffix>` under `/aws-service-role/elasticfilesystem.amazonaws.com/`). For replicator.lambda.amazonaws.com and vpcorigin.cloudfront.amazonaws.com it answers error code `AccessDenied` with `<service-principal> is not a valid AWS service name (Service Principal)` — the wrong code, the wrong message, and a claim that a real AWS service principal is unknown.
Why: callers get a service-linked role AWS would refuse (and that the service will not recognise), or an AccessDenied that sends them hunting for a permissions problem that does not exist.
Fix: the service-principal table and the custom-suffix rule in the iam CreateServiceLinkedRole handler.
Traces: iam.create-service-linked-role-for-elasticfilesystem-with-a-custom-suffix-rejected, iam.create-service-linked-role-for-replicator-lambda-with-a-custom-suffix-rejected, iam.create-service-linked-role-for-vpcorigin-cloudfront-with-a-custom-suffix-rejected.

Cause 3 of 4: AWS managed policies that live at the root path are missing from the managed-policy catalog.
AWS: `arn:aws:iam::aws:policy/IAMSelfManageServiceSpecificCredentials` (and its root-path siblings) are resolvable: GetPolicy returns the policy and AttachRolePolicy attaches it.
Emulator: GetPolicy answers HTTP 404 `NoSuchEntity` with `Policy arn:aws:iam::aws:policy/IAMSelfManageServiceSpecificCredentials was not found.`
Why: any template, CDK app or role definition that attaches a root-path AWS managed policy fails outright; the whole attach path is unusable for those ARNs.
Fix: the AWS managed-policy catalog the iam GetPolicy/AttachRolePolicy handlers read (its root-path `arn:aws:iam::aws:policy/<name>` entries).
Traces: iam.root-path-aws-managed-policies-attach-to-role.

Cause 4 of 4: the UpdateRole refusal for MaxSigninSessionDuration + ResetMaxSigninSessionDuration is worded differently from AWS's.
AWS: setting both in one request is refused with error code `InvalidInput` (Smithy iam: UpdateRole models InvalidInputException/awsQueryError `InvalidInput`, and models both MaxSigninSessionDuration and ResetMaxSigninSessionDuration) and the message `MaxSigninSessionDuration and ResetMaxSigninSessionDuration cannot both be specified.` — fixed text exactly as quoted, no request values.
Emulator: the same code but the message `You cannot set ResetMaxSigninSessionDuration to true and specify MaxSigninSessionDuration in the same request.`
Why: the error message is part of the contract; clients and operators that match on AWS's wording (or surface it to users) see text AWS never emits.
Fix: the message emitted by that validation in the iam UpdateRole handler.
Traces: iam.update-role-signin-duration-with-reset-in-one-request-rejected.

## Evidence
Cause 1 — expected HTTP 400 `InvalidInput`; actual `AssertionError: a context provider with both subject-type forms was accepted: {'OpenIDConnectProviderArn': 'arn:aws:iam::000000000000:oidc-provider/<host>', ...}` at HTTP 200.
Cause 2 — expected `('InvalidInput', 'Custom suffix is not allowed for <service-principal>')`; actual for elasticfilesystem: HTTP 200 creating `AWSServiceRoleForAmazonElasticFileSystem_<suffix>`; actual for the other two: `('AccessDenied', 'replicator.lambda.amazonaws.com is not a valid AWS service name (Service Principal)')` and `('AccessDenied', 'vpcorigin.cloudfront.amazonaws.com is not a valid AWS service name (Service Principal)')`.
Cause 3 — expected GetPolicy to return the policy; actual `NoSuchEntityException: An error occurred (NoSuchEntity) when calling the GetPolicy operation: Policy arn:aws:iam::aws:policy/IAMSelfManageServiceSpecificCredentials was not found.`
Cause 4 — expected `('InvalidInput', 'MaxSigninSessionDuration and ResetMaxSigninSessionDuration cannot both be specified.')`; actual `('InvalidInput', 'You cannot set ResetMaxSigninSessionDuration to true and specify MaxSigninSessionDuration in the same request.')`.
Account ids, generated suffixes, host names and timestamps are this run's values only.

## Steps to Reproduce
Cause 1: call CreateOpenIDConnectProvider for a context provider declaring both subject-type forms; it is accepted.
Cause 2: call CreateServiceLinkedRole with CustomSuffix for AWSServiceName=elasticfilesystem.amazonaws.com (role is created), then for replicator.lambda.amazonaws.com and vpcorigin.cloudfront.amazonaws.com (AccessDenied "not a valid AWS service name").
Cause 3: call GetPolicy for arn:aws:iam::aws:policy/IAMSelfManageServiceSpecificCredentials; it answers NoSuchEntity.
Cause 4: call UpdateRole with both MaxSigninSessionDuration and ResetMaxSigninSessionDuration=true and compare the message text.
