Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.allowed-images-deprecation-days-out-of-range-rejected ec2.create-fleet-excluded-instance-type-off-pattern-rejected ec2.create-fleet-launch-template-name-length-bounds-rejected ec2.create-managed-prefix-list-with-101-entries-rejected ec2.create-key-pair-unlisted-key-format-rejected ec2.create-transit-gateway-auto-accept-option-outside-enum-rejected ec2.create-vpc-api-gateway-v2-exclusion-outside-enum-rejected ec2.describe-instance-types-name-list-caps-at-one-hundred ec2.cancel-spot-fleet-requests-past-100-ids-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.allowed-images-deprecation-days-out-of-range-rejected|run#7|AssertionError|assert (code, message) == ("InvalidParameterValue", _OUT_OF_RANGE), f"-1 days gave {code!r}: {message!r}"
Issue-Key: ec2.create-fleet-excluded-instance-type-off-pattern-rejected|run#10|AssertionError|assert (code, message) == (_EXPECTED_CODE, _EXPECTED_MESSAGE), (
Issue-Key: ec2.create-fleet-launch-template-name-length-bounds-rejected|run#6|AssertionError|assert code == "InvalidLaunchTemplateName.MalformedException", (
Issue-Key: ec2.create-managed-prefix-list-with-101-entries-rejected|run#7|AssertionError|assert (code, message) == (
Issue-Key: ec2.create-key-pair-unlisted-key-format-rejected|run#6|AssertionError|assert (code, message) == (
Issue-Key: ec2.create-transit-gateway-auto-accept-option-outside-enum-rejected|run#14|AssertionError|assert code == "InvalidParameterValue", (
Issue-Key: ec2.create-vpc-api-gateway-v2-exclusion-outside-enum-rejected|run#5|AssertionError|assert code == "InvalidParameterValue", f"refusal code was {code!r}, message {message!r}"
Issue-Key: ec2.describe-instance-types-name-list-caps-at-one-hundred|run#8|AssertionError|assert code == "InvalidParameterValue", f"naming {_CAP + 1} types was refused with {code!r}"
Issue-Key: ec2.cancel-spot-fleet-requests-past-100-ids-rejected|run#17|AssertionError|assert (code, message) == ("InvalidParameterValue", expected), (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: b91142594913d8e04ce2e8be24933c2f36e81eaf

# EC2 answers shape-constraint refusals as generic ValidationError instead of the operation's InvalidParameterValue/UnsupportedOperation text (10 causes)

> _Note: this issue was identified against the code base at commit `b91142594913d8e04ce2e8be24933c2f36e81eaf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFleet

## Description
Ten net-new root causes in the ec2 service. In each, the emulator refuses a request by reporting a Smithy shape-constraint violation verbatim — code 'ValidationError' with the '<n> validation error detected: Value ... at '<member path>' failed to satisfy constraint: ...' text — where AWS refuses the same request with the EC2 refusal code and message for that parameter. (The EC2 model declares no operation errors; these codes/messages are recorded behavior.) Cause-by-cause:

Cause 1 of 10: DescribeImageCriteriaInAllowedImagesSettings / allowed-images deprecation days out of range answers ValidationError ('Value '-1' at 'imageCriteria.1.member.deprecationTimeCondition.maximumDaysSinceDeprecated' failed to satisfy constraint: Member must have value greater than or equal to 0') instead of EC2's InvalidParameterValue refusal for the parameter. Fix: the allowed-images-settings handler's validation. Traces: ec2.allowed-images-deprecation-days-out-of-range-rejected.

Cause 2 of 10: CreateFleet with an off-pattern ExcludedInstanceTypes entry. AWS: InvalidParameterValue, 'ExcludedInstanceTypes contains invalid value <value>.'. Emulator: ValidationError, "1 validation error detected: Value '<value>' at 'launchTemplateConfigs.1.member.overrides.1.member.instanceRequirements.excludedInstanceTypes.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9\\.\\*\\-]+$". Fix: CreateFleet validation. Traces: ec2.create-fleet-excluded-instance-type-off-pattern-rejected.

Cause 3 of 10: CreateFleet with a LaunchTemplateName outside the length bounds answers ValidationError ('Value 'f9' at 'launchTemplateConfigs.1.member.launchTemplateSpecification.launchTemplateName' failed to satisfy constraint: Member must have length greater than or equal to 3') rather than EC2's InvalidParameterValue text for launchTemplateName. Fix: CreateFleet validation. Traces: ec2.create-fleet-launch-template-name-length-bounds-rejected.

Cause 4 of 10: CreateManagedPrefixList with 101 entries answers ValidationError ("Value '101 items' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 100") rather than EC2's InvalidParameterValue refusal naming maxEntries/entries. Fix: CreateManagedPrefixList validation. Traces: ec2.create-managed-prefix-list-with-101-entries-rejected.

Cause 5 of 10: CreateKeyPair with an unlisted KeyFormat answers InvalidParameterValue carrying the Smithy enum text ("1 validation error detected: Value 'der' at 'keyFormat' failed to satisfy constraint: Member must satisfy enum value set: [pem, ppk]") instead of EC2's message for an unsupported key format. Fix: CreateKeyPair validation. Traces: ec2.create-key-pair-unlisted-key-format-rejected.

Cause 6 of 10: CreateTransitGateway with Options.AutoAcceptSharedAttachments='enabled' answers ValidationError (enum value set [enable, disable]); AWS refuses with InvalidParameterValue. Fix: CreateTransitGateway validation. Traces: ec2.create-transit-gateway-auto-accept-option-outside-enum-rejected.

Cause 7 of 10: CreateVpc with VpcEncryptionControl.ApiGatewayV2Exclusion='on' answers ValidationError (enum value set [enable, disable]); AWS refuses with InvalidParameterValue naming the parameter. Fix: CreateVpc validation. Traces: ec2.create-vpc-api-gateway-v2-exclusion-outside-enum-rejected.

Cause 8 of 10: DescribeInstanceTypes with 101 InstanceTypes answers 'ValidationError' instead of EC2's InvalidParameterValue refusal for exceeding the 100-name cap. Fix: DescribeInstanceTypes validation. Traces: ec2.describe-instance-types-name-list-caps-at-one-hundred.

Cause 9 of 10: CancelSpotFleetRequests with 101 ids answers code InvalidParameterValue but a 61-character message of its own ('SpotFleetRequestIds carries 101 ids, above the maximum of 100') rather than AWS's message for the cap. Fix: CancelSpotFleetRequests validation message. Traces: ec2.cancel-spot-fleet-requests-over-100-ids-rejected.

Cause 10 of 10: the same CancelSpotFleetRequests cap on the past-100 path produces the same non-AWS message, and no request is cancelled on either path. Fix: as cause 9. Traces: ec2.cancel-spot-fleet-requests-past-100-ids-rejected.

AWS (all causes): recorded behavior only for the exact per-parameter texts quoted above; the general requirement is that EC2's ec2Query refusals carry an EC2 error code (InvalidParameterValue / InvalidParameterCombination / UnsupportedOperation) and a message about the named request parameter, never a Smithy 'N validation error detected ... at '<member path>'' string.
Why: clients branch on EC2 error codes and parse the parameter out of the message; a 'ValidationError' code is not in EC2's vocabulary, so error handling, retries and user-facing messages are all wrong, and the member path leaks the wire model's shape names.
Fix: each named operation's input validation layer, which must map shape constraints onto the operation's EC2 refusal code and message before the generic constraint reporter runs.

## Evidence
Representative replayed assertions:
- 'expected (\'InvalidParameterValue\', \'ExcludedInstanceTypes contains invalid value t3.micro!.\'), got (\'ValidationError\', "1 validation error detected: Value \'t3.micro!\' at \'launchTemplateConfigs.1.member.overrides.1.member.instanceRequirements.excludedInstanceTypes.1.member\' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9\\.\\*\\-]+$")'
- "AutoAcceptSharedAttachments 'enabled' was refused with 'ValidationError' (\"1 validation error detected: Value 'enabled' at 'options.autoAcceptSharedAttachments' failed to satisfy constraint: Member must satisfy enum value set: [enable, disable]\"), expected InvalidParameterValue"
- "101 entries were refused as 'ValidationError': \"1 validation error detected: Value '101 items' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 100\""
- "naming 101 types was refused with 'ValidationError'"
- "101 IDs answered code 'InvalidParameterValue' and a message of 61 characters" / "cancelling 101 ids answered code 'InvalidParameterValue' and a message of 61 chars ending 'SpotFleetRequestIds carries 101 ids, above the maximum of 100'"
- "KeyFormat der was refused as 'InvalidParameterValue': \"1 validation error detected: Value 'der' at 'keyFormat' failed to satisfy constraint: Member must satisfy enum value set: [pem, ppk]\""

## Steps to Reproduce
Against the emulator, issue each call and read Error.Code/Error.Message:
1. CreateFleet with Overrides[].InstanceRequirements.ExcludedInstanceTypes=['t3.micro!'].
2. CreateFleet with LaunchTemplateSpecification.LaunchTemplateName='f9'.
3. CreateManagedPrefixList with 101 Entries.
4. CreateKeyPair(KeyName=..., KeyFormat='der').
5. CreateTransitGateway(Options={'AutoAcceptSharedAttachments':'enabled'}).
6. CreateVpc(..., VpcEncryptionControl={'ApiGatewayV2Exclusion':'on'}).
7. DescribeInstanceTypes(InstanceTypes=[101 names]).
8. CancelSpotFleetRequests(SpotFleetRequestIds=[101 ids], TerminateInstances=True).
9. Allowed-images settings with maximumDaysSinceDeprecated=-1.
Each answers a 'ValidationError'-style constraint string instead of the EC2 refusal.
