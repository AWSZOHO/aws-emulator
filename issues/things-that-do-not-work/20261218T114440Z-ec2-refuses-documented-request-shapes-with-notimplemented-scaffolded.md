Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.assign-private-ip-addresses-prefixes-with-prefix-count-rejected ec2.automatic-ipv4-prefix-drawn-from-prefix-cidr-reservation ec2.regional-nat-gateway-subnet-id-rejected-vpc-only-create-reaches-available-then-deleted ec2.run-instances-ipv6-address-count-in-ipv4-only-subnet-rejected ec2.s3-gateway-endpoint-delete-rejected-while-interface-endpoint-is-inbound-resolver-only ec2.s3-interface-endpoint-inbound-only-private-dns-without-gateway-endpoint-rejected ec2.spot-request-network-interfaces-with-top-level-subnet-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.assign-private-ip-addresses-prefixes-with-prefix-count-rejected|run#12|AssertionError|assert got == want, f"prefixes together with a prefix count must be refused {want!r}; got {got!r}"
Issue-Key: ec2|AssignPrivateIpAddresses|NotImplemented
Issue-Key: ec2.regional-nat-gateway-subnet-id-rejected-vpc-only-create-reaches-available-then-deleted|run#16|AssertionError|assert got == _SUBNET_REFUSAL, f"regional mode with a SubnetId answered {got!r}"
Issue-Key: ec2.run-instances-ipv6-address-count-in-ipv4-only-subnet-rejected|run#19|AssertionError|assert refusal == _REFUSAL, f"refusal was {refusal!r}, expected {_REFUSAL!r}"
Issue-Key: ec2|CreateVpcEndpoint|NotImplemented
Issue-Key: ec2.s3-interface-endpoint-inbound-only-private-dns-without-gateway-endpoint-rejected|run#28|AssertionError|assert err[0] == "InvalidParameter", f"the refusal code was {err[0]!r}"
Issue-Key: ec2|RequestSpotInstances|NotImplemented
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 5eb4691145a5b5c1041683c37df2dbe1c09d0fb6

# EC2 refuses documented request shapes with NotImplemented ('scaffolded but not implemented') inside otherwise implemented operations (5 causes)

> _Note: this issue was identified against the code base at commit `5eb4691145a5b5c1041683c37df2dbe1c09d0fb6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssignPrivateIpAddresses

## Description
Five net-new root causes in one service. Each is a modelled member/mode of an operation that IS implemented, so no scaffold-stub issue covers it: the operation answers, but the moment the request uses that member it returns the emulator's own `NotImplemented` error instead of doing the work (or instead of AWS's validation refusal).

Cause 1 of 5: AssignPrivateIpAddresses with IPv4 prefix delegation.
AWS: Smithy AssignPrivateIpAddressesRequest declares Ipv4Prefixes (list) and Ipv4PrefixCount (integer), and the output declares AssignedIpv4Prefixes; a request naming prefixes together with a prefix count is refused with ('InvalidParameterCombination', 'You may specify one and only one of privateIpAddressSet or secondaryPrivateIpAddressCount or ipv4Prefixes or ipv4PrefixCount, but not more than one of them.'), and a valid prefix request assigns the prefix.
Emulator: ('NotImplemented', 'operation AssignPrivateIpAddresses with IPv4 Prefix Delegation prefixes is scaffolded but not implemented in this emulator').
Fix: the Ipv4Prefixes path of the AssignPrivateIpAddresses handler and its state.
Traces: ec2.assign-private-ip-addresses-prefixes-with-prefix-count-rejected, ec2.automatic-ipv4-prefix-drawn-from-prefix-cidr-reservation.

Cause 2 of 5: CreateNatGateway in regional availability mode.
AWS: a regional NAT gateway is created without a SubnetId; naming a SubnetId with the regional availability mode is refused as an invalid parameter combination, and the VPC-only form reaches `available` and deletes.
Emulator: ('NotImplemented', 'operation CreateNatGateway with a regional availability mode is scaffolded but not implemented in this emulator').
Fix: the availability-mode branch of the CreateNatGateway handler.
Traces: ec2.regional-nat-gateway-subnet-id-rejected-vpc-only-create-reaches-available-then-deleted.

Cause 3 of 5: RunInstances with IPv6 addressing.
AWS: Ipv6AddressCount/Ipv6Addresses on a subnet that has no IPv6 CIDR is refused with ('InvalidParameterValue', 'Subnet does not contain any IPv6 CIDR block ranges'); on a dual-stack subnet the addresses are assigned.
Emulator: ('NotImplemented', 'operation RunInstances with IPv6 addresses is scaffolded but not implemented in this emulator').
Fix: the IPv6 branch of the RunInstances handler.
Traces: ec2.run-instances-ipv6-address-count-in-ipv4-only-subnet-rejected.

Cause 4 of 5: CreateVpcEndpoint with private DNS only for inbound resolver endpoints.
AWS: PrivateDnsOnlyForInboundResolverEndpoint is a modelled DnsOptions value; the endpoint is created, and the matching gateway-endpoint dependency is enforced on delete.
Emulator: ('NotImplemented', 'operation CreateVpcEndpoint with private DNS only for inbound resolver endpoints is scaffolded but not implemented in this emulator') — the dependent check then reports 'the refusal code was NotImplemented'.
Fix: the DnsOptions branch of the CreateVpcEndpoint handler.
Traces: ec2.s3-gateway-endpoint-delete-rejected-while-interface-endpoint-is-inbound-resolver-only, ec2.s3-interface-endpoint-inbound-only-private-dns-without-gateway-endpoint-rejected.

Cause 5 of 5: RequestSpotInstances with a network interface specification.
AWS: LaunchSpecification.NetworkInterfaces is modelled; a top-level SubnetId beside a network-interface specification is refused as an invalid parameter combination.
Emulator: ('NotImplemented', 'operation RequestSpotInstances with a network interface specification is scaffolded but not implemented in this emulator').
Fix: the NetworkInterfaces path of the RequestSpotInstances handler.
Traces: ec2.spot-request-network-interfaces-with-top-level-subnet-rejected.

Why (all five): `NotImplemented` is not a code AWS returns for these requests. A client using a documented, modelled member gets a 5xx-class service failure instead of the resource or the validation refusal, and cannot distinguish an emulator gap from a service outage.

## Evidence
Expected (AWS) vs Actual (emulator), per cause:
1) InvalidParameterCombination 'You may specify one and only one of privateIpAddressSet or secondaryPrivateIpAddressCount or ipv4Prefixes or ipv4PrefixCount, but not more than one of them.' vs ('NotImplemented', 'operation AssignPrivateIpAddresses with IPv4 Prefix Delegation prefixes is scaffolded but not implemented in this emulator').
2) regional NAT gateway created / SubnetId refused vs ('NotImplemented', 'operation CreateNatGateway with a regional availability mode is scaffolded but not implemented in this emulator').
3) InvalidParameterValue 'Subnet does not contain any IPv6 CIDR block ranges' vs ('NotImplemented', 'operation RunInstances with IPv6 addresses is scaffolded but not implemented in this emulator').
4) endpoint created vs ('NotImplemented', 'operation CreateVpcEndpoint with private DNS only for inbound resolver endpoints is scaffolded but not implemented in this emulator'); the follow-on delete check reports 'the refusal code was NotImplemented'.
5) InvalidParameterCombination vs ('NotImplemented', 'operation RequestSpotInstances with a network interface specification is scaffolded but not implemented in this emulator').

## Steps to Reproduce
1) AssignPrivateIpAddresses(NetworkInterfaceId=eni, Ipv4Prefixes=['10.0.1.0/28'], Ipv4PrefixCount=1).
2) CreateNatGateway with the regional availability mode and a SubnetId, then without one.
3) RunInstances into an IPv4-only subnet with Ipv6AddressCount=1.
4) CreateVpcEndpoint(VpcEndpointType='Interface', DnsOptions={'PrivateDnsOnlyForInboundResolverEndpoint': True}).
5) RequestSpotInstances with LaunchSpecification.NetworkInterfaces and a top-level SubnetId.
