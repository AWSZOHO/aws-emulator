Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-create-launch-template-accelerator-manufacturer-enum
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-create-launch-template-accelerator-manufacturer-enum ec2-create-launch-template-allowed-instance-types-count ec2-create-launch-template-excluded-instance-types-count-limit ec2-create-launch-template-instance-generations-values ec2-launch-template-accelerator-name-outside-allowed-values ec2-launch-template-allowed-instance-type-pattern-length-bound ec2-launch-template-amd-sev-snp-enum ec2-launch-template-bare-metal-off-enum-refused ec2-launch-template-burstable-performance-enum ec2-launch-template-excluded-instance-type-entry-length ec2-launch-template-excluded-instance-type-outside-charset ec2-launch-template-hostname-type-outside-allowed-values-refused ec2-launch-template-nested-virtualization-outside-enum-rejected ec2-create-launch-template-imds-ipv6-protocol-enum ec2-launch-template-auto-recovery-value-outside-its-enum-refused ec2-launch-template-metadata-http-endpoint-outside-enum ec2-launch-template-metadata-http-tokens-enum ec2-transit-gateway-vpc-attachment-ipv6-support-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateLaunchTemplate|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateLaunchTemplate|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateLaunchTemplateVersion|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateLaunchTemplateVersion|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateTransitGatewayVpcAttachment|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateTransitGatewayVpcAttachment|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 129d6a06bf6e85c35ddd8abd673a368617c1a816

# Launch-template and transit-gateway enum refusals answer ValidationError instead of EC2 InvalidParameterValue

> _Note: this issue was identified against the code base at commit `129d6a06bf6e85c35ddd8abd673a368617c1a816`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLaunchTemplate

## Description
Five net-new replay clusters show the same fault: when a request carries a value outside a modelled EC2 enum, the emulator refuses it with the generic Smithy constraint error (Code `ValidationError`, message `1 validation error detected: Value '<v>' at '<memberPath>' failed to satisfy constraint: Member must satisfy enum value set: [...]`) instead of EC2's own refusal (Code `InvalidParameterValue` and the per-parameter prose AWS words for that parameter). The ec2 Smithy model declares no operation errors at all (smithy_query query=operation on these ops returns "errors": []), so for the ec2Query protocol the refusal code and message are recorded behavior only; the enum value sets below are from the model.

Cause 1 of 5: CreateLaunchTemplate - InstanceRequirements.AcceleratorManufacturers outside its enum.
AWS: recorded behavior only - HTTP 400, `Response.Errors.Error.Code` = `InvalidParameterValue`, `Message` = "A value of ‘<value>’ is not valid for <wire-parameter-name>. Valid values are ‘nvidia’, ‘amd’, ‘amazon-web-services’, or ‘xilinx’." The fixed text is "A value of ‘’ is not valid for . Valid values are …" (note the curly quotes); the variable parts are the rejected value, taken from the request, and the hyphenated wire name of the parameter (accelerator-manufacturer). Smithy: com.amazonaws.ec2#AcceleratorManufacturer enum = [amazon-web-services, amd, nvidia, xilinx, habana].
Emulator: HTTP 400 with Code `ValidationError` and the generic message "1 validation error detected: Value 'acme' at 'launchTemplateData.instanceRequirements.acceleratorManufacturers.1.member' failed to satisfy constraint: Member must satisfy enum value set: [amazon-web-services, amd, nvidia, xilinx, habana]".
Why: an SDK or client that branches on the EC2 error code (retry/ignore on InvalidParameterValue, surface the parameter name to the user) sees a code EC2 never returns for this class, and the user-facing message names an internal member path rather than the API parameter.
Fix: the CreateLaunchTemplate request-validation layer in the ec2 crate - the enum check must raise EC2's InvalidParameterValue refusal rather than fall through to the generic Smithy constraint reporter.
Traces: fixture ec2-create-launch-template-accelerator-manufacturer-enum step task#1; this one cluster covers 19 recorded steps across 13 launch-template fixtures (allowed/excluded instance types, instance generations, amd-sev-snp, bare-metal, burstable-performance, hostname-type, nested-virtualization).

Cause 2 of 5: CreateLaunchTemplate - MetadataOptions.HttpProtocolIpv6 outside its enum.
AWS: recorded behavior only - HTTP 400, Code InvalidParameterValue, Message "A value of ‘<value>’ is not valid for http-protocol-ipv6. Valid values are ‘enabled’ or ‘disabled’." Fixed text as quoted, with curly quotes and the hyphenated wire parameter name `http-protocol-ipv6`; the only variable is the rejected value from the request. Smithy: LaunchTemplateInstanceMetadataProtocolIpv6 = [disabled, enabled].
Emulator: same status and code but re-worded message - "A value of 'on' is not valid for HttpProtocolIpv6. Specify either 'enabled' or 'disabled' and try again." - i.e. straight quotes, the Smithy member name instead of the wire parameter name, and a different sentence.
Why: message text is a requirement for this error class; tooling that matches on the documented sentence (or shows it to an operator) does not recognise it, and the hyphenated parameter name a user can act on is gone.
Fix: the launch-template metadata-options validator's message template in the ec2 crate.
Traces: fixture ec2-create-launch-template-imds-ipv6-protocol-enum step task#1; cluster also covers ec2-launch-template-auto-recovery-value-outside-its-enum-refused#task#1, ec2-launch-template-metadata-http-endpoint-outside-enum#task#1 and ec2-launch-template-metadata-http-tokens-enum#task#3.

Cause 3 of 5: CreateLaunchTemplateVersion - MetadataOptions.HttpEndpoint outside its enum.
AWS: recorded behavior only - HTTP 400, Code InvalidParameterValue, Message "A value of ‘<value>’ is not valid for http-endpoint. Valid values are ‘enabled’ or ‘disabled’." Smithy: LaunchTemplateInstanceMetadataEndpointState = [disabled, enabled].
Emulator: "A value of 'Enabled' is not valid for HttpEndpoint. Specify either 'enabled' or 'disabled' and try again." - same re-wording as cause 2, on the version-creating path.
Why: as cause 2; also shows the defect is in a shared message template, not one handler.
Fix: same validator, reached from CreateLaunchTemplateVersion.
Traces: fixture ec2-launch-template-metadata-http-endpoint-outside-enum step task#5.

Cause 4 of 5: CreateLaunchTemplateVersion - CpuOptions.NestedVirtualization outside its enum.
AWS: recorded behavior only - HTTP 400, Code InvalidParameterValue, Message "A value of '<value>' is not valid for Nested Virtualization" (fixed text "A value of '' is not valid for Nested Virtualization", variable = the rejected value from the request).
Emulator: Code ValidationError, message "1 validation error detected: Value 'Enabled' at 'launchTemplateData.cpuOptions.nestedVirtualization' failed to satisfy constraint: Member must satisfy enum value set: [enabled, disabled]".
Why: as cause 1 - wrong error code and an internal member path in place of the parameter label.
Fix: CreateLaunchTemplateVersion CPU-options validation in the ec2 crate.
Traces: fixture ec2-launch-template-nested-virtualization-outside-enum-rejected step task#4.

Cause 5 of 5: CreateTransitGatewayVpcAttachment - Options.Ipv6Support outside its enum.
AWS: recorded behavior only - HTTP 400, Code InvalidParameterValue, Message "Value (<value>) for parameter Ipv6Support is invalid." Fixed text is "Value () for parameter Ipv6Support is invalid."; the variable is the rejected value from the request. Smithy: com.amazonaws.ec2#Ipv6SupportValue = [enable, disable]; CreateTransitGatewayVpcAttachment models no errors.
Emulator: Code ValidationError, message "1 validation error detected: Value 'on' at 'options.ipv6Support' failed to satisfy constraint: Member must satisfy enum value set: [enable, disable]".
Why: as cause 1; this is the EC2 "Value (x) for parameter Y is invalid." family, which clients key on by parameter name.
Fix: CreateTransitGatewayVpcAttachment options validation in the ec2 crate.
Traces: fixture ec2-transit-gateway-vpc-attachment-ipv6-support-outside-enum-rejected step task#5.

Related but NOT covering these: the open issue 20261217T064940Z-ec2-out-of-enum-parameter-refusals-answer-validationerror.md owns the CreateFleet instances of this fault; none of the five clusters above is owned by it or by any other open issue (replay reports owned_by: [] for each), so they are filed here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the built emulator, verdict=mismatch, service=ec2.

Cause 1 (ec2-create-launch-template-accelerator-manufacturer-enum#task#1, 19 affected steps): expected status 400 / Code 'InvalidParameterValue' / Message 'A value of ‘acme’ is not valid for accelerator-manufacturer. Valid values are ‘nvidia’, ‘amd’, ‘amazon-web-services’, or ‘xilinx’.'; actual status 400 / Code 'ValidationError' / Message "1 validation error detected: Value 'acme' at 'launchTemplateData.instanceRequirements.acceleratorManufacturers.1.member' failed to satisfy constraint: Member must satisfy enum value set: [amazon-web-services, amd, nvidia, xilinx, habana]".

Cause 2 (ec2-create-launch-template-imds-ipv6-protocol-enum#task#1, 4 affected steps): expected Message 'A value of ‘on’ is not valid for http-protocol-ipv6. Valid values are ‘enabled’ or ‘disabled’.'; actual "A value of 'on' is not valid for HttpProtocolIpv6. Specify either 'enabled' or 'disabled' and try again."

Cause 3 (ec2-launch-template-metadata-http-endpoint-outside-enum#task#5): expected Message 'A value of ‘Enabled’ is not valid for http-endpoint. Valid values are ‘enabled’ or ‘disabled’.'; actual "A value of 'Enabled' is not valid for HttpEndpoint. Specify either 'enabled' or 'disabled' and try again."

Cause 4 (ec2-launch-template-nested-virtualization-outside-enum-rejected#task#4): expected Code 'InvalidParameterValue' / Message "A value of 'Enabled' is not valid for Nested Virtualization"; actual Code 'ValidationError' / Message "1 validation error detected: Value 'Enabled' at 'launchTemplateData.cpuOptions.nestedVirtualization' failed to satisfy constraint: Member must satisfy enum value set: [enabled, disabled]".

Cause 5 (ec2-transit-gateway-vpc-attachment-ipv6-support-outside-enum-rejected#task#5): expected Code 'InvalidParameterValue' / Message 'Value (on) for parameter Ipv6Support is invalid.'; actual Code 'ValidationError' / Message "1 validation error detected: Value 'on' at 'options.ipv6Support' failed to satisfy constraint: Member must satisfy enum value set: [enable, disable]".

Model evidence: smithy_query(model_path=services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json) - CreateTransitGatewayVpcAttachment errors: []; Ipv6SupportValue=[enable,disable]; AcceleratorManufacturer=[amazon-web-services,amd,nvidia,xilinx,habana]; LaunchTemplateInstanceMetadataProtocolIpv6 and LaunchTemplateInstanceMetadataEndpointState=[disabled,enabled].

## Steps to Reproduce
1. git clone the project repo and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: replay fixture ec2-create-launch-template-accelerator-manufacturer-enum, step task#1 - CreateLaunchTemplate with LaunchTemplateData.InstanceRequirements.AcceleratorManufacturers containing a value outside the enum (e.g. 'acme'). Observe Code ValidationError instead of InvalidParameterValue.
4. Cause 2: replay ec2-create-launch-template-imds-ipv6-protocol-enum step task#1 - CreateLaunchTemplate with MetadataOptions.HttpProtocolIpv6='on'.
5. Cause 3: replay ec2-launch-template-metadata-http-endpoint-outside-enum step task#5 - CreateLaunchTemplateVersion with MetadataOptions.HttpEndpoint='Enabled'.
6. Cause 4: replay ec2-launch-template-nested-virtualization-outside-enum-rejected step task#4 - CreateLaunchTemplateVersion with CpuOptions.NestedVirtualization='Enabled'.
7. Cause 5: replay ec2-transit-gateway-vpc-attachment-ipv6-support-outside-enum-rejected step task#5 - CreateTransitGatewayVpcAttachment with Options.Ipv6Support='on'.
8. Compare Response.Errors.Error.Code and .Message against the recorded responses.
