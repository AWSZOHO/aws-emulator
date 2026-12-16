Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudtrail.deploy-trail-name-change-replaces-the-trail-and-deletes-the-old-one cloudformation__cloudtrail.deploy-trail-rename-outside-the-name-pattern-rejected-and-rolls-back-to-the-original-trail cloudformation__cloudtrail.update-stack-returned-stack-id-matches-the-audited-update-event cloudformation__cloudtrail.update-stack-without-changes-rejected-and-audited-with-its-error
Issue-Key: cloudformation__cloudtrail.deploy-trail-name-change-replaces-the-trail-and-deletes-the-old-one|until#14|Timeout|time.sleep(2)
Issue-Key: cloudformation__cloudtrail.deploy-trail-rename-outside-the-name-pattern-rejected-and-rolls-back-to-the-original-trail|run#17|AssertionError|assert status == "UPDATE_ROLLBACK_COMPLETE", f"invalid rename ended {status!r}"
Issue-Key: cloudformation__cloudtrail.update-stack-returned-stack-id-matches-the-audited-update-event|run#21|AssertionError|assert record["responseElements"] == {"stackId": returned}, (
Issue-Key: cloudformation__cloudtrail.update-stack-without-changes-rejected-and-audited-with-its-error|run#28|AssertionError|assert passed["requestParameters"] == {"stackName": name}, "the accepted update does not audit the stack name"
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: db62a63a29ba7078a650bae01b9dc7103edd4af0

# CloudFormation trail-stack updates never settle or never roll back, and UpdateStack audit records carry the wrong request/response bodies (4 causes)

> _Note: this issue was identified against the code base at commit `db62a63a29ba7078a650bae01b9dc7103edd4af0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Four net-new root causes in cloudformation__cloudtrail. Each must be closed before submitting.

Cause 1 of 4: a stack update that CHANGES the name of an AWS::CloudTrail::Trail never settles.
AWS: renaming a trail in a template is a replacement — CloudFormation creates the new trail, deletes the old one and the stack reaches UPDATE_COMPLETE, after which only the new trail name exists. Recorded behavior only (the Smithy model has no stack-settling semantics).
Emulator: the check is killed at 60s ("Check timed out after 60.0s") — the stack never reaches a terminal status.
Why: a client waiting on stack_update_complete hangs forever and can never learn whether the replacement happened.
Fix: the UpdateStack/stack-provisioning state machine for AWS::CloudTrail::Trail replacement. Closely related open issue 20261209T124555Z-cloudformation-cloudtrail-a-cloudformation-stack-update-of-an-aws-cloudtrail.md covers the in-place update variant; it does not cover this rename/replacement path.
Traces: cloudformation__cloudtrail.deploy-trail-name-change-replaces-the-trail-and-deletes-the-old-one.

Cause 2 of 4: a stack update whose new trail name violates the trail-name pattern is ACCEPTED instead of failing and rolling back.
AWS: CreateTrail refuses a name outside ^[A-Za-z0-9][A-Za-z0-9._-]{2,127}$ with InvalidTrailNameException (Smithy: cloudtrail CreateTrail errors include InvalidTrailNameException, client, HTTP 400), so the stack update fails and ends UPDATE_ROLLBACK_COMPLETE with the original trail intact.
Emulator: the update ends 'UPDATE_COMPLETE' — the invalid name was provisioned and nothing rolled back.
Why: a client learns a malformed resource name is fine; the stack and the account drift from what AWS would allow.
Fix: the resource provider for AWS::CloudTrail::Trail must surface CreateTrail's name validation to the stack engine, and the engine must roll back on a failed resource update.
Traces: cloudformation__cloudtrail.deploy-trail-rename-outside-the-name-pattern-rejected-and-rolls-back-to-the-original-trail.

Cause 3 of 4: the audited UpdateStack record's responseElements carries an extra member.
AWS: the CloudTrail record for UpdateStack has responseElements holding exactly the returned stack id — {"stackId": "<the StackId UpdateStack returned>"} — and nothing else. Recorded behavior only.
Emulator: responseElements keys are ['operationId', 'stackId'] — an operationId AWS does not put there.
Why: a consumer that compares responseElements to the returned StackId (or treats the record as the API response shape) sees a member the real service never emits.
Fix: the CloudTrail record serializer for cloudformation UpdateStack.
Traces: cloudformation__cloudtrail.update-stack-returned-stack-id-matches-the-audited-update-event.

Cause 4 of 4: the audited UpdateStack record's requestParameters does not hold the stack name.
AWS: for an accepted UpdateStack the record's requestParameters is {"stackName": "<the name sent>"} (plus the other members actually sent). Recorded behavior only.
Emulator: requestParameters is not {"stackName": <name>} — the accepted update does not audit the stack name it was called with.
Why: an audit consumer cannot tell which stack was updated.
Fix: the CloudTrail record serializer for cloudformation UpdateStack's requestParameters.
Traces: cloudformation__cloudtrail.update-stack-without-changes-rejected-and-audited-with-its-error.

## Evidence
Cause 1 — expected a terminal UPDATE_COMPLETE after the rename; actual "Check timed out after 60.0s".
Cause 2 — expected status UPDATE_ROLLBACK_COMPLETE; actual AssertionError: invalid rename ended 'UPDATE_COMPLETE'.
Cause 3 — expected responseElements == {"stackId": <returned StackId>}; actual AssertionError: responseElements keys ['operationId', 'stackId'] do not hold exactly the returned stackId.
Cause 4 — expected requestParameters == {"stackName": <name>}; actual AssertionError: the accepted update does not audit the stack name.

## Steps to Reproduce
Cause 1: deploy a stack with an AWS::CloudTrail::Trail, then update the template with a different trail name and wait for a terminal stack status.
Cause 2: update the same stack with a trail name outside the trail-name pattern and read the final stack status.
Causes 3-4: call UpdateStack on a CloudFormation stack (one accepted change and one no-op change), then read the UpdateStack record from cloudtrail LookupEvents and inspect requestParameters and responseElements.
