Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation.changeset-delete-invalid-status-rejected
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation.changeset-delete-invalid-status-rejected|_client_error#34|AssertionError|raise AssertionError(f"expected {what} to be rejected, but the call succeeded")
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 84ac47bce046c7a13e4529b856e5c9f518b4fd7e

# cloudformation: DeleteChangeSet of a change set in ExecutionStatus EXECUTE_COMPLETE succeeds instead of being refused InvalidChangeSetStatus

> _Note: this issue was identified against the code base at commit `84ac47bce046c7a13e4529b856e5c9f518b4fd7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteChangeSet

## Description
One net-new root cause, grounded in a failing behavioral check this report marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: once an UPDATE change set has been executed and its stack has settled, DeleteChangeSet on that change set is accepted (HTTP 200, empty body) where AWS refuses it on the change set's execution status. The in-flight leg of the same check passes — a delete attempted while the change set is EXECUTE_IN_PROGRESS IS refused with the right code and message — so the gate exists but stops applying once execution finishes.
  AWS: Smithy (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json): DeleteChangeSet takes ChangeSetName (@required, ChangeSetNameOrId, @length 1..1600) plus optional StackName, returns an empty output, and models exactly one error — InvalidChangeSetStatusException, httpError 400, awsQueryError code `InvalidChangeSetStatus`. The recorded behavior for a change set whose ExecutionStatus has reached EXECUTE_COMPLETE is that refusal: HTTP 400, error code `InvalidChangeSetStatus`, message `Cannot delete ChangeSet in execution status EXECUTE_COMPLETE`. Message rule: the fixed text is `Cannot delete ChangeSet in execution status `; its only variable part is the change set's current ExecutionStatus as the service holds it (the same template produces `... EXECUTE_IN_PROGRESS` for the in-flight case this emulator already gets right). The rejected delete must also leave the change set intact — the check re-reads it with DescribeChangeSet by ARN and expects the record to still resolve.
  Emulator: the call returns successfully, so the check fails with `AssertionError: expected DeleteChangeSet of an executed change set to be rejected, but the call succeeded`. The earlier assertions in the same check — `InvalidChangeSetStatus` / `Cannot delete ChangeSet in execution status EXECUTE_IN_PROGRESS` during execution, and the deletability of a never-executed control change set on the same stack — all pass.
  Why: a client cannot tell a plan CloudFormation still holds from one it has discarded. Tooling that deletes change sets defensively and treats `InvalidChangeSetStatus` as "this one is spent, leave it" takes the wrong branch, and the executed record — the stack's audit of the change it actually applied — is removed by a call AWS never honours.
  Fix: the ExecutionStatus gate in the DeleteChangeSet handler, which must treat every change set whose execution has started (EXECUTE_IN_PROGRESS and the terminal EXECUTE_COMPLETE alike) as undeletable, and must not mutate the stored change set when it refuses.
  Note for the fixer: the fixed issue 20261121T053932Z-cloudformation-deletechangeset-of-an-executed-execute-complete-update.md claimed this exact behavior; this replay shows the EXECUTE_COMPLETE leg diverging again, so the gate needs re-checking rather than re-discovering. Several OPEN issues pull in the opposite direction for the `cdk deploy` flow (for example 20261120T150300Z-cloudformation-deletechangeset-refuses-an-executed-change-set-so.md and 20261219T011455Z-cloudformation-iam-lambda-s3-reopens-deletechangeset-still-refuses.md), so whatever discriminator those flows need must be preserved while this check's direct CreateChangeSet/ExecuteChangeSet/DeleteChangeSet-by-ARN sequence is refused.

Traces: behavioral check cloudformation.changeset-delete-invalid-status-rejected (failing assertion at its line 160/186).

## Evidence
Behavioral check cloudformation.changeset-delete-invalid-status-rejected [mismatch], replayed against the emulator.

Passing legs: a never-executed UPDATE change set on the same stack is deletable and then reads back as `ChangeSetNotFound` / `ChangeSet [<id>] does not exist`; the second change set reaches CREATE_COMPLETE; after ExecuteChangeSet it reports ExecutionStatus EXECUTE_IN_PROGRESS and DeleteChangeSet there is refused with code `InvalidChangeSetStatus` and message `Cannot delete ChangeSet in execution status EXECUTE_IN_PROGRESS`; SignalResource releases the CreationPolicy WaitCondition and the stack reaches UPDATE_COMPLETE with the change set at ExecutionStatus EXECUTE_COMPLETE.

Failing step: DeleteChangeSet(ChangeSetName=<the change set's ARN>, StackName=<stack name>) once ExecutionStatus is EXECUTE_COMPLETE.
  Expected (AWS, recorded): HTTP 400, error code `InvalidChangeSetStatus`, message `Cannot delete ChangeSet in execution status EXECUTE_COMPLETE` (fixed text `Cannot delete ChangeSet in execution status `, variable part = the change set's current ExecutionStatus), and the change set still resolvable by ARN afterwards.
  Actual (emulator): the call succeeds — no error at all.
  Failure text: `File "check_cloudformation_changeset_delete_invalid_status_rejected.py", line 160, in run / final_code, final_msg = _client_error(... ) / line 186, in _client_error / raise AssertionError(f"expected {what} to be rejected, but the call succeeded") / AssertionError: expected DeleteChangeSet of an executed change set to be rejected, but the call succeeded`.

Stack name, change-set name and ARN in the run are per-run generated values filling the templates; the requirements are the 400 status, the `InvalidChangeSetStatus` code, the message template above, and the change set surviving the refusal.

## Steps to Reproduce
1. CreateStack with a template holding an SNS topic (DisplayName "v1") and let it reach CREATE_COMPLETE.
2. CreateChangeSet(StackName=<stack>, ChangeSetName=<name2>, ChangeSetType=UPDATE, TemplateBody=<topic DisplayName "v2" plus an AWS::CloudFormation::WaitCondition with CreationPolicy ResourceSignal Count 1>); wait for Status CREATE_COMPLETE and keep its `Id` (ARN).
3. ExecuteChangeSet(ChangeSetName=<ARN>, StackName=<stack>); poll DescribeChangeSet until ExecutionStatus is EXECUTE_IN_PROGRESS. DeleteChangeSet(ChangeSetName=<ARN>, StackName=<stack>) here is correctly refused `InvalidChangeSetStatus` / `Cannot delete ChangeSet in execution status EXECUTE_IN_PROGRESS`.
4. SignalResource(StackName=<stack>, LogicalResourceId="Waiter", UniqueId=<any>, Status=SUCCESS); wait for the stack to reach UPDATE_COMPLETE and the change set to reach ExecutionStatus EXECUTE_COMPLETE.
5. DeleteChangeSet(ChangeSetName=<ARN>, StackName=<stack>). AWS refuses with HTTP 400 `InvalidChangeSetStatus` / `Cannot delete ChangeSet in execution status EXECUTE_COMPLETE`; the emulator accepts it. This is the divergence.
6. DescribeChangeSet(ChangeSetName=<ARN>, StackName=<stack>) must still resolve the change set after the refusal.
7. Re-replay behavioral check cloudformation.changeset-delete-invalid-status-rejected to confirm the fix.
