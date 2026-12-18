Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ssm.cdk-deploy-parameters-are-reused-until-no-previous-parameters
Issue-Key: cloudformation__ssm.cdk-deploy-parameters-are-reused-until-no-previous-parameters|run#11|AssertionError|assert rc == 0, f"deploy {variant} {flags!r} exited {rc}; output tail {out[-800:]!r}"
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ssm#AmazonSSM
Issue-Commit: 0886ae4e81bd8d320a0d60db9f090c175d64afb9

# cloudformation__ssm: DeleteChangeSet refuses a change set in ExecutionStatus EXECUTE_COMPLETE, so the third `cdk deploy` of a stack (the `--no-previous-parameters` redeploy) exits 1 before submitting anything

> _Note: this issue was identified against the code base at commit `0886ae4e81bd8d320a0d60db9f090c175d64afb9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteChangeSet

## Description
Cause 1 of 1: DeleteChangeSet on a change set whose execution has already been CARRIED OUT onto a stack that already existed (ExecutionStatus EXECUTE_COMPLETE on an UPDATE-type change set) is refused with HTTP 400 InvalidChangeSetStatus instead of succeeding with an empty HTTP 200, so the spent plan is never discarded and every tool that tidies up a stale change set before planning a new one hard-fails. Failing check: cloudformation__ssm.cdk-deploy-parameters-are-reused-until-no-previous-parameters.

AWS: Smithy (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json): DeleteChangeSet input ChangeSetName (ChangeSetNameOrId, @required, @length 1..1600, pattern ^[a-zA-Z][-a-zA-Z0-9]*|arn:[-a-zA-Z0-9:/]*$) plus optional StackName; output shape DeleteChangeSetOutput has NO members, i.e. an empty 200 body; the operation models exactly ONE error, InvalidChangeSetStatusException (httpError 400, awsQueryError code InvalidChangeSetStatus), documented as "The specified change set can't be used to update the stack. For example, the change set status might be CREATE_IN_PROGRESS, or the stack status might be UPDATE_IN_PROGRESS." — i.e. the modelled refusal is for a record still IN FLIGHT. The operation's own documentation states the intent: "Deletes the specified change set. Deleting change sets ensures that no one executes the wrong change set. If the call successfully completes, CloudFormation successfully deleted the change set." Nothing in the model makes any ExecutionStatus value undeletable (the enum is UNAVAILABLE | AVAILABLE | EXECUTE_IN_PROGRESS | EXECUTE_COMPLETE | EXECUTE_FAILED | OBSOLETE). Recorded behavior: against real AWS this check's three successive `cdk deploy` runs of the same stack all exit 0 — the CDK CLI deletes the change set the previous deploy left behind (EXECUTE_COMPLETE on an existing stack) before creating the next one, and AWS accepts that delete.

Emulator: answers HTTP 400 InvalidChangeSetStatus with the message "Cannot delete ChangeSet in execution status EXECUTE_COMPLETE". Message anatomy: the fixed text is "Cannot delete ChangeSet in execution status " followed by the stored ExecutionStatus value read off the record (the only variable part); it is the emulator's own wording, and for this request class AWS returns no error at all. The CDK CLI surfaces the raw message and exits 1 before submitting the new change set, so the stack is left at its previous revision.

Why: create / execute / delete is the normal change-set lifecycle and is exactly what `cdk deploy` performs on every redeploy of an existing stack. A client relying on AWS's behavior sees an already-deployed stack become undeployable: here deploy 1 (CREATE, whose change set IS discardable because it created its stack) and deploy 2 (UPDATE, which leaves an EXECUTE_COMPLETE change set on a pre-existing stack) succeed, and deploy 3 fails on the cleanup of deploy 2's change set — so the `--no-previous-parameters` fallback to the template default is never applied, DescribeStacks keeps reporting the previous parameter values and the SSM parameters the stack writes keep the previous Greeting. A client that classifies InvalidChangeSetStatus as "stack busy, retry later" loops on a request that can never succeed.

Fix: the DeleteChangeSet handler's discardability gate — services/service-com-amazonaws-cloudformation-cloudformation/src/ops/delete_change_set.rs (the `!change_set.record_is_discardable()` branch) and the predicate it calls, StoredChangeSet::record_is_discardable in services/service-com-amazonaws-cloudformation-cloudformation/src/state/change_set.rs, whose final clause `self.created_its_stack || !self.execution_carried_out()` is what makes an executed UPDATE change set undeletable. A change set whose execution has reached a TERMINAL state (EXECUTE_COMPLETE, EXECUTE_FAILED, OBSOLETE, and AVAILABLE/UNAVAILABLE once creation has settled) must be discarded and answered 200 with the empty DeleteChangeSetOutput, whether or not it created its stack; the modelled InvalidChangeSetStatusException (and the message built by state::cannot_delete_change_set) must be kept only for a record still in flight — creation not settled, or EXECUTE_IN_PROGRESS.

Related OPEN issues that do NOT carry this check's replay key (so they do not cover it): 20261120T150300Z-cloudformation-deletechangeset-refuses-an-executed-change-set-so.md, 20261120T150929Z-cloudformation-s3-deletechangeset-refuses-a-change-set-in.md and 20261121T003214Z-cloudformation-deletechangeset-refuses-an-executed-change-set-so-b908f3.md report the same refusal under other service headings; none of them replays cloudformation__ssm.cdk-deploy-parameters-are-reused-until-no-previous-parameters, so this issue carries it.

Traces: cloudformation__ssm.cdk-deploy-parameters-are-reused-until-no-previous-parameters.

## Evidence
Behavioral suite replay against the emulator, service heading `cloudformation__ssm` (the check is marked neither ALREADY FILED nor OWNED):

[mismatch] cloudformation__ssm.cdk-deploy-parameters-are-reused-until-no-previous-parameters
  File "check_cloudformation__ssm_cdk_deploy_parameters_are_reused_until_no_previous_parameters.py", line 50, in run
    assert rc == 0, f"deploy {variant} {flags!r} exited {rc}; output tail {out[-800:]!r}"
  AssertionError: deploy 3 ['--no-previous-parameters'] exited 1; output tail '\n\u2728  Synthesis time: 1.91s\n\nCannot delete ChangeSet in execution status EXECUTE_COMPLETE\n'

Expected (the check's contract, and what real AWS does): each of the three `cdk deploy` runs exits 0; after deploy 3 DescribeStacks reports Parameters == {"Greeting": "default-value"} and the three SSM copies <prefix>-1..3 all hold "default-value". Deploys 1 and 2 pass, so the stack and the first two parameter copies are correct; the run ends at deploy 3's pre-create cleanup call.

Requirement vs emulator, for the underlying call:
  Expected: DeleteChangeSet(ChangeSetName=<the change set deploy 2 executed>, StackName=<stack>) -> HTTP 200, empty DeleteChangeSetResult body, record discarded.
  Actual:   HTTP 400, error code InvalidChangeSetStatus, message "Cannot delete ChangeSet in execution status EXECUTE_COMPLETE" (fixed text "Cannot delete ChangeSet in execution status " + the record's stored ExecutionStatus).

Emulator source of the refusal: services/service-com-amazonaws-cloudformation-cloudformation/src/ops/delete_change_set.rs lines 196-207 (returns InvalidChangeSetStatusException with state::cannot_delete_change_set(&change_set.execution_status)); the predicate is StoredChangeSet::record_is_discardable, services/service-com-amazonaws-cloudformation-cloudformation/src/state/change_set.rs lines 359-367; the message template is state.rs lines 4378-4380 (`format!("Cannot delete ChangeSet in execution status {execution_status}")`).

Stack names, parameter prefixes, account, region and synthesis times above are per-run values; the requirement is the 200-with-empty-body for DeleteChangeSet on a change set whose execution has reached a terminal status.

## Steps to Reproduce
1. Stage the suite's `cdk_parameters` CDK app (one CfnParameter `Greeting` with default "default-value", copied into N SSM parameters named <prefix>-1..N, N = the `variant` context value).
2. `cdk deploy <stack> --require-approval never --parameters <stack>:Greeting=first --context variant=1` — succeeds; the stack is CREATED by a ChangeSetType=CREATE change set, which the emulator does treat as discardable.
3. `cdk deploy <stack> --require-approval never --context variant=2` — succeeds; this is an UPDATE of an existing stack, so it leaves a change set with ExecutionStatus=EXECUTE_COMPLETE whose `created_its_stack` is false.
4. `cdk deploy <stack> --require-approval never --no-previous-parameters --context variant=3` — the CLI first deletes the change set left by step 3. Against AWS that DeleteChangeSet returns HTTP 200 with an empty body and the deploy proceeds; against the emulator it returns HTTP 400 InvalidChangeSetStatus "Cannot delete ChangeSet in execution status EXECUTE_COMPLETE", the CLI exits 1, and nothing is submitted.
5. Equivalent direct API path: CreateChangeSet(ChangeSetType=UPDATE) on an existing stack, poll DescribeChangeSet to Status=CREATE_COMPLETE/ExecutionStatus=AVAILABLE, ExecuteChangeSet, wait for the stack to reach UPDATE_COMPLETE, then DeleteChangeSet on that change set — expect HTTP 200 with an empty DeleteChangeSetResult and the record gone.
6. Re-replay cloudformation__ssm.cdk-deploy-parameters-are-reused-until-no-previous-parameters to confirm: all three deploys exit 0, DescribeStacks reports Greeting=default-value after deploy 3, and <prefix>-1..3 all hold "default-value".
