Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-automation-system-variables-resolve-to-the-run-account-and-region
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-automation-system-variables-resolve-to-the-run-account-and-region ssm-automation-rate-control-target-forms
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|GetAutomationExecution|2xx->2xx|$.AutomationExecution.StepExecutions[*].Outputs.OutputPayload[*]
Issue-Key: ssm|DescribeAutomationExecutions|2xx->2xx|$.AutomationExecutionMetadataList
Issue-Key: ssm|DescribeAutomationExecutions|2xx->2xx|$.AutomationExecutionMetadataList[*]
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: d0db5af99de2d11fba2310abe28cfc001ee0ed7b

# Automation step results diverge: executeScript OutputPayload is unwrapped and rate-control execution listings differ

> _Note: this issue was identified against the code base at commit `d0db5af99de2d11fba2310abe28cfc001ee0ed7b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomationExecution

## Description
Two divergences in what the Automation engine reports about a finished execution. TWO causes are bundled here; both are status 200 -> 200 body divergences.

--- Cause 1 of 2: aws:executeScript OutputPayload is not wrapped in the Payload envelope ---
AWS: for an aws:executeScript step, the OutputPayload entry in StepExecutions[].Outputs is the serialized step output wrapped in a single top-level 'Payload' object - the script's returned dictionary appears under the key Payload, and the JSON is emitted without spaces after ':' or ','. Recorded behavior: $.AutomationExecution.StepExecutions[0].Outputs.OutputPayload[0] is '{"Payload":{"execution":...,"account":...,"region":...,"partition":...,"dateForm":true,"dateTimeForm":true}}'.
Emulator: emits the script's returned dictionary at the top level with no Payload envelope, and with spaces after ':' and ',' - '{"execution": ..., "account": ..., "region": ..., "partition": ..., "dateForm": true, "dateTimeForm": true}'. The key names and values inside are correct; what is missing is the envelope AWS wraps them in.
Why: the documented way to consume an executeScript result is the output selector Step.Payload.<key> (and SDK/automation-document references of the form {{ Step.OutputPayload }} parsed for Payload). A client or a downstream step that reads .Payload.<key> out of OutputPayload finds nothing, because the emulator put <key> at the root - so every executeScript output chained into a later step resolves empty.
Fix: the aws:executeScript step runner's output serializer in the ssm service crate's automation engine - it must wrap the script's return value in {"Payload": ...} before writing OutputPayload (and emit compact JSON separators).
Traces: ssm-automation-system-variables-resolve-to-the-run-account-and-region#task#4.

--- Cause 2 of 2: DescribeAutomationExecutions returns a different set of executions for a rate-control run ---
AWS: after a rate-control (TargetParameterName) automation completes, DescribeAutomationExecutions filtered to that document returns the parent execution plus one child execution per resolved target value. The parent's AutomationExecutionMetadata carries its rate-control metadata - MaxConcurrency, MaxErrors, TargetParameterName and Targets [{Key 'ParameterValues', Values [<the target values>]}] - and each child carries ParentAutomationExecutionId, Target set to its own target value, and an empty Targets list. Recorded behavior: the listing for this run is {child(Target '<value>', ParentAutomationExecutionId <parent>), parent(MaxConcurrency '1', MaxErrors '0', TargetParameterName 'Hold', Targets [{Key 'ParameterValues', Values ['<value>']}])}.
Emulator: the comparison diverges on the list itself ($.AutomationExecutionMetadataList) and at positions [0], [1] and [2], i.e. the emulator does not return the same set of executions for the rate-control parent - the number of entries and which execution occupies each position differ from AWS, and the entries' rate-control metadata does not line up with the parent/child relationship AWS reports. Note explicitly: the differing AutomationExecutionId values of the child executions are per-run and are NOT the requirement; the requirement is that the listing contain exactly the parent plus one child per resolved target value, with the parent carrying MaxConcurrency/MaxErrors/TargetParameterName/Targets and each child carrying ParentAutomationExecutionId and its own Target.
Why: a client enumerates this listing to find the child executions of a rate-control run and to read the fan-out it actually performed. With a different entry set it cannot pair children to targets or read the concurrency/error budget the parent ran under.
Fix: the DescribeAutomationExecutions handler's listing projection and the rate-control fan-out records the automation engine writes for a parent execution.
Traces: ssm-automation-rate-control-target-forms#task#9.

## Evidence
Both causes are status 200 -> 200 body mismatches from the wire replay of trace set simparity-wire-aws-v1.

Cause 1 - ssm-automation-system-variables-resolve-to-the-run-account-and-region#task#4, GetAutomationExecution: $.AutomationExecution.StepExecutions[0].Outputs.OutputPayload[0] value_mismatch - expected '{"Payload":{"execution":"0b7bbfa0-b347-4c66-a39d-375a12e08665","account":"000000000000","region":"us-west-2","partition":"aws","dateForm":true,"dateTimeForm":true}}', got '{"execution": "0b7bbfa0-b347-4c66-a39d-375a12e08665", "account": "000000000000", "region": "us-west-2", "partition": "aws", "dateForm": true, "dateTimeForm": true}'. The execution id / account / region values match; only the Payload envelope and the JSON separators differ.

Cause 2 - ssm-automation-rate-control-target-forms#task#9, DescribeAutomationExecutions: diverging keys $.AutomationExecutionMetadataList, $.AutomationExecutionMetadataList[0], [1] and [2]. Expected [0] = {AutomationExecutionStatus 'Success', AutomationType 'Local', Mode 'Auto', ParentAutomationExecutionId <parent>, Target '<target value>', Targets [], ResolvedTargets {ParameterValues [], Truncated false}, LogFile '', Outputs {}}; expected [1] = the parent, additionally carrying MaxConcurrency '1', MaxErrors '0', TargetParameterName 'Hold' and Targets [{Key 'ParameterValues', Values ['<target value>']}]. The emulator's list does not present that same membership at those positions.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture ssm-automation-system-variables-resolve-to-the-run-account-and-region, step task#4 - start the automation whose aws:executeScript step returns the resolved {{global:ACCOUNT_ID}}/{{global:REGION}} system variables, then GetAutomationExecution and read $.AutomationExecution.StepExecutions[0].Outputs.OutputPayload[0]: the script's keys sit at the JSON root instead of under a 'Payload' object.
3. Cause 2: replay fixture ssm-automation-rate-control-target-forms, step task#9 - run the rate-control automation (TargetParameterName with MaxConcurrency/MaxErrors), then call DescribeAutomationExecutions filtered to that document and compare $.AutomationExecutionMetadataList: the parent-plus-one-child-per-target-value membership and the parent's rate-control metadata do not match.
