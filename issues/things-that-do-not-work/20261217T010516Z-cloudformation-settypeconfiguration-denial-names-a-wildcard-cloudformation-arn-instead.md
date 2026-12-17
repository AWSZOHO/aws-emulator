Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__iam.set-type-configuration-grant-on-another-type-denied
Issue-Key: cloudformation__iam.set-type-configuration-grant-on-another-type-denied|run#23|AssertionError|assert resource == f"{type_arn}/*", f"the denial names resource {resource!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# SetTypeConfiguration denial names a wildcard CloudFormation ARN instead of the registered type's ARN

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetTypeConfiguration

## Description
Cause 1 of 1: the AccessDenied message for SetTypeConfiguration reports the wrong resource.
AWS: when a caller's policy grants cloudformation:SetTypeConfiguration only on one registered type and the call targets a different type, the refusal names the requested type's own ARN with a `/*` suffix — the message resource is `<type-arn>/*`, where <type-arn> is the arn:<partition>:cloudformation:<region>:<account>:type/resource/<TypeName> of the type named in the request. The message is of the form `User: <caller-arn> is not authorized to perform: cloudformation:SetTypeConfiguration on resource: <type-arn>/* because no identity-based policy allows the cloudformation:SetTypeConfiguration action` (fixed text as quoted; caller ARN and type ARN come from the request). Smithy (cloudformation): SetTypeConfiguration models CFNRegistryException/TypeNotFoundException only, so the denial arrives as the service-common AccessDenied — recorded behavior only for the resource rendering.
Emulator: the denial is raised, but its resource is the account-level wildcard `arn:aws:cloudformation:<region>:<account>:*` instead of the type ARN with its `/*` suffix.
Why: a client or operator reading the denial cannot tell which registered type was refused; tooling that parses the resource out of an AccessDenied message to retry or to widen a policy resolves the wrong ARN.
Fix: the resource-ARN rendering in the cloudformation SetTypeConfiguration handler's authorization/denial path — it must build the ARN from the requested type, not emit a service wildcard.
Traces: cloudformation__iam.set-type-configuration-grant-on-another-type-denied.

## Evidence
Expected (AWS): the denial's resource is `<type-arn>/*` for the type named in the request.
Actual (emulator): `AssertionError: the denial names resource 'arn:aws:cloudformation:us-west-2:000000000000:*'`. The region and account in that string are this run's values; the defect is that the type ARN and its `/*` suffix are replaced by a bare `:*` wildcard.

## Steps to Reproduce
1. Register two private resource types.
2. Create a role whose policy allows cloudformation:SetTypeConfiguration only on the first type's ARN; assume it.
3. Call SetTypeConfiguration for the second type.
4. Read the AccessDenied message's `on resource:` clause — it is the account wildcard rather than the second type's ARN followed by `/*`.
