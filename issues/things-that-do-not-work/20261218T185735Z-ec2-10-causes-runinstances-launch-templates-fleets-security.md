Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.launch-with-metadata-tags-enabled-and-a-slash-tag-key-rejected ec2.launch-with-metadata-tags-enabled-and-a-spaced-tag-key-rejected ec2.enabling-metadata-tags-on-an-instance-with-a-spaced-tag-key-rejected ec2.run-instances-bandwidth-weighting-on-a-type-without-it-rejected ec2.unencrypted-mapping-of-an-owned-encrypted-snapshot-rejected ec2.run-instances-min-count-beyond-free-addresses-rejected ec2.run-instances-max-count-beyond-free-addresses-launches-what-fits ec2.run-instances-placement-zone-id-outside-subnet-zone-rejected ec2.launch-template-zone-id-with-subnet-in-other-zone-rejected ec2.launch-template-version-with-type-and-requirements-rejected ec2.run-instances-from-a-launch-template-with-instance-requirements-rejected ec2.create-fleet-override-bare-metal-outside-enum-rejected ec2.fleet-excess-capacity-policy-outside-enum-rejected ec2.delete-fleets-instant-fleet-without-termination-rejected ec2.security-group-delete-rejected-until-vpc-association-is-disassociated ec2.security-group-association-outlives-its-deleted-vpc-until-disassociated ec2.create-vpn-connection-ipv6-tunnels-on-a-virtual-private-gateway-rejected-and-omitting-the-version-gives-ipv4 ec2.vpn-connection-acceleration-on-virtual-private-gateway-rejected ec2.vpn-connection-default-bgp-routing-refuses-a-static-route-rejected ec2.vpn-connection-with-conflicting-routing-option-between-same-gateways-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.launch-with-metadata-tags-enabled-and-a-slash-tag-key-rejected|_refusal#25|AssertionError|raise AssertionError(f"expected the launch to be refused, but it succeeded: {result!r}")
Issue-Key: ec2.launch-with-metadata-tags-enabled-and-a-spaced-tag-key-rejected|_refusal#25|AssertionError|raise AssertionError(f"expected the request to be refused, but it returned {result!r}")
Issue-Key: ec2.enabling-metadata-tags-on-an-instance-with-a-spaced-tag-key-rejected|_refusal#6|AssertionError|raise AssertionError(f"expected the request to be refused, but it returned {result!r}")
Issue-Key: ec2.run-instances-bandwidth-weighting-on-a-type-without-it-rejected|_launch_refusal#15|AssertionError|raise AssertionError(
Issue-Key: ec2.unencrypted-mapping-of-an-owned-encrypted-snapshot-rejected|_refusal#26|AssertionError|raise AssertionError(
Issue-Key: ec2|RunInstances|InsufficientFreeAddressesInSubnet
Issue-Key: ec2.run-instances-placement-zone-id-outside-subnet-zone-rejected|run#17|AssertionError|assert code == "InvalidParameterValue", f"{attempt} with zone id {id_b!r}: code {code!r} ({message!r})"
Issue-Key: ec2.launch-template-zone-id-with-subnet-in-other-zone-rejected|run#19|AssertionError|assert code == "InvalidParameterValue", (
Issue-Key: ec2.launch-template-version-with-type-and-requirements-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: ec2.run-instances-from-a-launch-template-with-instance-requirements-rejected|run#16|AssertionError|assert refused == (
Issue-Key: ec2.create-fleet-override-bare-metal-outside-enum-rejected|run#8|AssertionError|assert control == (
Issue-Key: ec2.fleet-excess-capacity-policy-outside-enum-rejected|run#8|AssertionError|assert unlisted == _POLICY_REFUSAL, (
Issue-Key: ec2|DeleteFleets|UnsupportedOperation
Issue-Key: ec2.security-group-delete-rejected-until-vpc-association-is-disassociated|_refusal#22|AssertionError|raise AssertionError(f"expected the call to be refused, but it returned {result!r}")
Issue-Key: ec2.security-group-association-outlives-its-deleted-vpc-until-disassociated|run#24|AssertionError|assert links == [(linked_vpc, "associated")], (
Issue-Key: ec2.create-vpn-connection-ipv6-tunnels-on-a-virtual-private-gateway-rejected-and-omitting-the-version-gives-ipv4|run#10|AssertionError|raise AssertionError("an ipv6 tunnel connection on a virtual private gateway was accepted")
Issue-Key: ec2.vpn-connection-acceleration-on-virtual-private-gateway-rejected|run#12|AssertionError|raise AssertionError(f"an accelerated connection on a virtual private gateway was accepted: {accepted!r}")
Issue-Key: ec2.vpn-connection-default-bgp-routing-refuses-a-static-route-rejected|run#21|AssertionError|assert got == (
Issue-Key: ec2.vpn-connection-with-conflicting-routing-option-between-same-gateways-rejected|run#16|AssertionError|raise AssertionError(
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ff42e7579fdc8ba24403fdeefa377100f38698a1

# ec2 — 10 causes: RunInstances, launch templates, fleets, security groups and VPN accept requests AWS refuses

> _Note: this issue was identified against the code base at commit `ff42e7579fdc8ba24403fdeefa377100f38698a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Ten net-new root causes where the emulator answers HTTP 200 (and creates state) for requests the recording shows AWS refusing with a 400. Open issue 20261217T212524Z-ec2-accepts-ten-requests-aws-refuses-missing-validation.md covers a different set of operations; none of the checks below is on it.

Cause 1 of 10: RunInstances/ModifyInstanceMetadataOptions with InstanceMetadataTags enabled and a tag key AWS forbids there.
AWS: refuses a launch whose instance tag keys carry a space or a '/' when metadata tags are enabled, and refuses enabling metadata tags on an instance that already carries such a key; recorded behavior only.
Emulator: launches (returns instance ids) and enables the option.
Why: the guest's metadata tag path can never serve a key AWS would not have admitted; the client's bad input is accepted.
Fix: RunInstances / ModifyInstanceMetadataOptions validation against the instance's tag set.
Checks: ec2.launch-with-metadata-tags-enabled-and-a-slash-tag-key-rejected, ec2.launch-with-metadata-tags-enabled-and-a-spaced-tag-key-rejected, ec2.enabling-metadata-tags-on-an-instance-with-a-spaced-tag-key-rejected.

Cause 2 of 10: RunInstances BandwidthWeighting on an instance type that does not support it.
AWS: refuses.
Emulator: launches one instance.
Why: an unsupported option reads as applied.
Fix: RunInstances instance-type capability validation.
Checks: ec2.run-instances-bandwidth-weighting-on-a-type-without-it-rejected.

Cause 3 of 10: a block device mapping that turns encryption OFF for an owned encrypted snapshot.
AWS: refuses — an encrypted snapshot cannot be restored unencrypted.
Emulator: launches one instance.
Why: a client believes it produced an unencrypted volume from an encrypted snapshot, which AWS never permits.
Fix: RunInstances block-device-mapping encryption validation.
Checks: ec2.unencrypted-mapping-of-an-owned-encrypted-snapshot-rejected.

Cause 4 of 10: MinCount/MaxCount beyond the subnet's free addresses.
AWS: refuses when MinCount cannot be satisfied, and launches only what fits when MaxCount exceeds the free addresses.
Emulator: does not apply the subnet free-address budget on either path.
Why: capacity planning against subnet size silently diverges.
Fix: RunInstances subnet address accounting.
Checks: ec2.run-instances-min-count-beyond-free-addresses-rejected, ec2.run-instances-max-count-beyond-free-addresses-launches-what-fits.

Cause 5 of 10: DryRun short-circuits parameter validation.
AWS: a dry run still validates the request, so a placement AvailabilityZoneId that does not match the subnet's zone is refused rather than answered DryRunOperation.
Emulator: answers ('DryRunOperation', 'Request would have succeeded, but DryRun flag is set.') for requests AWS refuses.
Why: dry runs stop being a safe pre-flight check.
Fix: order validation before the DryRun short-circuit in RunInstances and the launch-template launch path.
Checks: ec2.run-instances-placement-zone-id-outside-subnet-zone-rejected, ec2.launch-template-zone-id-with-subnet-in-other-zone-rejected.

Cause 6 of 10: a launch template version carrying both InstanceType and InstanceRequirements.
AWS: refuses the version, and refuses a launch from such a template.
Emulator: accepts both.
Why: two mutually exclusive sizing mechanisms coexist.
Fix: CreateLaunchTemplateVersion validation and the RunInstances template resolver.
Checks: ec2.launch-template-version-with-type-and-requirements-rejected, ec2.run-instances-from-a-launch-template-with-instance-requirements-rejected.

Cause 7 of 10: CreateFleet enum members are not validated.
AWS: refuses a BareMetal value outside the enum and an ExcessCapacityTerminationPolicy outside the enum.
Emulator: accepts them.
Why: typos become live fleet configuration.
Fix: CreateFleet request validation.
Checks: ec2.create-fleet-override-bare-metal-outside-enum-rejected, ec2.fleet-excess-capacity-policy-outside-enum-rejected.

Cause 8 of 10: DeleteFleets on an instant fleet without TerminateInstances.
AWS: refuses.
Emulator: accepts.
Why: the instances a client expected to be protected are orphaned or dropped.
Fix: DeleteFleets validation for instant-type fleets.
Checks: ec2.delete-fleets-instant-fleet-without-termination-rejected.

Cause 9 of 10: security-group VPC-association dependencies are not enforced.
AWS: refuses DeleteSecurityGroup while a VPC association exists, and keeps the association listed after its VPC is deleted until it is disassociated.
Emulator: deletes the group (HTTP 200, Return=true), and lists associations as [] once the VPC is gone.
Why: a client cannot discover or unwind the association, and a group AWS would hold is destroyed.
Fix: the security-group VPC-association state and DeleteSecurityGroup dependency check.
Checks: ec2.security-group-delete-rejected-until-vpc-association-is-disassociated, ec2.security-group-association-outlives-its-deleted-vpc-until-disassociated.

Cause 10 of 10: CreateVpnConnection accepts combinations AWS refuses.
AWS: refuses IPv6 tunnels on a virtual private gateway; refuses VPN acceleration on a virtual private gateway; refuses a static route on a BGP-routed connection; refuses a second, conflicting static-routes-only connection between the same two gateways.
Emulator: accepts all four (the static-route refusal comes back as None, i.e. the call succeeded; the conflicting connection returns the first connection's id).
Why: unusable VPN configurations are reported as created.
Fix: CreateVpnConnection / CreateVpnConnectionRoute validation.
Checks: ec2.create-vpn-connection-ipv6-tunnels-on-a-virtual-private-gateway-rejected-and-omitting-the-version-gives-ipv4, ec2.vpn-connection-acceleration-on-virtual-private-gateway-rejected, ec2.vpn-connection-default-bgp-routing-refuses-a-static-route-rejected, ec2.vpn-connection-with-conflicting-routing-option-between-same-gateways-rejected.

## Evidence
Replay excerpts:
- launch-with-metadata-tags-enabled-and-a-slash-tag-key-rejected: "expected the launch to be refused, but it succeeded: ['i-025b0e9b5cf896ad3']"
- launch-with-metadata-tags-enabled-and-a-spaced-tag-key-rejected: "expected the request to be refused, but it returned ['i-035a6b636bb854718']"
- run-instances-bandwidth-weighting-on-a-type-without-it-rejected: "RunInstances was expected to be refused but launched 1 instance(s)"
- unencrypted-mapping-of-an-owned-encrypted-snapshot-rejected: "expected the launch to be refused, but it started 1 instance(s)"
- run-instances-placement-zone-id-outside-subnet-zone-rejected: "dry run with zone id 'usw2-az1': code 'DryRunOperation' ('Request would have succeeded, but DryRun flag is set.')"
- launch-template-zone-id-with-subnet-in-other-zone-rejected: "dry run with a subnet in 'us-west-2b' against template zone 'usw2-az2': code 'DryRunOperation'"
- security-group-delete-rejected-until-vpc-association-is-disassociated: "expected the call to be refused, but it returned {'Return': True, 'GroupId': 'sg-000000000000000a0', ... HTTPStatusCode 200}"
- security-group-association-outlives-its-deleted-vpc-until-disassociated: "after its VPC was deleted the group lists associations []"
- create-vpn-connection-ipv6-tunnels-on-a-virtual-private-gateway-...: "an ipv6 tunnel connection on a virtual private gateway was accepted"
- vpn-connection-default-bgp-routing-refuses-a-static-route-rejected: "a static route on a BGP connection was answered with None"
- vpn-connection-with-conflicting-routing-option-between-same-gateways-rejected: "a static-routes-only connection over the same gateways was accepted; same id as the first: True"

## Steps to Reproduce
Boot the emulator and replay the suite. Each listed check sends one request the recording shows AWS refusing with a 400; the emulator answers 200 (or DryRunOperation) and creates the resource.
