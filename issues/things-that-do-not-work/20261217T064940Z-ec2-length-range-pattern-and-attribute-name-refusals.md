Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-fca-policy-disassociate-id-count-bound
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-fca-policy-disassociate-id-count-bound ec2-flex-cost-allocation-policy-delete-id-count-bounds ec2-flex-cost-allocation-policy-id-pattern-on-delete ec2-networking-flex-cost-allocation-policy-id-length-bounds ec2-flow-log-tag-field-key-length-bound ec2-flow-logs-integration-template-partition-frequency-values ec2-get-flex-cost-allocation-policy-versions-number-range ec2-networking-flex-cost-allocation-policy-versions-list-count-bounds ec2-instance-event-window-end-hour-range ec2-instance-event-window-start-hour-bounds ec2-instance-event-window-end-weekday-enum ec2-instance-event-window-start-weekday-enum ec2-modify-image-attribute-launch-permission-remove-group-value ec2-reset-fpga-image-attribute-unsupported-attribute-rejected ec2-spot-placement-scores-capacity-unit-type-enum ec2-spot-placement-target-capacity-range
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DisassociateNetworkingFlexCostAllocationPolicy|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DisassociateNetworkingFlexCostAllocationPolicy|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|DeleteNetworkingFlexCostAllocationPolicies|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|DeleteNetworkingFlexCostAllocationPolicies|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateFlowLogs|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateFlowLogs|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|GetFlowLogsIntegrationTemplate|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|GetFlowLogsIntegrationTemplate|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|GetNetworkingFlexCostAllocationPolicyVersions|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|GetNetworkingFlexCostAllocationPolicyVersions|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateInstanceEventWindow|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateInstanceEventWindow|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ModifyImageAttribute|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyImageAttribute|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|ResetFpgaImageAttribute|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ResetFpgaImageAttribute|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|GetSpotPlacementScores|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|GetSpotPlacementScores|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 1455b922fb81630a3eef9b5c72434e78f6fde40f

# ec2 length, range, pattern and attribute-name refusals answer ValidationError instead of the operation's own code

> _Note: this issue was identified against the code base at commit `1455b922fb81630a3eef9b5c72434e78f6fde40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateNetworkingFlexCostAllocationPolicy

## Description
10 causes. Same renderer as the enum issue, different constraint kinds: when a list is too long, a number is out of range, a string breaks a pattern or an attribute name is unknown, the emulator answers Error.Code 'ValidationError' with "N validation error(s) detected: Value '<v>' at '<path>' failed to satisfy constraint: Member must have length/value ...". EC2 answers a per-operation code and sentence instead, and in two cases keeps the 'validation error detected' shape but with a different code and a different inner clause.

Smithy: the constraints themselves are modelled (e.g. GetSpotPlacementScores.TargetCapacity @range min 1 max 2000000000; InstanceTypes @length max 1000), but every bound operation declares errors: [] -- the code and message are recorded behavior only, taken from each fixture's recorded response.

Cause 1 of 10: DisassociateNetworkingFlexCostAllocationPolicy, FcaPolicyAssociationIds over its 100-entry limit. AWS: 400, 'InvalidParameterValue', 'Value (list exceeds limit. Max limit: 100.) for parameter FcaPolicyAssociationIds is invalid.' -- fixed text 'Value (list exceeds limit. Max limit: ', '.) for parameter ', ' is invalid.'; variables are the limit and the parameter name. Emulator: 'ValidationError', "1 validation error detected: Value '101 items' at 'fcaPolicyAssociationIds' failed to satisfy constraint: Member must have length less than or equal to 100". Traces: ec2-fca-policy-disassociate-id-count-bound#task#2.

Cause 2 of 10: DeleteNetworkingFlexCostAllocationPolicies, FcaPolicyIds over its 50-entry limit. AWS: 400, 'InvalidParameterValue', 'Value (list size 51 exceeds maximum of 50) for parameter FcaPolicyIds is invalid.' -- note this operation words the same class differently from cause 1 ('list size N exceeds maximum of M'), so one shared template cannot serve both. Emulator: 'ValidationError' + the generic length report. Traces: ec2-flex-cost-allocation-policy-delete-id-count-bounds#task#3 (cluster of 4, also covering the policy-id pattern and length bounds).

Cause 3 of 10: CreateFlowLogs, TagFieldSpecifications[].TagKeys entry longer than 128 characters. AWS: 400, 'InvalidParameterValue', "1 validation error detected: Value '[<key>]' at 'tagFieldSpecifications.1.member.tagKeys' has an invalid format" -- AWS reports the whole list member with the offending key in brackets and the clause 'has an invalid format'. Emulator: 'ValidationError' + "Value '<key>' at 'tagFieldSpecifications.1.member.tagKeys.1.member' failed to satisfy constraint: Member must have length less than or equal to 128" -- wrong code, deeper path, different clause. Traces: ec2-flow-log-tag-field-key-length-bound#task#2.

Cause 4 of 10: GetFlowLogsIntegrationTemplate, AthenaIntegrations[].PartitionLoadFrequency outside its enum. AWS: 400, 'InvalidParameterValue', "1 validation error detected: Value 'hourly' at 'integrateServices.athenaIntegrations.1.member.partitionLoadFrequency' has an invalid format". Emulator: 'ValidationError' + '... failed to satisfy constraint: Member must satisfy enum value set: [none, daily, weekly, monthly]'. Traces: ec2-flow-logs-integration-template-partition-frequency-values#task#1.

Cause 5 of 10: GetNetworkingFlexCostAllocationPolicyVersions, VersionsToInclude entry below 1. AWS: 400, 'InvalidParameterValue', 'Value (0) for parameter VersionsToInclude is invalid.' -- fixed text with the rejected value and parameter name. Emulator: 'ValidationError' + "Value '0' at 'versionsToInclude.1.member' failed to satisfy constraint: Member must have value greater than or equal to 1". Traces: ec2-get-flex-cost-allocation-policy-versions-number-range#task#1 (cluster of 3, also covering the versions-list count bound).

Cause 6 of 10: CreateInstanceEventWindow, TimeRanges[].StartHour/EndHour out of range. AWS: 400, 'InvalidParameterValue'. Emulator: 'ValidationError'. Traces: ec2-instance-event-window-end-hour-range#task#2 (cluster of 4, start- and end-hour bounds).

Cause 7 of 10: CreateInstanceEventWindow, TimeRanges[].StartWeekDay/EndWeekDay outside its enum. Here the emulator's code is also wrong, and the message differs only in the order of the valid-value list: AWS renders 'enum value set: [tuesday, monday, sunday, wednesday, saturday, thursday, friday]' while the emulator renders the model's declaration order '[sunday, monday, tuesday, wednesday, thursday, friday, saturday]'. The valid-value list AWS prints is part of the required text, not a per-run value. Traces: ec2-instance-event-window-end-weekday-enum#task#1 (cluster of 4).

Cause 8 of 10: ModifyImageAttribute, LaunchPermission.Remove[].Group outside [all]. AWS: 400, Error.Code 'InvalidAMIAttributeItemValue' -- an AMI-specific code, not InvalidParameterValue -- with 'Invalid attribute item value "everyone " for UserGroup item type.' (fixed text 'Invalid attribute item value "', '" for ', ' item type.'; variables are the rejected value as sent and the attribute item type). Emulator: 'ValidationError' + the generic enum report. Traces: ec2-modify-image-attribute-launch-permission-remove-group-value#task#1.

Cause 9 of 10: ResetFpgaImageAttribute, Attribute outside [loadPermission]. AWS: 400, 'InvalidParameterValue', "FPGA image attribute name 'description' is invalid." -- fixed text "FPGA image attribute name '", "' is invalid." with the rejected attribute name. Emulator: 'ValidationError' + the generic enum report. Traces: ec2-reset-fpga-image-attribute-unsupported-attribute-rejected#task#1.

Cause 10 of 10: GetSpotPlacementScores, TargetCapacityUnitType outside its enum and TargetCapacity above its modelled maximum. AWS: 400, 'InvalidParameterValue', "Invalid value 'cores' for TargetCapacityUnitType." -- fixed text "Invalid value '", "' for ", '.'. Emulator: 'ValidationError' + the generic report. Traces: ec2-spot-placement-scores-capacity-unit-type-enum#task#2 (cluster of 3, also covering TargetCapacity 2000000001 against the modelled @range max 2000000000).

Why: clients cannot distinguish a malformed-input refusal from any other failure, and AMI/FPGA clients lose the specific codes ('InvalidAMIAttributeItemValue') they branch on. Causes 3, 4, 6 and 7 also show that even where AWS uses the 'validation error detected' shape, the emulator's code and inner clause differ, so no client-side string handling matches.

Fix: the ec2 crate's shared constraint-violation renderer and the affected operations' validation layers -- length/range/pattern violations must be mapped to the operation's own error code and message template (including AWS's valid-value ordering), not to a single generic 'ValidationError' body.

## Evidence
Representative (ec2-fca-policy-disassociate-id-count-bound#task#2): expected 400 Code 'InvalidParameterValue' / Message 'Value (list exceeds limit. Max limit: 100.) for parameter FcaPolicyAssociationIds is invalid.'; actual 400 Code 'ValidationError' / Message "1 validation error detected: Value '101 items' at 'fcaPolicyAssociationIds' failed to satisfy constraint: Member must have length less than or equal to 100". Nine further clusters diverge the same way on Code, each with the per-operation Message quoted in the description; ModifyImageAttribute expects 'InvalidAMIAttributeItemValue' rather than 'InvalidParameterValue'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Fixture ec2-fca-policy-disassociate-id-count-bound, step task#2: DisassociateNetworkingFlexCostAllocationPolicy with 101 FcaPolicyAssociationIds.
3. Read $.Response.Errors.Error.Code / .Message from the 400 body.
4. Repeat for each fixture#step in trace_ids (over-long lists, out-of-range numbers, over-long tag keys, unknown attribute names).
