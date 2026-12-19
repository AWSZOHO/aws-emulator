Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__dynamodb.cdk-import-mapping-file-adopts-a-table-with-its-item-and-refuses-a-missing-one
Issue-Key: cloudformation__dynamodb.cdk-import-mapping-file-adopts-a-table-with-its-item-and-refuses-a-missing-one|run#43|AssertionError|assert rc == 0, f"the tagging deploy exited {rc}; output tail {out[-800:]!r}"
Issue-Finder-Service: com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.dynamodb#DynamoDB_20120810
Issue-Commit: 28d791996b64c70008b4d74023ec50ad027ed185

# cloudformation__dynamodb: REOPENS — DeleteChangeSet still refuses the change set `cdk deploy` just executed ("Cannot delete ChangeSet in execution status EXECUTE_COMPLETE"), so the tagging redeploy of an imported table exits 1

> _Note: this issue was identified against the code base at commit `28d791996b64c70008b4d74023ec50ad027ed185`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteChangeSet

## Description
REOPENS 20261120T150929Z-cloudformation-iam-lambda-s3-deletechangeset-refuses-the-change.md: its fix left the call refused.

Cause 1 of 1: DeleteChangeSet refuses a change set whose ExecutionStatus is EXECUTE_COMPLETE. The CDK CLI deletes the change set it has just executed as the final step of an UPDATE deploy, so `cdk deploy` prints the refusal and exits 1 even though the stack update itself was applied. Failing check id for this cause: cloudformation__dynamodb.cdk-import-mapping-file-adopts-a-table-with-its-item-and-refuses-a-missing-one.

AWS: Smithy (services/service-com-amazonaws-cloudformation-cloudformation) models DeleteChangeSet with a required ChangeSetName (ChangeSetNameOrId, @length 1-1600) plus an optional StackName, an EMPTY output shape (DeleteChangeSetOutput), and exactly ONE modeled error — InvalidChangeSetStatusException, errorKind client, httpError 400, awsQueryError code `InvalidChangeSetStatus` / httpResponseCode 400 — documented as 'The specified change set can't be used to update the stack. For example, the change set status might be CREATE_IN_PROGRESS, or the stack status might be UPDATE_IN_PROGRESS.' That refusal is therefore scoped to a change set still being created or a stack mid-update; EXECUTE_COMPLETE is a TERMINAL ExecutionStatus. Recorded behavior: DeleteChangeSet on an executed change set answers HTTP 200 with an empty body and no error message — which is exactly why the CDK CLI issues it unconditionally once ExecuteChangeSet has settled, and why `cdk deploy` of an already-existing stack exits 0 on AWS.

Emulator: the DeleteChangeSet status guard still refuses a change set in EXECUTE_COMPLETE and answers the emulator-authored sentence `Cannot delete ChangeSet in execution status EXECUTE_COMPLETE`. The whole sentence is invented fixed text; only the trailing status token is read from the stored ExecutionStatus. AWS emits no message, and no error at all, for a terminal-status change set. `cdk deploy` surfaces that line and exits 1 after the stack has already reached UPDATE_COMPLETE, so everything behind the deploy in the check (the stack status, the DynamoDB tag the deploy applies, and the TableId/item identity of the adopted table) is never reached.

Why: a client gets a FAILED deploy for a stack that actually reached its terminal UPDATE status, cannot distinguish a failed update from a failed plan cleanup, and its executed change sets accumulate forever because the documented cleanup call is permanently refused. Any pipeline gated on the CDK/CLI exit code fails on a successful deployment — here, a `cdk import` adoption flow that works right up to the tag-applying redeploy.

Fix: the DeleteChangeSet handler's status guard and the change-set state it reads — a change set in a terminal ExecutionStatus (EXECUTE_COMPLETE, EXECUTE_FAILED, OBSOLETE, as well as AVAILABLE/UNAVAILABLE) must be deleted and answered 200 with the empty DeleteChangeSetOutput; the InvalidChangeSetStatusException branch belongs only to a change set still CREATE_IN_PROGRESS/CREATE_PENDING or a stack in a mid-update status, and must then carry the modeled code `InvalidChangeSetStatus`.

Traces: cloudformation__dynamodb.cdk-import-mapping-file-adopts-a-table-with-its-item-and-refuses-a-missing-one, as an example. The same root cause is carried for OTHER service headings by the open issues 20261219T011455Z-cloudformation-iam-lambda-s3-reopens-deletechangeset-still-refuses.md, 20261120T150300Z-cloudformation-deletechangeset-refuses-an-executed-change-set-so.md, 20261120T150929Z-cloudformation-s3-deletechangeset-refuses-a-change-set-in.md, 20261121T003214Z-cloudformation-deletechangeset-refuses-an-executed-change-set-so-b908f3.md, 20261218T213153Z-cloudformation-ssm-deletechangeset-refuses-a-change-set-in--r2.md and 20261218T213442Z-cloudwatch-glue-lambda-logs-s3-stepfunct-cloudwatch-glue-lambda-logs-s3-stepfunctions-deletechangeset-refuses.md; none of them carries THIS check's replay key, and the resolved issues that did (20261120T150929Z-cloudformation-iam-lambda-s3-..., 20261121T053932Z-cloudformation-deletechangeset-of-an-executed-execute-complete-update.md, which asked for the opposite behavior) no longer own it.

## Evidence
Expected (AWS, from the model and the recording): after ExecuteChangeSet settles the stack to UPDATE_COMPLETE, DeleteChangeSet(ChangeSetName=<the executed change set>) answers HTTP 200 with an empty body and no message, and `cdk deploy --require-approval never` exits 0; the stack then reads UPDATE_COMPLETE and the DynamoDB table carries the stack-level tag the deploy added.

Actual (emulator): AssertionError at check_cloudformation__dynamodb_cdk_import_mapping_file_adopts_a_table_with_its_item_and_refuses_a_missing_one.py line 145 — "the tagging deploy exited 1; output tail '\n\u2728  Synthesis time: 1.88s\n\nCannot delete ChangeSet in execution status EXECUTE_COMPLETE\n'". The earlier legs pass: the first (CREATE) deploy exits 0, `cdk import` of a missing table is refused with the FAILED change set and StatusReason 'Table: <name> does not exist.', and `cdk import` of the existing table reaches IMPORT_COMPLETE; only the UPDATE deploy that applies the tag exits 1. The refusal sentence 'Cannot delete ChangeSet in execution status EXECUTE_COMPLETE' is entirely emulator-authored fixed text with the stored ExecutionStatus token appended. The synthesis time, the generated stack/table names, hashes and request ids in the transcript are per-run values and are not part of the requirement.

Model citation: DeleteChangeSet input {ChangeSetName (required, ChangeSetNameOrId, length 1..1600, pattern ^[a-zA-Z][-a-zA-Z0-9]*|arn:[-a-zA-Z0-9:/]*$), StackName}, output DeleteChangeSetOutput (no members), errors [InvalidChangeSetStatusException: client, httpError 400, awsQueryError InvalidChangeSetStatus/400].

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-behavioral-aws-v1 suite.
2. Create a DynamoDB table out of band (CreateTable, PAY_PER_REQUEST, one item seeded), then `cdk deploy --require-approval never` a stack that does not yet contain it (exit 0).
3. `cdk import <stack> --resource-mapping <file>` mapping the Table logical id to that table so the stack reaches IMPORT_COMPLETE.
4. `cdk deploy --require-approval never` the same stack again with a stack-level tag added, so the CLI takes the UPDATE path: CreateChangeSet, ExecuteChangeSet to UPDATE_COMPLETE, then DeleteChangeSet on that same change set.
5. AWS: DeleteChangeSet answers 200 with an empty body and `cdk deploy` exits 0, the stack reads UPDATE_COMPLETE and ListTagsOfResource on the table shows the new tag. Emulator: the deploy prints 'Cannot delete ChangeSet in execution status EXECUTE_COMPLETE' and exits 1.
6. Without the CDK: CreateChangeSet on an existing stack, ExecuteChangeSet, poll DescribeStacks to UPDATE_COMPLETE, then DeleteChangeSet(ChangeSetName=<that change set>) — expect HTTP 200 and an empty body.
7. Re-replay cloudformation__dynamodb.cdk-import-mapping-file-adopts-a-table-with-its-item-and-refuses-a-missing-one to confirm.
