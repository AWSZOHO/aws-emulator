Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__mediatailor.deploy-mediatailor-channel-invalid-playback-mode-rejected-and-rolled-back cloudformation__mediatailor.deploy-mediatailor-playback-configuration-invalid-name-rejected-and-rolled-back
Issue-Key: cloudformation__mediatailor.deploy-mediatailor-channel-invalid-playback-mode-rejected-and-rolled-back|run#6|AssertionError|assert status == "ROLLBACK_COMPLETE", f"rejected stack ended {status!r}"
Issue-Key: cloudformation__mediatailor.deploy-mediatailor-playback-configuration-invalid-name-rejected-and-rolled-back|run#7|AssertionError|assert status == "ROLLBACK_COMPLETE", f"rejected stack ended {status!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.mediatailor#MediaTailor
Issue-Commit: 7784c47a258ecd7a6f758ec3f3a4c4d55f0dc842

# cloudformation__mediatailor: 2 net-new causes — AWS::MediaTailor::Channel and ::PlaybackConfiguration property-schema validation is never applied, so templates AWS refuses reach CREATE_COMPLETE

> _Note: this issue was identified against the code base at commit `7784c47a258ecd7a6f758ec3f3a4c4d55f0dc842`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes, both in the CloudFormation provisioning of AWS::MediaTailor::* resource types. The emulator now registers these types (the open issue 20261109T113214Z-cloudformation-mediatailor-createstack-refuses-every-aws-mediatailor-resource.md reported the earlier state, where CreateStack refused them as unrecognized, and does not cover what follows), but it provisions them without applying the resource schema's property constraints: a template that AWS refuses before anything is created instead deploys to CREATE_COMPLETE. The suite's two checks each pin one constraint class (enum, pattern); a fixer must close BOTH before submitting.

Cause 1 of 2: an AWS::MediaTailor::Channel whose PlaybackMode is outside the enum is not refused.
AWS: CloudFormation validates a resource's properties against the registered resource schema before it provisions anything. PlaybackMode is an enum with exactly two members — Smithy: com.amazonaws.mediatailor#PlaybackMode enum values [LOOP, LINEAR]; CreateChannel.PlaybackMode is required and targets that enum. A template naming any other value fails the stack: CreateStack is accepted, the stack settles ROLLBACK_COMPLETE, and DescribeEvents reports exactly one VALIDATION_ERROR OperationEvent for the resource with ValidationName PROPERTY_VALIDATION, ValidationStatus FAILED, ValidationFailureMode FAIL, ValidationPath /Resources/<LogicalId>/Properties/PlaybackMode and ValidationStatusReason "<value> is not a valid enum value. Supported values: [LOOP, LINEAR]" — the fixed text is "is not a valid enum value. Supported values: [LOOP, LINEAR]" and the leading variable part is the off-enum value copied from the template. No channel is created under the template's ChannelName: DescribeChannel answers NotFoundException "The specified channel doesn't exist." and ListChannels does not list it. A sibling stack differing only by a valid PlaybackMode reaches CREATE_COMPLETE and the channel lists with that mode.
Emulator: the stack with the off-enum PlaybackMode settles CREATE_COMPLETE — "AssertionError: rejected stack ended 'CREATE_COMPLETE'". No PROPERTY_VALIDATION event is produced and the channel is provisioned.
Why: a client that relies on CloudFormation to reject a bad template before it touches the service gets a live channel in a mode MediaTailor does not support, and never sees the VALIDATION_ERROR row its deployment tooling reads to report the offending property path.
Fix: the AWS::MediaTailor::Channel provisioner's property-schema validation in the CloudFormation service (the pass that emits PROPERTY_VALIDATION VALIDATION_ERROR operation events), and mediatailor's CreateChannel input validation as the backstop.
Traces: check cloudformation__mediatailor.deploy-mediatailor-channel-invalid-playback-mode-rejected-and-rolled-back.

Cause 2 of 2: an AWS::MediaTailor::PlaybackConfiguration whose Name violates the schema pattern is not refused.
AWS: the registered resource schema constrains Name to ^[a-zA-Z0-9_-]+$ (recorded behavior only for the pattern itself — Smithy models PutPlaybackConfiguration.Name as a plain required __string, so the constraint lives in the CloudFormation resource schema, not the service model). A Name holding characters outside that set — a space, for example — fails the stack: it settles ROLLBACK_COMPLETE with exactly one PROPERTY_VALIDATION VALIDATION_ERROR row whose ValidationStatusReason is "Property value [<name>] does not match pattern: ^[a-zA-Z0-9_-]+$" and whose ValidationPath is /Resources/<LogicalId>/Properties/Name; the fixed text is "Property value [", "] does not match pattern: ^[a-zA-Z0-9_-]+$" and the variable part is the Name taken from the template. Nothing reaches MediaTailor: ListPlaybackConfigurations never lists the rejected name. A sibling stack differing only by a conforming Name reaches CREATE_COMPLETE and the configuration lists with its VideoContentSourceUrl and AdDecisionServerUrl.
Emulator: the stack settles CREATE_COMPLETE — "AssertionError: rejected stack ended 'CREATE_COMPLETE'" — with no PROPERTY_VALIDATION event.
Why: a client gets a playback configuration under a name AWS would never mint, and loses the pre-provision refusal that keeps the stack clean; later reads keyed on the schema-legal name shape then diverge.
Fix: the AWS::MediaTailor::PlaybackConfiguration provisioner's property-schema validation in the CloudFormation service, and mediatailor's PutPlaybackConfiguration input validation.
Traces: check cloudformation__mediatailor.deploy-mediatailor-playback-configuration-invalid-name-rejected-and-rolled-back.

## Evidence
Cause 1 — check cloudformation__mediatailor.deploy-mediatailor-channel-invalid-playback-mode-rejected-and-rolled-back:
  Expected: wait_stack(...) == 'ROLLBACK_COMPLETE', then exactly one FAIL validation row ('Channel', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', '<value> is not a valid enum value. Supported values: [LOOP, LINEAR]', '/Resources/Channel/Properties/PlaybackMode'), then DescribeChannel -> NotFoundException 'The specified channel doesn't exist.' and the channel absent from ListChannels.
  Actual: AssertionError: rejected stack ended 'CREATE_COMPLETE'.

Cause 2 — check cloudformation__mediatailor.deploy-mediatailor-playback-configuration-invalid-name-rejected-and-rolled-back:
  Expected: wait_stack(...) == 'ROLLBACK_COMPLETE', then exactly one FAIL validation row ('PlaybackConfiguration', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', 'Property value [<name>] does not match pattern: ^[a-zA-Z0-9_-]+$', '/Resources/PlaybackConfiguration/Properties/Name'), and the name absent from ListPlaybackConfigurations.
  Actual: AssertionError: rejected stack ended 'CREATE_COMPLETE'.

Smithy (com-amazonaws-mediatailor-mediatailor.json): PlaybackMode is an enum with values [LOOP, LINEAR]; CreateChannelRequest.PlaybackMode required -> PlaybackMode; PutPlaybackConfigurationRequest.Name required -> __string.

## Steps to Reproduce
1. CreateStack with a template holding one AWS::MediaTailor::Channel whose Properties are {ChannelName: <unique>, PlaybackMode: "BOGUS_MODE", Outputs: [{ManifestName: index, SourceGroup: sg1, HlsPlaylistSettings: {ManifestWindowSeconds: 30}}]}. Poll DescribeStacks until the status is terminal.
   - AWS: ROLLBACK_COMPLETE, with a PROPERTY_VALIDATION VALIDATION_ERROR OperationEvent at /Resources/Channel/Properties/PlaybackMode; no channel is created.
   - Emulator: CREATE_COMPLETE, no validation event.
2. CreateStack with a template holding one AWS::MediaTailor::PlaybackConfiguration whose Properties are {Name: "bad name with spaces", VideoContentSourceUrl: https://example.com/video, AdDecisionServerUrl: "https://example.com/ads?[timestamp]"}. Poll DescribeStacks until terminal.
   - AWS: ROLLBACK_COMPLETE, with a PROPERTY_VALIDATION VALIDATION_ERROR at /Resources/PlaybackConfiguration/Properties/Name; ListPlaybackConfigurations never lists the name.
   - Emulator: CREATE_COMPLETE.
3. Re-run both stacks with a valid PlaybackMode (LOOP) and a conforming Name — both deploy on AWS and on the emulator, so the divergence is only in the refusal path.
