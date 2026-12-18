Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.copy-image-from-another-partition-rejected ec2.start-instances-batch-naming-an-unknown-id-rejected-whole ec2.start-instances-dry-run-answers-dry-run-operation-and-the-instance-stays-stopped ec2.terminate-naming-an-unknown-instance-id-rejected-and-terminates-none ec2.describe-snapshots-malformed-owner-or-restorable-by-rejected ec2.network-insights-path-source-filter-from-port-above-65535-rejected ec2.snapshot-block-public-access-off-enum-state-rejected ec2.spot-placement-scores-unknown-eleventh-region-name-rejected ec2.spot-placement-scores-unknown-region-name-rejected ec2.vpc-block-public-access-exclusion-unknown-mode-rejected ec2.nat-cost-allocation-policy-dimension-value-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.copy-image-from-another-partition-rejected|run#9|AssertionError|assert far == want_far, f"another partition's source Region: expected {want_far!r}, got {far!r}"
Issue-Key: ec2.start-instances-batch-naming-an-unknown-id-rejected-whole|run#19|AssertionError|assert (code, message) == (
Issue-Key: ec2.start-instances-dry-run-answers-dry-run-operation-and-the-instance-stays-stopped|run#22|AssertionError|assert malformed == (
Issue-Key: ec2.terminate-naming-an-unknown-instance-id-rejected-and-terminates-none|run#18|AssertionError|assert (code, msg) == (
Issue-Key: ec2.describe-snapshots-malformed-owner-or-restorable-by-rejected|run#19|AssertionError|assert got == want, f"a malformed owner must be refused as {want!r}, got {got!r}"
Issue-Key: ec2.network-insights-path-source-filter-from-port-above-65535-rejected|run#17|AssertionError|assert (code, message) == ("InvalidParameterValue", expected), (
Issue-Key: ec2.snapshot-block-public-access-off-enum-state-rejected|run#8|AssertionError|assert (code, message) == ("InvalidRequest", _invalid_state("block-some-sharing")), (
Issue-Key: ec2.spot-placement-scores-unknown-eleventh-region-name-rejected|run#5|AssertionError|assert error["Code"] == "InvalidParameterValue", f"the unknown eleventh name gave {error!r}"
Issue-Key: ec2.spot-placement-scores-unknown-region-name-rejected|run#7|AssertionError|assert got == ("InvalidParameterValue", f"Invalid value '{bogus}' for RegionNames."), (
Issue-Key: ec2.vpc-block-public-access-exclusion-unknown-mode-rejected|run#12|AssertionError|assert (code, message) == ("InvalidParameterValue", expected), (
Issue-Key: ec2.nat-cost-allocation-policy-dimension-value-rejected|run#4|AssertionError|assert code == "InvalidParameterValue", f"dimension {bad!r} refused with {code!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ff42e7579fdc8ba24403fdeefa377100f38698a1

# ec2 — 10 causes: refusals answer the wrong error code, or a generic ValidationError where AWS answers a modeled EC2 error

> _Note: this issue was identified against the code base at commit `ff42e7579fdc8ba24403fdeefa377100f38698a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyImage

## Description
Ten net-new root causes where the emulator's error CODE is wrong, not just its message. Two sub-shapes recur: (a) a malformed-id code where AWS answers a not-found code (and vice versa), and (b) a generic framework `ValidationError` carrying "1 validation error detected: ..." where AWS answers a service error with its own code and text. Open issue 20261217T212524Z-ec2-answers-shape-constraint-refusals-as-generic-validationerror.md covers other operations; it does not cover the ones below.

Cause 1 of 10: CopyImage with a SourceRegion in another partition.
AWS: refuses with code InvalidRegion and message "Invalid source region." (fixed text, no variable parts).
Emulator: InvalidParameterValue "Region name 'cn-north-1' is invalid."
Why: a client branching on InvalidRegion treats the request as a parameter problem instead of an unreachable partition.
Fix: CopyImage source-region validation in the CopyImage handler.
Checks: ec2.copy-image-from-another-partition-rejected.

Cause 2 of 10: StartInstances naming an unknown but well-formed instance id.
AWS: InvalidInstanceID.NotFound, message "The instance ID '<id>' does not exist" — variable part is the id from the request; the whole batch is refused and nothing starts.
Emulator: InvalidInstanceID.Malformed "The instance ID 'i-00000000000000003' is malformed".
Why: a retrying client reads Malformed as a client bug it must not retry, when the id is simply absent.
Fix: instance-id resolution shared by StartInstances (classify well-formed-but-absent as NotFound).
Checks: ec2.start-instances-batch-naming-an-unknown-id-rejected-whole.

Cause 3 of 10: StartInstances DryRun with an invalid instance id.
AWS: evaluates the DryRun answer first — DryRunOperation, "Request would have succeeded, but DryRun flag is set." — or the not-found code; it does not answer Malformed for a 17-hex id.
Emulator: InvalidInstanceID.Malformed "The instance ID 'i-1234567890abcdef0' is malformed".
Why: dry-run permission probes misreport.
Fix: the DryRun path of StartInstances and its id classifier.
Checks: ec2.start-instances-dry-run-answers-dry-run-operation-and-the-instance-stays-stopped.

Cause 4 of 10: TerminateInstances naming a live and an unknown id.
AWS: InvalidInstanceID.NotFound naming the absent id, and terminates none.
Emulator: InvalidInstanceID.Malformed "The instance ID 'i-00000000000000011' is malformed".
Why: same misclassification as cause 2, on a destructive batch.
Fix: TerminateInstances id resolution.
Checks: ec2.terminate-naming-an-unknown-instance-id-rejected-and-terminates-none.

Cause 5 of 10: DescribeSnapshots with a malformed OwnerIds/RestorableByUserIds entry.
AWS: InvalidUserID.Malformed with the message 'Invalid user id: "<value>"' — the fixed text quotes the value with DOUBLE quotes.
Emulator: same code but single quotes — "Invalid user id: 'not-an-owner'".
Why: message is a requirement; quoting is part of its fixed text.
Fix: the DescribeSnapshots owner/restorable-by validator's message.
Checks: ec2.describe-snapshots-malformed-owner-or-restorable-by-rejected.

Cause 6 of 10: CreateNetworkInsightsPath filter port above 65535.
AWS: Smithy — CreateNetworkInsightsPath.DestinationPort targets Port with @range min 0 max 65535, and the FilterAtSource/FilterAtDestination port ranges carry the same bound; AWS answers its own InvalidParameterValue for an out-of-range filter port.
Emulator: generic ValidationError "1 validation error detected: Value '65536' at 'filterAtSource.destinationPortRange.fromPort' failed to satisfy constraint: Member must have value less than or equal to 65535".
Why: EC2 clients never see a `ValidationError` code from the ec2 query protocol; error-code branching breaks.
Fix: the CreateNetworkInsightsPath validation layer (answer EC2's error, not the framework constraint error).
Checks: ec2.network-insights-path-source-filter-from-port-above-65535-rejected.

Cause 7 of 10: snapshot block-public-access State outside the enum.
AWS: refuses an unlisted State with EC2's own InvalidParameterValue naming the value and the allowed states.
Emulator: ValidationError "1 validation error detected: Value 'block-some-sharing' at 'state' failed to satisfy constraint: Member must satisfy enum value set: [block-all-sharing, block-new-sharing, unblocked]".
Why: as cause 6.
Fix: EnableSnapshotBlockPublicAccess validation.
Checks: ec2.snapshot-block-public-access-off-enum-state-rejected.

Cause 8 of 10: GetSpotPlacementScores RegionNames.
AWS: Smithy — GetSpotPlacementScores.RegionNames is a list with @length min 0 max 10. AWS answers its own EC2 error for an eleventh entry, and for an entry that names no Region it answers a not-found-style refusal rather than InvalidParameterValue 'Invalid region: [...]'.
Emulator: for 11 entries, ValidationError "1 validation error detected: Value '11 items' at 'regionNames' failed to satisfy constraint: Member must have length less than or equal to 10"; for an unknown name, InvalidParameterValue 'Invalid region: [<name>]'.
Why: both the code and the text differ from AWS's.
Fix: GetSpotPlacementScores validation.
Checks: ec2.spot-placement-scores-unknown-eleventh-region-name-rejected, ec2.spot-placement-scores-unknown-region-name-rejected.

Cause 9 of 10: VPC block-public-access exclusion with an unknown mode.
AWS: EC2's own InvalidParameterValue naming the mode and the allowed set.
Emulator: ValidationError "1 validation error detected: Value 'allow-ingress' at 'internetGatewayExclusionMode' failed to satisfy constraint: Member must satisfy enum value set: [allow-bidirectional, allow-egress]".
Why: as cause 6.
Fix: CreateVpcBlockPublicAccessExclusion validation.
Checks: ec2.vpc-block-public-access-exclusion-unknown-mode-rejected.

Cause 10 of 10: NAT cost-allocation policy dimension value.
AWS: EC2's own InvalidParameterValue for an unsupported dimension.
Emulator: ValidationError for dimension 'data-storage'.
Why: as cause 6.
Fix: the networking flex cost-allocation policy handler's validation.
Checks: ec2.nat-cost-allocation-policy-dimension-value-rejected.

## Evidence
Replay excerpts:
- copy-image-from-another-partition-rejected: expected ('InvalidRegion', 'Invalid source region.'), got ('InvalidParameterValue', "Region name 'cn-north-1' is invalid.")
- start-instances-batch-naming-an-unknown-id-rejected-whole: answered ('InvalidInstanceID.Malformed', "The instance ID 'i-00000000000000003' is malformed")
- start-instances-dry-run-...: answered ('InvalidInstanceID.Malformed', "The instance ID 'i-1234567890abcdef0' is malformed")
- terminate-naming-an-unknown-instance-id-...: answered ('InvalidInstanceID.Malformed', "The instance ID 'i-00000000000000011' is malformed")
- describe-snapshots-malformed-owner-or-restorable-by-rejected: expected ('InvalidUserID.Malformed', 'Invalid user id: "not-an-owner"'), got ('InvalidUserID.Malformed', "Invalid user id: 'not-an-owner'")
- network-insights-path-source-filter-from-port-above-65535-rejected: FromPort 65536 answered 'ValidationError': "1 validation error detected: Value '65536' at 'filterAtSource.destinationPortRange.fromPort' failed to satisfy constraint: Member must have value less than or equal to 65535"
- snapshot-block-public-access-off-enum-state-rejected: State 'block-some-sharing' gave 'ValidationError': "1 validation error detected: Value 'block-some-sharing' at 'state' failed to satisfy constraint: Member must satisfy enum value set: [block-all-sharing, block-new-sharing, unblocked]"
- spot-placement-scores-unknown-eleventh-region-name-rejected: {'Code': 'ValidationError', 'Message': "1 validation error detected: Value '11 items' at 'regionNames' failed to satisfy constraint: Member must have length less than or equal to 10"}
- spot-placement-scores-unknown-region-name-rejected: refused with ('InvalidParameterValue', 'Invalid region: [sim2real-region-f0df1a464322]')
- vpc-block-public-access-exclusion-unknown-mode-rejected: refused as 'ValidationError': "1 validation error detected: Value 'allow-ingress' at 'internetGatewayExclusionMode' failed to satisfy constraint: Member must satisfy enum value set: [allow-bidirectional, allow-egress]"
- nat-cost-allocation-policy-dimension-value-rejected: dimension 'data-storage' refused with 'ValidationError'

## Steps to Reproduce
Boot the emulator and replay the suite. Each listed check issues one EC2 request that AWS refuses and asserts the refusal's code; the emulator answers a different code (Malformed vs NotFound, InvalidParameterValue vs InvalidRegion, or the framework's ValidationError).
