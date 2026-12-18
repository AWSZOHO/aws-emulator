Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.transit-gateway-peering-attachment-describe-reflects-both-gateways ec2.transit-gateway-vpn-connection-attaches-and-reaches-available ec2.tgw-vpc-attachment-without-options-gets-no-ipv6-interface-address ec2.tgw-vpc-attachment-holds-its-subnet-until-deleted ec2.tgw-route-table-tag-and-tag-key-filters-select-only-own-table ec2.transit-gateway-route-table-reads-back-its-gateway-and-tags-beside-the-default-table ec2.transit-gateway-policy-table-entries-filters-select-matching-rules ec2.transit-gateway-policy-table-create-needs-the-action-on-the-gateway-rejected ec2.partition-placement-group-with-eight-partitions-rejected ec2.placement-group-name-of-256-characters-rejected ec2.spread-placement-group-with-a-parent-group-rejected ec2.volume-is-regional-and-unknown-in-another-region ec2.ec2mr-byvpc-launch-with-another-regions-subnet-or-security-group-rejected ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.run-instances-subnet-zone-mismatched-availability-zone-rejected ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected ec2.network-interface-in-second-vpc-with-unassociated-group-rejected ec2.associate-vpc-cidr-block-from-another-private-range-rejected ec2.eni-ipv6-prefix-outside-subnet-or-without-ipv6-block-rejected ec2.explicit-cidr-reservation-exhausted-remainder-auto-assign-rejected ec2.dual-stack-public-hostname-type-on-ipv6-only-interface-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.transit-gateway-peering-attachment-describe-reflects-both-gateways|run#19|AssertionError|assert len(listed) == 1 and listed[0] != att_id, f"filtering on the accepter gateway listed {listed!r}"
Issue-Key: ec2.transit-gateway-vpn-connection-attaches-and-reaches-available|_wait#36|AssertionError|raise AssertionError(f"{what} not reached within {budget_s:.0f}s; last {value!r}")
Issue-Key: ec2.tgw-vpc-attachment-without-options-gets-no-ipv6-interface-address|_wait_for#25|AssertionError|raise AssertionError(f"{what} not reached in {budget_s:.0f}s; last read {value!r}")
Issue-Key: ec2.tgw-vpc-attachment-holds-its-subnet-until-deleted|_refusal#28|AssertionError|raise AssertionError(f"expected the call to be refused, but it returned {result!r}")
Issue-Key: ec2|DescribeTransitGatewayRouteTables|InvalidParameterValue
Issue-Key: ec2|GetTransitGatewayPolicyTableEntries|InvalidParameterValue
Issue-Key: ec2.transit-gateway-policy-table-create-needs-the-action-on-the-gateway-rejected|run#34|AssertionError|assert found, f"the denial carries no authorization id and encoded blob: {message!r}"
Issue-Key: ec2.partition-placement-group-with-eight-partitions-rejected|run#13|AssertionError|assert got == expected, f"eight partitions: expected {expected!r}, got {got!r}"
Issue-Key: ec2.placement-group-name-of-256-characters-rejected|run#13|AssertionError|assert got == expected, f"{_NAME_LIMIT + 1}-character name: expected {expected!r}, got {got!r}"
Issue-Key: ec2.spread-placement-group-with-a-parent-group-rejected|run#9|AssertionError|assert (code, message) == (
Issue-Key: ec2.volume-is-regional-and-unknown-in-another-region|run#23|AssertionError|assert away_ids == [], f"{away} tag filter listed {len(away_ids)} volume(s), expected none"
Issue-Key: ec2.network-interface-in-second-vpc-with-unassociated-group-rejected|run#22|AssertionError|assert refused == expected, f"an unassociated group in another VPC gave {refused!r}, expected {expected!r}"
Issue-Key: ec2.associate-vpc-cidr-block-from-another-private-range-rejected|_until#22|Timeout|time.sleep(2)
Issue-Key: ec2.eni-ipv6-prefix-outside-subnet-or-without-ipv6-block-rejected|run#20|AssertionError|assert outside_msg.startswith("The prefix ") and outside_msg.endswith(
Issue-Key: ec2.explicit-cidr-reservation-exhausted-remainder-auto-assign-rejected|_refusal#20|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ec2.dual-stack-public-hostname-type-on-ipv6-only-interface-rejected|run#18|AssertionError|assert before.get("PublicIpv6DnsName"), f"no IPv6 public hostname after the change: {before!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ff42e7579fdc8ba24403fdeefa377100f38698a1

# ec2 — 10 causes: transit gateway attachment/route-table read-back, placement groups, region scoping and ENI/CIDR validation

> _Note: this issue was identified against the code base at commit `ff42e7579fdc8ba24403fdeefa377100f38698a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTransitGatewayPeeringAttachments

## Description
Ten net-new root causes: seven are read-back or settling failures on the transit-gateway surface, three are validation gaps on placement groups, region scoping and network interfaces/CIDR blocks. Open issue 20261031T144948Z-ec2-transit-gateway-4-net-new-behavioral-root.md covers other transit-gateway checks and does not carry these.

Cause 1 of 10: transit-gateway peering attachment filters do not select the accepter gateway.
AWS: DescribeTransitGatewayPeeringAttachments filtered on the accepter transit-gateway id lists the attachment, and the describe reflects both gateways.
Emulator: filtering on the accepter gateway listed [].
Why: a client that discovers peerings from the accepter side finds nothing.
Fix: the peering-attachment filter and its AccepterTgwInfo state.
Checks: ec2.transit-gateway-peering-attachment-describe-reflects-both-gateways.

Cause 2 of 10: a transit-gateway VPN attachment never reaches available.
AWS: attaching a VPN connection to a transit gateway produces an attachment that settles to available.
Emulator: not reached within 30s; the attachment list is empty.
Why: a VPN-over-TGW topology can never be completed.
Fix: the VPN attachment state machine.
Checks: ec2.transit-gateway-vpn-connection-attaches-and-reaches-available.

Cause 3 of 10: a TGW VPC attachment without options gets no IPv6 interface address.
AWS: the transit-gateway interface in the subnet carries an IPv6 address.
Emulator: no such interface appears (last read []).
Why: dual-stack transit routing is unobservable.
Fix: the TGW VPC attachment's network-interface creation.
Checks: ec2.tgw-vpc-attachment-without-options-gets-no-ipv6-interface-address.

Cause 4 of 10: a TGW VPC attachment does not hold its subnet until deleted.
AWS: deleting the subnet while the attachment lives is refused.
Emulator: the call is accepted (HTTP 200).
Why: a subnet still in use by an attachment can be destroyed.
Fix: the subnet dependency check against TGW attachments.
Checks: ec2.tgw-vpc-attachment-holds-its-subnet-until-deleted.

Cause 5 of 10: TGW route-table read-back and tag filters.
AWS: a created route table reads back its transit gateway and tags beside the default table, and tag / tag-key filters select only the caller's own table.
Emulator: the read-back and the filters diverge.
Why: route tables cannot be discovered by tag.
Fix: the TGW route-table state and its describe filters.
Checks: ec2.tgw-route-table-tag-and-tag-key-filters-select-only-own-table, ec2.transit-gateway-route-table-reads-back-its-gateway-and-tags-beside-the-default-table.

Cause 6 of 10: TGW policy-table entry filters do not select matching rules.
AWS: GetTransitGatewayPolicyTableEntries honours its filters.
Emulator: it does not.
Why: a client cannot query policy rules.
Fix: the policy-table entries filter implementation.
Checks: ec2.transit-gateway-policy-table-entries-filters-select-matching-rules.

Cause 7 of 10: the CreateTransitGatewayPolicyTable denial omits AWS's per-request authorization detail.
AWS: an UnauthorizedOperation answer carries the authorization failure id and the encoded authorization message alongside the "User: <arn> is not authorized to perform: ec2:<Action> on resource: <arn> because no identity-based policy allows the <Action> action." text.
Emulator: the message is present but carries no authorization id and no encoded blob.
Why: a caller cannot decode the denial with sts:DecodeAuthorizationMessage.
Fix: the authorization denial serializer for this operation.
Checks: ec2.transit-gateway-policy-table-create-needs-the-action-on-the-gateway-rejected.

Cause 8 of 10: placement-group validation.
AWS: refuses a partition group with eight partitions, a group name of 256 characters, and ParentGroupId on a spread group — the last with "parent-group-id is only available with the 'cluster' strategy." being the emulator's own text rather than AWS's.
Emulator: accepts the first two and refuses the third with its own message.
Why: invalid placement groups are created, and the one refusal that fires is unmatched.
Fix: CreatePlacementGroup validation and refusal messages.
Checks: ec2.partition-placement-group-with-eight-partitions-rejected, ec2.placement-group-name-of-256-characters-rejected, ec2.spread-placement-group-with-a-parent-group-rejected.

Cause 9 of 10: resources leak across Regions.
AWS: a volume is regional — a tag filter in another Region lists none of it — and a launch naming another Region's subnet or security group is refused.
Emulator: a us-east-1 tag filter listed 1 volume created in us-west-2, and the cross-Region launch is accepted.
Why: region isolation is not real; a multi-Region client sees one global pool.
Fix: the per-Region partitioning of the EC2 resource store.
Checks: ec2.volume-is-regional-and-unknown-in-another-region, ec2.ec2mr-byvpc-launch-with-another-regions-subnet-or-security-group-rejected.

Cause 10 of 10: network-interface and CIDR validation gaps.
AWS: refuses an interface in a second VPC naming a group not associated with it; refuses AssociateVpcCidrBlock from another private range; refuses an ENI IPv6 prefix outside the subnet or on a subnet without an IPv6 block (and words that refusal its own way); refuses an auto-assign that would draw from an exhausted explicit CIDR reservation; refuses a dual-stack public hostname type on an IPv6-only interface.
Emulator: accepts them (for the IPv6-prefix case it refuses with its own template "Value (…) for parameter ipv6Prefixes is invalid. Prefix does not fall within the subnet's assignable address range …"; for the hostname case the change is applied but no IPv6 public hostname appears).
Why: addresses and groups that cannot exist on AWS are created here.
Fix: CreateNetworkInterface / AssignIpv6Addresses / AssociateVpcCidrBlock / ModifyNetworkInterfaceAttribute validation.
Checks: ec2.network-interface-in-second-vpc-with-unassociated-group-rejected, ec2.associate-vpc-cidr-block-from-another-private-range-rejected, ec2.eni-ipv6-prefix-outside-subnet-or-without-ipv6-block-rejected, ec2.explicit-cidr-reservation-exhausted-remainder-auto-assign-rejected, ec2.dual-stack-public-hostname-type-on-ipv6-only-interface-rejected.

## Evidence
Replay excerpts:
- transit-gateway-peering-attachment-describe-reflects-both-gateways: "filtering on the accepter gateway listed []"
- transit-gateway-vpn-connection-attaches-and-reaches-available: "vpn attachment available not reached within 30s; last []"
- tgw-vpc-attachment-without-options-gets-no-ipv6-interface-address: "one transit gateway interface with an IPv6 address in subnet-000000000000000bc not reached in 5s; last read []"
- tgw-vpc-attachment-holds-its-subnet-until-deleted: "expected the call to be refused, but it returned {... HTTPStatusCode 200 ...}"
- transit-gateway-policy-table-create-needs-the-action-on-the-gateway-rejected: "the denial carries no authorization id and encoded blob: 'You are not authorized to perform this operation. User: arn:aws:sts::…:assumed-role/… is not authorized to perform: ec2:CreateTransitGatewayPolicyTable on resource: arn:aws:ec2:us-west-2:…:transit-gateway/tgw-… because no identity-based policy allows the ec2:CreateTransitGatewayPolicyTable action.'"
- spread-placement-group-with-a-parent-group-rejected: answered ('InvalidParameterValue', "parent-group-id is only available with the 'cluster' strategy.")
- volume-is-regional-and-unknown-in-another-region: "us-east-1 tag filter listed 1 volume(s), expected none"
- eni-ipv6-prefix-outside-subnet-or-without-ipv6-block-rejected: "the outside-prefix refusal has another template: \"Value (2600:1f00:0:9601:c0d::/80) for parameter ipv6Prefixes is invalid. Prefix does not fall within the subnet's assignable address range 2600:1f00:0:9600::/64\""
- explicit-cidr-reservation-exhausted-remainder-auto-assign-rejected: "expected a refusal, but the call succeeded: {'NetworkInterface': {...}}"
- dual-stack-public-hostname-type-on-ipv6-only-interface-rejected: "no IPv6 public hostname after the change: {'DnsHostnameType': 'public-ipv6-dns-name'}"

## Steps to Reproduce
Boot the emulator and replay the suite. The TGW causes create attachments/route tables and read them back or poll them to available; the validation causes send one request AWS refuses; the region-scoping cause creates a resource in one Region and lists it from another.
