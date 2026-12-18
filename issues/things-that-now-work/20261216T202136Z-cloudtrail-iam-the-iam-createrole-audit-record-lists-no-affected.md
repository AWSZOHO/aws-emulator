Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudtrail__iam.create-role-with-malformed-trust-policy-rejected-and-audited-with-its-error
Issue-Key: cloudtrail__iam.create-role-with-malformed-trust-policy-rejected-and-audited-with-its-error|run#40|AssertionError|assert {"ResourceType": "AWS::IAM::Role", "ResourceName": role_name} in (
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# The IAM CreateRole audit record lists no affected resource

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRole

## Description
Cause 1 of 1: the CloudTrail record for an accepted iam CreateRole carries an empty Resources list, so the role it created is not named as an affected resource.

AWS: an accepted CreateRole is recorded in event history with a Resources entry {"ResourceType": "AWS::IAM::Role", "ResourceName": "<the RoleName sent>"} — fixed type string, name taken from the request. Recorded behavior only (the Smithy model does not describe audit records).

Emulator: the accepted call's Resources are [] — the record exists but names no resource.

Why: a client cannot find "what happened to this role" by resource lookup, and audit tooling that groups events by affected resource loses every role creation.

Fix: the CloudTrail record producer for iam CreateRole — populate Resources with the role's type and name.

Traces: cloudtrail__iam.create-role-with-malformed-trust-policy-rejected-and-audited-with-its-error.

## Evidence
Expected: {"ResourceType": "AWS::IAM::Role", "ResourceName": "<role name>"} among the record's Resources.
Actual: AssertionError "the accepted call's Resources are []".

## Steps to Reproduce
1. Call iam CreateRole once with a malformed trust policy (refused) and once with a valid one.
2. Read the accepted CreateRole record from cloudtrail LookupEvents and inspect its Resources list.
