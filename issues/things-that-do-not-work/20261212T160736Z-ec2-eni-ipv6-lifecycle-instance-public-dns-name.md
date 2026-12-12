Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-network-interface-ipv6-assign-then-unassign
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-network-interface-ipv6-assign-then-unassign ec2-sshp-traj-keyless-public-instance-eic-push-and-eip-swap ec2-sshp-traj-ssh-ingress-rule-authoring-mistakes
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|DescribeNetworkInterfaces|2xx->2xx|$.DescribeNetworkInterfacesResponse.networkInterfaceSet.item.ipv6Address
Issue-Key: ec2|DescribeNetworkInterfaces|2xx->2xx|$.DescribeNetworkInterfacesResponse.networkInterfaceSet.item.ipv6AddressesSet.item.isPrimaryIpv6
Issue-Key: ec2|DescribeNetworkInterfaces|2xx->2xx|$.DescribeNetworkInterfacesResponse.networkInterfaceSet.item.ipv6AddressesSet
Issue-Key: ec2|DescribeNetworkInterfaces|2xx->2xx|$.DescribeNetworkInterfacesResponse.networkInterfaceSet.item.ipv6AddressesSet.item
Issue-Key: ec2|DescribeInstances|2xx->2xx|$.DescribeInstancesResponse.reservationSet.item.instancesSet.item.dnsName
Issue-Key: ec2|DescribeInstances|2xx->2xx|$.DescribeInstancesResponse.reservationSet.item.instancesSet.item.networkInterfaceSet.item.association.publicDnsName
Issue-Key: ec2|AuthorizeSecurityGroupIngress|4xx->4xx|$.Response.Errors.Error.Message
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 3b7c711ea3c84de7eb8a63cbf62a2cbd7de6a0aa

# ec2 ENI IPv6 lifecycle, instance public DNS name and ingress refusal text diverge from AWS

> _Note: this issue was identified against the code base at commit `3b7c711ea3c84de7eb8a63cbf62a2cbd7de6a0aa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeNetworkInterfaces

## Description
This bundle carries 4 net-new causes on the ec2 networking surface: two in ENI IPv6 state, one in the instance public-DNS representation, one in an ingress-validation refusal message. None is owned by an open issue.

Cause 1 of 4: AssignIpv6Addresses leaves the ENI's IPv6 representation incomplete (fixture ec2-network-interface-ipv6-assign-then-unassign, step task#6, DescribeNetworkInterfaces, 200/200).
AWS: Smithy ec2#NetworkInterfaceIpv6Address has members Ipv6Address (xmlName ipv6Address), IsPrimaryIpv6 (xmlName isPrimaryIpv6, boolean - 'Determines if an IPv6 address associated with a network interface is the primary IPv6 address') and PublicIpv6DnsName. After an address is assigned, each ipv6AddressesSet entry carries isPrimaryIpv6, and the interface also reports the top-level ipv6Address member for its IPv6 address. Recorded behavior pins isPrimaryIpv6 'false' and ipv6Address set to the assigned GUA.
Emulator: ipv6AddressesSet.item.isPrimaryIpv6 is absent (expected 'false', got None) and networkInterfaceSet.item.ipv6Address is absent (expected the assigned address, got None); only the nested ipv6Address inside ipv6AddressesSet is populated.
Why: a client that reads isPrimaryIpv6 to decide which GUA is primary (for example before EnableprimaryIpv6 / a primary-IPv6 migration) sees no field at all and cannot distinguish primary from secondary; a client that reads the interface-level ipv6Address sees an IPv6-enabled ENI as having no IPv6 address.
Fix: the DescribeNetworkInterfaces serializer plus the ENI state written by AssignIpv6Addresses - the per-address primary flag must be stored and emitted, and the interface-level ipv6Address must be projected from the address set.

Cause 2 of 4: UnassignIpv6Addresses does not remove the address from ENI state (fixture ec2-network-interface-ipv6-assign-then-unassign, step task#8, DescribeNetworkInterfaces, 200/200).
AWS: after UnassignIpv6Addresses succeeds for the ENI's only IPv6 address, DescribeNetworkInterfaces reports an empty ipv6AddressesSet for that interface. Recorded behavior: ipv6AddressesSet is empty.
Emulator: ipv6AddressesSet still contains the unassigned address; the replay polled the read 30 times and the entry was still present every time (type_mismatch: expected '', got {'item': {'ipv6Address': ...}}). The unassign call itself is accepted, so the client is told the removal succeeded.
Why: this is a lost mutation, not a formatting difference - the IPv6 address stays allocated forever. A client that unassigns and then re-assigns, or that counts addresses against the per-interface IPv6 limit, diverges permanently from AWS; teardown loops that wait for the address to disappear never terminate.
Fix: the UnassignIpv6Addresses handler's state mutation (remove the named addresses from the interface's IPv6 address set, including the primary/interface-level projection from cause 1).

Cause 3 of 4: instance public DNS name is not AWS's public-IPv4 hostname (fixture ec2-sshp-traj-keyless-public-instance-eic-push-and-eip-swap, step task#19; same cluster also at step task#24; DescribeInstances, 200/200).
AWS: Smithy ec2#InstanceNetworkInterfaceAssociation.PublicDnsName ('The public DNS name') and Instance.PublicDnsName. AWS forms it from the instance's associated public IPv4 address as ec2-<public-ipv4-with-dots-replaced-by-dashes>.<region>.compute.amazonaws.com (us-east-1 uses compute-1.amazonaws.com). The fixed text is the 'ec2-' prefix, the '.<region>.compute.amazonaws.com' suffix and the dash-encoding rule; the variable part is the instance's own associated public/Elastic IP taken from state.
Emulator: after the Elastic IP association, both dnsName and networkInterfaceSet.item.association.publicDnsName come back as 'ec2-3-0-0-2.us-west-2.compute.localhost' - a hostname built from an emulator-internal address and carrying a '.localhost' suffix - where the recording has the hostname formed from the associated Elastic IP under '.us-west-2.compute.amazonaws.com'. The replay classified this host_not_own: the emulator announces a name that is neither AWS's domain nor the address it is reached on.
Why: the announced name is unresolvable and unroutable for the client, and it is not derived from the Elastic IP the client just associated, so an SSH/EIC flow that connects by publicDnsName fails and an EIP swap cannot be observed through the DNS name at all. The domain suffix and the dash-encoded-public-IP rule are AWS requirements, not environment detail.
Fix: the DescribeInstances serializer / the public-DNS derivation in instance+address state - derive the name from the currently associated public IPv4 address and use the region's compute.amazonaws.com domain. The concrete IP value is per-environment; its encoding into the hostname and the domain are not.

Cause 4 of 4: AuthorizeSecurityGroupIngress port-range refusal is worded by the emulator (fixture ec2-sshp-traj-ssh-ingress-rule-authoring-mistakes, step task#7, 400/400).
AWS: recorded behavior only - the EC2 Query model does not enumerate this refusal's text. Status 400 with the recorded message 'Invalid value for portRange. Must specify both from and to ports with TCP/UDP.' The whole sentence is fixed text for this error class (a TCP/UDP ipPermissions entry that supplies only one of fromPort/toPort); it embeds no request value. The error code is unchanged by this divergence.
Emulator: returns 400 with "ipPermissions.1 must specify both fromPort and toPort for protocol 'tcp'" - different fixed text, and it injects the ipPermissions index and the protocol name as variables where AWS's message has none.
Why: the refusal is correct but unrecognisable. Clients and test suites that match AWS's message text (or surface it to an operator) see an unknown string, so retry/repair logic keyed on 'Invalid value for portRange' does not fire.
Fix: the AuthorizeSecurityGroupIngress validation path's message construction for a TCP/UDP permission missing one of fromPort/toPort.

## Evidence
Cause 1 - fixture ec2-network-interface-ipv6-assign-then-unassign step task#6, DescribeNetworkInterfaces, expected 200 / actual 200:
  $.DescribeNetworkInterfacesResponse.networkInterfaceSet.item.ipv6AddressesSet.item.isPrimaryIpv6: missing (expected 'false', got None)
  $.DescribeNetworkInterfacesResponse.networkInterfaceSet.item.ipv6Address: missing (expected the assigned GUA, got None)

Cause 2 - same fixture, step task#8, DescribeNetworkInterfaces, expected 200 / actual 200:
  $...networkInterfaceSet.item.ipv6AddressesSet: type_mismatch (expected '', got {'item': {'ipv6Address': <assigned GUA>}})
  $...networkInterfaceSet.item.ipv6AddressesSet.item: poll: still present after 30 attempt(s) (expected None, got {'ipv6Address': <assigned GUA>})

Cause 3 - fixture ec2-sshp-traj-keyless-public-instance-eic-push-and-eip-swap step task#19 (cluster also covers step task#24), DescribeInstances, expected 200 / actual 200:
  $...instancesSet.item.networkInterfaceSet.item.association.publicDnsName: host_not_own (expected 'ec2-<associated-eip-dashed>.us-west-2.compute.amazonaws.com', recorded as 'ec2-203-0-113-11.us-west-2.compute.amazonaws.com'; got 'ec2-3-0-0-2.us-west-2.compute.localhost')
  $...instancesSet.item.dnsName: host_not_own (same expected/actual pair)

Cause 4 - fixture ec2-sshp-traj-ssh-ingress-rule-authoring-mistakes step task#7, AuthorizeSecurityGroupIngress, expected 400 / actual 400, code unchanged:
  $.Response.Errors.Error.Message: value_mismatch
    expected: 'Invalid value for portRange. Must specify both from and to ports with TCP/UDP.'
    got:      "ipPermissions.1 must specify both fromPort and toPort for protocol 'tcp'"

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Causes 1 and 2: replay fixture ec2-network-interface-ipv6-assign-then-unassign. At step task#6 (DescribeNetworkInterfaces after AssignIpv6Addresses) check that each ipv6AddressesSet entry carries isPrimaryIpv6 and that the interface reports the top-level ipv6Address. At step task#8 (DescribeNetworkInterfaces after UnassignIpv6Addresses) check that ipv6AddressesSet is empty - the replay polls this read 30 times.
3. Cause 3: replay fixture ec2-sshp-traj-keyless-public-instance-eic-push-and-eip-swap step task#19 (and task#24) and compare DescribeInstances dnsName and networkInterfaceSet.item.association.publicDnsName: they must be 'ec2-<associated-public-IPv4-with-dashes>.us-west-2.compute.amazonaws.com', not a '.compute.localhost' name built from an internal address.
4. Cause 4: replay fixture ec2-sshp-traj-ssh-ingress-rule-authoring-mistakes step task#7 - an AuthorizeSecurityGroupIngress whose tcp ipPermissions entry supplies only one of fromPort/toPort - and compare the Response.Errors.Error.Message text.
