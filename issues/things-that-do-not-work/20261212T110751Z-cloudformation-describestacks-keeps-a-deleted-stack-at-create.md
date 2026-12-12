Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-import-stack-as-provisioned-product
Issue-Step: task#12
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-import-stack-as-provisioned-product
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: cloudformation|DescribeStacks|2xx->2xx|$.DescribeStacksResponse.DescribeStacksResult.Stacks.member.LastOperations.member.OperationType
Issue-Related: 20261029T171940Z-cloudformation-change-set-previews-operation-events-and-the.md
Issue-Related: 20261209T145314Z-cloudformation-describestacks-never-reports-delete-complete-after-a.md
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: b9adc4026776a7467c1feadd04f26fc35d461acd

# cloudformation: DescribeStacks keeps a deleted stack at CREATE_COMPLETE, so deletion never becomes observable

> _Note: this issue was identified against the code base at commit `b9adc4026776a7467c1feadd04f26fc35d461acd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStacks

## Description
One net-new wire divergence in the emulated AWS CloudFormation service (sdkId cloudformation): after the stack behind an imported Service Catalog provisioned product is deleted, DescribeStacks keeps describing it as created, so a client polling for the delete to finish never sees a terminal state — the replay's poll was capped at 60s.

Cause 1 of 1: DeleteStack does not advance the stack record, and DescribeStacks keeps serving the creation-time snapshot instead of a deleted stack.
AWS: Smithy: DescribeStacks -> Stacks: list<Stack>; Stack.StackStatus is a required enum whose values include DELETE_IN_PROGRESS and DELETE_COMPLETE; Stack.DeletionTime is a timestamp documented "The time the stack was deleted"; Stack.LastOperations is documented "Information about the most recent operations performed on this stack". DeleteStack returns an empty output, i.e. the delete is asynchronous and is observed only through DescribeStacks. The recording shows that once the delete completes, DescribeStacks for that stack name returns StackStatus 'DELETE_COMPLETE', a DeletionTime timestamp (per-run clock value, marked shaped-not-asserted in the corpus), and a LastOperations member with OperationType 'DELETE_STACK' and an OperationId; the stack's other members (StackId, StackName, Description, Outputs, Tags, RollbackConfiguration, DeploymentConfig, DriftInformation, NotificationARNs) are unchanged. The stack name, stack id, output values and timestamps are per-run values; the requirement is the terminal status, the presence of DeletionTime and the DELETE_STACK last-operation entry.
Emulator: every DescribeStacks response for the deleted stack still reports StackStatus 'CREATE_COMPLETE', carries no DeletionTime, and reports LastOperations.member.OperationType 'CREATE_STACK' (with a CREATE_STACK OperationId); the step's wait-for-deletion poll therefore ran to its 60s cap without the stack ever reaching a terminal delete state.
Why: stack deletion is unobservable. Every SDK/CLI stack-delete waiter polls DescribeStacks for DELETE_COMPLETE, so a client that deletes a stack hangs until its own timeout and then reads the stack back as still created — it will not recreate the stack, will not release the name, and cleanup logic keyed off DeletionTime or the DELETE_STACK entry in LastOperations never fires. Anything layered on CloudFormation deletes — Service Catalog provisioned-product terminate/import flows included — stalls or proceeds against a stack it believes still exists.
Fix: the stack lifecycle in the CloudFormation state machine plus the DescribeStacks serializer — DeleteStack must move the stack record through DELETE_IN_PROGRESS to DELETE_COMPLETE, stamp DeletionTime, and append a DELETE_STACK entry to LastOperations; DescribeStacks must project those fields for a deleted stack instead of continuing to emit the creation snapshot. Note: the open issue 20261209T145314Z-cloudformation-describestacks-never-reports-delete-complete-after-a.md describes this same fault and names the same fixture step, but this replay reports the cluster with EMPTY owned_by (its divergence key now also covers StackStatus and LastOperations.member.OperationType), so the defect is still live and is re-filed here with the current replay key; a fixer should treat the two as the same root cause and close both.
Traces: servicecatalog-import-stack-as-provisioned-product#task#12.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, /__admin/health 200 and the :42075 data listener accepts; 435 steps: 367 passed, 60 mismatched, 8 blocked, 0 errored, score 84.4%, 29 divergence clusters). The cluster is verdict=mismatch, service=cloudformation, expected 200 / actual 200, stub_path EMPTY and owned_by EMPTY (reported net-new). cloudformation is bootstrapped (service-com-amazonaws-cloudformation-cloudformation is in get_bootstrap_status().bootstrapped).

servicecatalog-import-stack-as-provisioned-product#task#12, DescribeStacks (awsQuery; DescribeStacksResponse/DescribeStacksResult/Stacks/member):
  $: poll capped at 60s — the step polled DescribeStacks waiting for the deleted stack's terminal state and never reached it
  $.DescribeStacksResponse.DescribeStacksResult.Stacks.member.StackStatus: expected 'DELETE_COMPLETE', got 'CREATE_COMPLETE'
  $.DescribeStacksResponse.DescribeStacksResult.Stacks.member.DeletionTime: expected a timestamp ('<shaped-not-asserted>'), absent from the emulator's response
  $.DescribeStacksResponse.DescribeStacksResult.Stacks.member.LastOperations.member.OperationType: expected 'DELETE_STACK', got 'CREATE_STACK'
  (divergence_key service=cloudformation|DescribeStacks|status=200->200|keys=$,...DeletionTime,...LastOperations.member.OperationType,...StackStatus; affected_count 1. The remaining members matched: StackId, StackName 'sim2real-probe-sc-imp-0d2dd3d7', Description 'one string parameter', Outputs, Tags, RollbackConfiguration, DeploymentConfig, DriftInformation, NotificationARNs.)

Model evidence (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json, via smithy_query): Stack.StackStatus required enum including DELETE_IN_PROGRESS and DELETE_COMPLETE; Stack.DeletionTime timestamp "The time the stack was deleted"; Stack.LastOperations list "Information about the most recent operations performed on this stack"; Stack.CreationTime required timestamp.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it (cloudformation is bootstrapped).
2. Replay fixture servicecatalog-import-stack-as-provisioned-product up to step task#12: create a CloudFormation stack with one string parameter and one output, import it as a Service Catalog provisioned product, then delete the stack (DeleteStack directly, or terminate the provisioned product, which deletes the stack).
3. Poll DescribeStacks with that StackName. Observe that every response reports StackStatus 'CREATE_COMPLETE', no DeletionTime, and LastOperations.member.OperationType 'CREATE_STACK'; the wait is capped at 60s with no terminal delete state.
4. Expected: after the delete completes, DescribeStacks returns StackStatus 'DELETE_COMPLETE', a DeletionTime timestamp, and a LastOperations member with OperationType 'DELETE_STACK'.
5. Full sweep: replay_wire_corpus() reproduces the cluster; re-replay servicecatalog-import-stack-as-provisioned-product#task#12 to confirm the fix.
