Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__iam.create-resource-granted-under-cloudcontrol-prefix-denied cloudcontrol__iam.create-resource-role-arn-without-pass-role-denied
Issue-Key: cloudcontrol__iam.create-resource-granted-under-cloudcontrol-prefix-denied|_refused#26|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {out!r}")
Issue-Key: cloudcontrol__iam.create-resource-role-arn-without-pass-role-denied|_denial#26|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {out!r}")
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# Cloud Control API CreateResource is served without authorizing the cloudcontrol action or iam:PassRole on RoleArn

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateResource

## Description
Two net-new root causes, both in Cloud Control API's authorization step.

Cause 1 of 2: a grant written under the wrong action prefix is honoured.
AWS: cloudcontrol:CreateResource is authorized under the `cloudcontrol:` action prefix. A caller whose identity policy grants only the handler's underlying service actions (or names the resource-type actions rather than cloudcontrol:CreateResource) is refused with HTTP 403 and error code AccessDeniedException, message of the form `User: <caller-arn> is not authorized to perform: cloudcontrol:CreateResource on resource: <type-or-resource-arn> because no identity-based policy allows the cloudcontrol:CreateResource action` (fixed text as quoted; the caller ARN and resource come from the request). Smithy (cloudcontrol): CreateResource models no authorization error of its own, so the refusal arrives as the service-common AccessDeniedException — recorded behavior only for the wording.
Emulator: the call is served. CreateResource answers HTTP 200 with a ProgressEvent (`'OperationStatus': 'IN_PROGRESS'`, `'Operation': 'CREATE'`, an Identifier and a RequestToken) and the resource is created.
Why: least-privilege policies over Cloud Control are inert; a caller provisions any supported resource type regardless of what its policy names.
Fix: the authorization step of the cloudcontrol CreateResource handler.
Traces: cloudcontrol__iam.create-resource-granted-under-cloudcontrol-prefix-denied.

Cause 2 of 2: iam:PassRole is not required for the RoleArn handed to CreateResource.
AWS: when CreateResource carries a RoleArn, the caller must hold iam:PassRole on that role; without it the request is refused with HTTP 403 and error code AccessDeniedException whose message names `iam:PassRole` and the role ARN from the request. Recorded behavior only for the exact wording.
Emulator: the call is served — HTTP 200 with a ProgressEvent in `IN_PROGRESS`, no PassRole evaluation at all.
Why: a caller can make Cloud Control act with a role it was never permitted to pass, which is exactly the privilege escalation iam:PassRole exists to prevent.
Fix: the authorization step of the cloudcontrol CreateResource handler must resolve RoleArn and evaluate iam:PassRole for the signing principal before it starts the operation.
Traces: cloudcontrol__iam.create-resource-role-arn-without-pass-role-denied.

## Evidence
Expected (AWS): HTTP 403, error code `AccessDeniedException`, message naming the caller session and either `cloudcontrol:CreateResource` or `iam:PassRole` with the role ARN.
Actual (emulator), both causes: HTTP 200 with `{'ProgressEvent': {'TypeName': 'AWS::Logs::LogGroup', 'Identifier': '<name>', 'RequestToken': '<token>', 'Operation': 'CREATE', 'OperationStatus': 'IN_PROGRESS', ...}}`; the checks report `AssertionError: expected a refusal, the call succeeded` / `the call was expected to be refused but returned`. The identifiers, tokens and timestamps are this run's values only.

## Steps to Reproduce
1. Create a role whose policy grants the log-group handler's own actions but not cloudcontrol:CreateResource; assume it and call CreateResource for AWS::Logs::LogGroup. Observe HTTP 200.
2. Create a role with cloudcontrol:CreateResource but no iam:PassRole; call CreateResource with RoleArn set to another role. Observe HTTP 200 instead of 403 AccessDeniedException.
