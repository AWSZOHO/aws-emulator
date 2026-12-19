Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation.deploy-cdk-cross-stack-export-ordering-and-in-use-guard
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation.deploy-cdk-cross-stack-export-ordering-and-in-use-guard|run#41|AssertionError|assert update_reason == expected_update_reason, (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 2d9edd99488b9b61d45969787add6af80f49d799

# cloudformation: a stack update refused because its export is in use records 'User Initiated' as the stack status reason instead of the 'Update canceled. Cannot update export ... as it is in use by ...' message

> _Note: this issue was identified against the code base at commit `2d9edd99488b9b61d45969787add6af80f49d799`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
One net-new root cause, filed for the service heading `cloudformation`.

=== Cause 1 of 1: the export-in-use refusal of UpdateStack leaves no reason text on the stack — the latest stack status reason still reads the in-progress 'User Initiated' ===
AWS: CloudFormation guards cross-stack exports. When stack A publishes an Output with an `Export.Name` and stack B consumes it via `Fn::ImportValue`, an UpdateStack on A that changes or removes the exported value is cancelled, the stack ends UPDATE_ROLLBACK_COMPLETE, and the stack-level status reason for the cancelled operation is, word for word, `Update canceled. Cannot update export <export-name> as it is in use by <importing-stack-name>.` The fixed text is `Update canceled. Cannot update export `, ` as it is in use by ` and the terminating `.`; the two variable parts are the export name taken from the producer's Output `Export.Name` and the NAME of the stack that currently imports it (when several import it, AWS names them). Smithy: cloudformation#Stack.StackStatusReason is documented as the "Success/failure message associated with the stack status", and cloudformation#Output carries the `ExportName` member that makes an output an export. `User Initiated` is AWS's own reason, but it is the reason AWS writes on the UPDATE_IN_PROGRESS row that OPENS a caller-initiated update — never the terminal reason of an update CloudFormation itself cancelled.
Emulator: the update is refused (the CDK deploy of the producer exits non-zero), but the producer stack's latest status reason reads `User Initiated`. The export-in-use cancellation message is never produced, so nothing on the stack names the export or the importing stack, and a reader cannot tell a cancelled-because-in-use update apart from an update that is merely under way.
Why: a client that updates a producer stack and reads the refusal from DescribeStacks/DescribeStackEvents gets a reason that neither classifies the failure nor names the blocking consumer. Tooling that parses the reason to report "export X is still imported by Y" (CDK, cfn-deploy wrappers, CI gates) reports nothing actionable, and a human sees an in-progress reason on a stack that is not progressing.
Fix: CloudFormation's UpdateStack handler and its stack-event/status-reason recording in the cloudformation service crate — the export-in-use pre-flight that cancels the update must stamp the cancellation message (with the export name and the importing stack name filled in from state) as the stack's StackStatusReason and on the corresponding stack-level event, instead of leaving the caller-initiated `User Initiated` reason in place.
Traces: cloudformation.deploy-cdk-cross-stack-export-ordering-and-in-use-guard.

## Evidence
Replay report, service heading `cloudformation`:

#### [mismatch] cloudformation.deploy-cdk-cross-stack-export-ordering-and-in-use-guard
  File "check_cloudformation_deploy_cdk_cross_stack_export_ordering_and_in_use_guard.py", line 124, in run
    assert update_reason == expected_update_reason
  AssertionError: Producer's refusal reason was 'User Initiated', expected 'Update canceled. Cannot update export <producer-stack>:<exported-output-logical-name> as it is in use by <consumer-stack>.'

expected (AWS): after the producer's exported Output value is changed while the consumer still imports it, the producer's latest stack status reason is `Update canceled. Cannot update export <export-name> as it is in use by <importing-stack-name>.` (fixed text; export name and importing stack name come from the request and from state).
actual (emulator): `User Initiated` — the reason AWS writes only on the UPDATE_IN_PROGRESS row that opens a user-initiated update.

The refusal itself does happen (the producer deploy exits non-zero); only the recorded reason diverges.

## Steps to Reproduce
Boot the emulator and run the behavioral suite (run_behavioral_suite), or reproduce directly with a botocore `cloudformation` client pointed at the emulator endpoint:

1. CreateStack 'producer' from a template whose Outputs declare an exported value, e.g. Outputs: {Exported: {Value: <some string>, Export: {Name: 'producer:Exported'}}}; wait for CREATE_COMPLETE.
2. CreateStack 'consumer' from a template that consumes it with {"Fn::ImportValue": "producer:Exported"}; wait for CREATE_COMPLETE.
3. UpdateStack 'producer' with the same template but a different value for the exported Output.
4. Poll describe_stacks(StackName='producer') / describe_stack_events and read the latest stack-level status reason.

Observe `User Initiated` instead of `Update canceled. Cannot update export producer:Exported as it is in use by consumer.`
