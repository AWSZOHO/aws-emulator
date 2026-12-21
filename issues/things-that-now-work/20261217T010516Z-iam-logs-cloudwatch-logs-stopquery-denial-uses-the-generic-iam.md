Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam__logs.stop-query-scoped-to-its-log-group-denied-until-granted-on-any-resource
Issue-Key: iam__logs.stop-query-scoped-to-its-log-group-denied-until-granted-on-any-resource|run#25|AssertionError|assert got == expected, f"StopQuery under a log-group-scoped grant returned {got!r}, " \
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 083a48e06356866d50ffb75c8202cbaa7f700ff0

# CloudWatch Logs StopQuery denial uses the generic IAM template with an empty log-group ARN instead of Logs' own wording

> _Note: this issue was identified against the code base at commit `083a48e06356866d50ffb75c8202cbaa7f700ff0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopQuery

## Description
Cause 1 of 1: the AccessDeniedException message for StopQuery is rendered from the generic identity-policy template, and the resource it names is an empty log-group ARN.
AWS: logs:StopQuery takes no resource-level permission — a grant scoped to a log group does not authorize it, and the refusal is phrased in CloudWatch Logs' own account-level form: error code `AccessDeniedException` with the message `User with accountId: <account-id> is not authorized to perform StopQuery on resources .` — fixed text exactly as quoted (including the trailing ` .`), with <account-id> taken from the calling identity. Smithy (logs): StopQuery models InvalidParameterException/ResourceNotFoundException/ServiceUnavailableException, so the denial arrives as the service-common AccessDeniedException; the wording is recorded behavior only.
Emulator: the same code but the generic message `User: <caller-arn> is not authorized to perform: logs:StopQuery on resource: arn:aws:logs:<region>:<account>:log-group::log-stream: because no identity-based policy allows the logs:StopQuery action` — AWS's account-level sentence is replaced by the per-resource template, and the resource it prints is a malformed log-group ARN with empty group and stream segments.
Why: a client that matches on the message, or that reads the resource out of it to widen a policy, is given text AWS never emits and an ARN that names nothing.
Fix: the denial message rendering for the logs StopQuery handler's authorization step — it must use the account-level form and must not synthesise an empty log-group ARN for an operation with no resource-level permission.
Traces: iam__logs.stop-query-scoped-to-its-log-group-denied-until-granted-on-any-resource.

## Evidence
Expected (AWS): `('AccessDeniedException', 'User with accountId: <account-id> is not authorized to perform StopQuery on resources .')`.
Actual (emulator): `('AccessDeniedException', 'User: arn:aws:sts::000000000000:assumed-role/<role>/<session> is not authorized to perform: logs:StopQuery on resource: arn:aws:logs:us-west-2:000000000000:log-group::log-stream: because no identity-based policy allows the logs:StopQuery action')`. The account id, role and session names and the region are this run's values; the defect is the message form and the empty-segment ARN.

## Steps to Reproduce
1. Create a log group and start a Logs Insights query against it.
2. Create a role whose policy allows logs:StopQuery only on that log group's ARN; assume it.
3. Call StopQuery as that session and compare the AccessDeniedException message with AWS's account-level form.
