Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.create-image-tag-specifications-split-between-the-ami-and-its-snapshots ec2.create-key-pair-tag-specifications-tag-the-new-key-pair ec2.copy-image-volume-tag-specification-rejected ec2.customer-gateway-device-name-over-255-characters-rejected ec2.credit-specification-batch-applies-valid-entry-and-lists-malformed-one-rejected ec2.dhcp-options-fifth-domain-name-server-rejected ec2.create-security-group-description-over-255-chars-rejected ec2.create-security-group-description-with-non-ascii-letter-rejected ec2.create-security-group-name-with-sg-prefix-rejected ec2.delete-launch-template-removes-all-versions-and-refuses-a-repeat-delete ec2.create-tags-unissued-launch-template-id-rejects-whole-batch ec2.delete-tags-reserved-aws-prefix-key-rejected ec2.delete-on-termination-for-an-unmapped-device-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.create-image-tag-specifications-split-between-the-ami-and-its-snapshots|run#20|AssertionError|assert (code, message) == (
Issue-Key: ec2.create-key-pair-tag-specifications-tag-the-new-key-pair|run#25|AssertionError|assert got == want, f"a {wrong_type!r} tag specification on CreateKeyPair gave {got!r}"
Issue-Key: ec2.copy-image-volume-tag-specification-rejected|run#15|AssertionError|assert got == (
Issue-Key: ec2.customer-gateway-device-name-over-255-characters-rejected|run#17|AssertionError|assert got == (
Issue-Key: ec2.credit-specification-batch-applies-valid-entry-and-lists-malformed-one-rejected|run#19|AssertionError|assert failed == expected, (
Issue-Key: ec2.dhcp-options-fifth-domain-name-server-rejected|run#14|AssertionError|assert got == want, f"five servers were refused with {got!r}, expected {want!r}"
Issue-Key: ec2.create-security-group-description-over-255-chars-rejected|run#10|AssertionError|assert (code, msg) == ("InvalidParameterValue", (
Issue-Key: ec2.create-security-group-description-with-non-ascii-letter-rejected|run#9|AssertionError|assert (code, msg) == ("InvalidParameterValue", (
Issue-Key: ec2.create-security-group-name-with-sg-prefix-rejected|run#7|AssertionError|assert (code, msg) == ("InvalidParameterValue", (
Issue-Key: ec2.delete-launch-template-removes-all-versions-and-refuses-a-repeat-delete|run#23|AssertionError|assert again == ("InvalidLaunchTemplateName.NotFoundException", name_missing), (
Issue-Key: ec2.create-tags-unissued-launch-template-id-rejects-whole-batch|run#11|AssertionError|assert (code, message) == (
Issue-Key: ec2.delete-tags-reserved-aws-prefix-key-rejected|run#11|AssertionError|assert (code, message) == (
Issue-Key: ec2.delete-on-termination-for-an-unmapped-device-rejected|run#23|AssertionError|assert got == ("InvalidInstanceAttributeValue", f"No device is currently mapped at {_UNMAPPED}"), (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# EC2 tagging, key-pair, launch-template and gateway refusals use the emulator's own message text instead of AWS's (10 causes)

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateImage

## Description
Ten net-new root causes in the ec2 service. Each call is refused, but the message is the emulator's own phrasing rather than the fixed text AWS words for that error class (variable parts — resource type, value, member name, ids — come from the request and state). The EC2 model declares no operation errors, so these codes/messages are recorded behavior.

Cause 1 of 10: an unsupported tagging resource type on CreateImage.
AWS: code InvalidParameterValue, message "'<resource-type>' is not a valid taggable resource type for this operation." — the text is operation-independent; only the resource type varies.
Emulator: "'volume' is not a valid resource type for tagging on CreateImage" — it names the operation and re-words the sentence.
Fix: the shared TagSpecifications validator used by the CreateImage handler.
Traces: ec2.create-image-tag-specifications-split-between-the-ami-and-its-snapshots.

Cause 2 of 10: the same message on CreateKeyPair.
AWS: InvalidParameterValue, "'instance' is not a valid taggable resource type for this operation."
Emulator: "'instance' is not a valid resource type for tagging on CreateKeyPair".
Fix: the shared TagSpecifications validator, CreateKeyPair path.
Traces: ec2.create-key-pair-tag-specifications-tag-the-new-key-pair.

Cause 3 of 10: the same message on CopyImage.
AWS: InvalidParameterValue, "'volume' is not a valid taggable resource type for this operation."
Emulator: "'volume' is not a valid resource type for tagging on CopyImage".
Fix: the shared TagSpecifications validator, CopyImage path.
Traces: ec2.copy-image-volume-tag-specification-rejected.

Cause 4 of 10: CreateCustomerGateway with a 256-character DeviceName.
AWS: code InvalidParameterValue, message 'Value (<device-name>) for parameter deviceName is invalid. Invalid Format.'
Emulator: 'DeviceName carries 256 characters, above the maximum of 255' — neither the parameter form nor AWS's 'Invalid Format.' sentence.
Fix: CreateCustomerGateway validation message.
Traces: ec2.customer-gateway-device-name-over-255-characters-rejected.

Cause 5 of 10: ModifyInstanceCreditSpecification's per-instance failure message.
AWS: under UnsuccessfulInstanceCreditSpecifications, code InvalidCpuCredits.Malformed, message 'The CpuCredit parameter for instance ID <instance-id> requires a value of either standard or unlimited. Change the value and try again.' (singular 'CpuCredit', the instance id, lower-case modes).
Emulator: 'The CpuCredits parameter requires a value of either Standard or Unlimited. Change the value and try again.' — plural member, no instance id, capitalised modes.
Fix: ModifyInstanceCreditSpecification's per-entry error serializer.
Traces: ec2.credit-specification-batch-applies-valid-entry-and-lists-malformed-one-rejected.

Cause 6 of 10: CreateDhcpOptions with five domain-name-servers.
AWS: code InvalidParameterValue, message 'Value (<comma-joined values>) for parameter value is invalid. Invalid DHCP option value.'
Emulator: 'Value (5) for parameter domain-name-servers is invalid. The option takes at most 4 values' — it reports the count, not the values, and invents the sentence.
Fix: CreateDhcpOptions validation message.
Traces: ec2.dhcp-options-fifth-domain-name-server-rejected.

Cause 7 of 10: CreateSecurityGroup with a 256-character description.
AWS: recorded behavior only — the check asserts an exact (InvalidParameterValue, message) pair the emulator's text does not equal.
Emulator: 'Value (<description>) for parameter groupDescription is invalid. Group description accepts at most 255 characters'.
Fix: CreateSecurityGroup validation message (description length).
Traces: ec2.create-security-group-description-over-255-chars-rejected.

Cause 8 of 10: CreateSecurityGroup with a non-ASCII character in the description.
AWS: recorded behavior only — the recorded refusal text differs from the emulator's.
Emulator: 'Value (<description>) for parameter groupDescription is invalid. Valid characters: a-z, A-Z, 0-9, spaces, and ._-:/()#,@[]+=&;{}!$*'.
Fix: CreateSecurityGroup validation message (character set).
Traces: ec2.create-security-group-description-with-non-ascii-letter-rejected.

Cause 9 of 10: CreateSecurityGroup with a GroupName starting with 'sg-'.
AWS: recorded behavior only — the recorded refusal text differs from the emulator's.
Emulator: 'Value (<group-name>) for parameter groupName is invalid. Group name cannot start with sg-'.
Fix: CreateSecurityGroup validation message (name prefix).
Traces: ec2.create-security-group-name-with-sg-prefix-rejected.

Cause 10 of 10: refusals that name launch templates, tags and devices use emulator phrasing — DeleteLaunchTemplate repeated delete answers code 'InvalidLaunchTemplateName.NotFoundException' with 'At least one of the launch templates specified in the request does not exist.'; CreateTags on an unissued launch-template id answers ('InvalidID', "The ID '<lt-id>' is not valid") and fails the whole batch differently from AWS; DeleteTags of an 'aws:'-prefixed key answers (InvalidParameterValue, "Tag key '<key>' is invalid: the 'aws:' prefix is reserved"); ModifyInstanceAttribute's DeleteOnTermination for an unmapped device answers "Invalid value '/dev/sdk' for blockDeviceMapping.deviceName. The instance '<instance-id>' holds no volume at that device". AWS: recorded behavior only — each recording carries a different code/message for the same refusal.
Fix: the message construction in each of those handlers' validation paths.
Traces: ec2.delete-launch-template-removes-all-versions-and-refuses-a-repeat-delete, ec2.create-tags-unissued-launch-template-id-rejects-whole-batch, ec2.delete-tags-reserved-aws-prefix-key-rejected, ec2.delete-on-termination-for-an-unmapped-device-rejected.

Why (all causes): an error message is part of the API contract — clients surface it to users, match on it in tests and sometimes parse the member name or value out of it. Text that is not AWS's makes every one of those wrong even though the status and code may be right.

## Evidence
Replayed assertions (emulator text on the left of each pair, AWS text from the check where the recording states it):
- "CreateImage with a volume tag specification gave ('InvalidParameterValue', \"'volume' is not a valid resource type for tagging on CreateImage\")" vs asserted ('InvalidParameterValue', "'volume' is not a valid taggable resource type for this operation.").
- "a 'instance' tag specification on CreateKeyPair gave ('InvalidParameterValue', \"'instance' is not a valid resource type for tagging on CreateKeyPair\")" vs asserted "'instance' is not a valid taggable resource type for this operation.".
- "CopyImage tagging a volume resource type gave ('InvalidParameterValue', \"'volume' is not a valid resource type for tagging on CopyImage\")".
- "a 256-character DeviceName gave ('InvalidParameterValue', 'DeviceName carries 256 characters, above the maximum of 255')" vs asserted ('InvalidParameterValue', 'Value (<device-name>) for parameter deviceName is invalid. Invalid Format.').
- "UnsuccessfulInstanceCreditSpecifications: expected [(<instance-id>, 'InvalidCpuCredits.Malformed', 'The CpuCredit parameter for instance ID <instance-id> requires a value of either standard or unlimited. Change the value and try again.')], got [(<instance-id>, 'InvalidCpuCredits.Malformed', 'The CpuCredits parameter requires a value of either Standard or Unlimited. Change the value and try again.')]".
- "five servers were refused with ('InvalidParameterValue', 'Value (5) for parameter domain-name-servers is invalid. The option takes at most 4 values'), expected ('InvalidParameterValue', 'Value (<values>) for parameter value is invalid. Invalid DHCP option value.')".
- CreateSecurityGroup: 'Value (...) for parameter groupDescription is invalid. Group description accepts at most 255 characters'; '... Valid characters: a-z, A-Z, 0-9, spaces, and ._-:/()#,@[]+=&;{}!$*'; 'Value (sg-...) for parameter groupName is invalid. Group name cannot start with sg-'.
- "deleting the same name a second time answered ('InvalidLaunchTemplateName.NotFoundException', 'At least one of the launch templates specified in the request does not exist.')"; "tagging an unissued launch template id answered ('InvalidID', \"The ID 'lt-...' is not valid\")"; "refusal of the reserved key was ('InvalidParameterValue', \"Tag key 'aws:...' is invalid: the 'aws:' prefix is reserved\")"; "a DeleteOnTermination change for the unmapped /dev/sdk answered ('InvalidParameterValue', \"Invalid value '/dev/sdk' for blockDeviceMapping.deviceName. The instance 'i-...' holds no volume at that device\")".

## Steps to Reproduce
1. CreateImage / CopyImage / CreateKeyPair with TagSpecifications[{'ResourceType':'volume'|'instance'}] — compare the message with "'<type>' is not a valid taggable resource type for this operation.".
2. CreateCustomerGateway(Type='ipsec.1', BgpAsn=65010, IpAddress=..., DeviceName=<256 chars>).
3. ModifyInstanceCreditSpecification with one valid entry and one bad CpuCredits value; read UnsuccessfulInstanceCreditSpecifications.
4. CreateDhcpOptions with five domain-name-servers values.
5. CreateSecurityGroup with a 256-character description, with an accented description, and with GroupName='sg-...'.
6. DeleteLaunchTemplate twice; CreateTags against an unissued 'lt-' id; DeleteTags with an 'aws:'-prefixed key; ModifyInstanceAttribute DeleteOnTermination for an unmapped device.
