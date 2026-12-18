Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.allocate-address-pool-and-border-group-round-trip ec2.allocate-address-recovers-a-released-ip-as-a-new-allocation ec2.allocate-address-in-an-unknown-network-border-group-rejected ec2.release-address-naming-another-existing-border-group-rejected ec2.release-address-with-unknown-network-border-group-rejected ec2.eip-association-to-unassigned-private-ip-rejected ec2.elastic-ip-on-a-secondary-private-ip-leaves-the-primary-unbound ec2.disassociate-address-by-public-ip-of-an-unassociated-vpc-address-rejected ec2.describe-addresses-by-a-released-public-ip-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|AllocateAddress|InvalidParameterValue
Issue-Key: ec2|AllocateAddress|InvalidAddress.NotFound
Issue-Key: ec2.allocate-address-in-an-unknown-network-border-group-rejected|run#16|AssertionError|assert refused == (
Issue-Key: ec2.release-address-naming-another-existing-border-group-rejected|run#14|AssertionError|assert (code, message) == (
Issue-Key: ec2.release-address-with-unknown-network-border-group-rejected|run#13|AssertionError|assert (code, message) == (
Issue-Key: ec2.eip-association-to-unassigned-private-ip-rejected|run#22|AssertionError|assert (code, message) == want, (
Issue-Key: ec2.elastic-ip-on-a-secondary-private-ip-leaves-the-primary-unbound|run#40|AssertionError|assert got[alloc_b] == (assoc_b, eni_id, secondary), (
Issue-Key: ec2.disassociate-address-by-public-ip-of-an-unassociated-vpc-address-rejected|_refusal#36|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: ec2.describe-addresses-by-a-released-public-ip-rejected|run#10|AssertionError|assert (code, message) == ("InvalidAddress.NotFound", f"Address '{freed_ip}' not found."), (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 5eb4691145a5b5c1041683c37df2dbe1c09d0fb6

# EC2 Elastic IP addresses: no Amazon pool, no network border groups, released addresses unrecoverable and the association refusals misworded (7 causes)

> _Note: this issue was identified against the code base at commit `5eb4691145a5b5c1041683c37df2dbe1c09d0fb6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AllocateAddress

## Description
Seven net-new root causes in one service, all in the Elastic IP address path. The open issue 20261217T212524Z-ec2-refusals-answer-the-wrong-error-code-or.md carries the `allocate-address-from-an-unknown-public-ipv4-pool-rejected` and `allocate-address-recovering-an-address-still-held-rejected` keys only; these seven are not on it.

Cause 1 of 7: AllocateAddress refuses the Amazon-provided pool.
AWS: Smithy AllocateAddressRequest declares PublicIpv4Pool; the Amazon-provided pool is addressable and the allocation succeeds, with the answer echoing PublicIpv4Pool and NetworkBorderGroup (both modelled in AllocateAddressResult).
Emulator: ('InvalidParameterValue', "Invalid value 'amazon' for publicIpv4Pool. No address pool of this account has an address to allocate") — the pool is not known at all.
Fix: the AllocateAddress handler's pool resolution and the address-pool state.
Traces: ec2.allocate-address-pool-and-border-group-round-trip.

Cause 2 of 7: a released address cannot be re-allocated by Address.
AWS: AllocateAddress(Address=<an address this account just released>) succeeds and returns a new AllocationId for the same address.
Emulator: ('InvalidAddress.NotFound', "The Elastic IP address '<ip>' does not exist or is not available.") — the released address leaves the account's pool entirely. The fixed text is 'The Elastic IP address ' + ' does not exist or is not available.'; the address is the request's.
Fix: the release path's address state (the address must return to the account's pool) and AllocateAddress's Address handling.
Traces: ec2.allocate-address-recovers-a-released-ip-as-a-new-allocation.

Cause 3 of 7: an unknown NetworkBorderGroup is refused with the emulator's own message.
AWS: the refusal names the group AWS cannot serve, not the Region's advertised set.
Emulator: ('InvalidParameterValue', "Invalid value 'us-west-2-zzz-9' for networkBorderGroup. Region 'us-west-2' advertises addresses from 'us-west-2'").
Fix: the NetworkBorderGroup validation of AllocateAddress.
Traces: ec2.allocate-address-in-an-unknown-network-border-group-rejected.

Cause 4 of 7: ReleaseAddress with a NetworkBorderGroup never finds the address.
AWS: ReleaseAddress naming a border group other than the allocation's is refused as a border-group mismatch; an unknown group is refused as an invalid group — in both cases the allocation is still found.
Emulator: ('InvalidAddress.NotFound', "The Elastic IP address '<ip>' does not exist or is not available.") for both a real other group and an unknown one, i.e. the NetworkBorderGroup member turns a known address into a missing one.
Fix: ReleaseAddress's lookup — the border group must be compared, not folded into the key.
Traces: ec2.release-address-naming-another-existing-border-group-rejected, ec2.release-address-with-unknown-network-border-group-rejected.

Cause 5 of 7: AssociateAddress's private-address refusal is reworded.
AWS: ('InvalidParameterValue', '<private-ip> is not mapped to the interface <eni-id>') — fixed text ' is not mapped to the interface ', variables the requested PrivateIpAddress and the interface id.
Emulator: ('InvalidParameterValue', "Invalid value '<ip>' for privateIpAddress. The network interface '<eni-id>' does not have that private IP address").
Fix: the AssociateAddress validation message.
Traces: ec2.eip-association-to-unassigned-private-ip-rejected.

Cause 6 of 7: associating an address with a secondary private IP also binds the primary.
AWS: AssociateAddress(PrivateIpAddress=<secondary>) binds the address to that secondary address only; the primary private address keeps no association, and DescribeAddresses reports the association against the secondary.
Emulator: the association reads back wrong — 'the address associated with <secondary ip> reads (association match, interface match, private ip) = (False, False, None)'.
Fix: the address-association state on the network interface.
Traces: ec2.elastic-ip-on-a-secondary-private-ip-leaves-the-primary-unbound.

Cause 7 of 7: DisassociateAddress/DescribeAddresses by public IP of a VPC address.
AWS refuses a VPC address named by PublicIp with the documented InvalidParameterValue-class refusal for that form, and DescribeAddresses by a released public IP is refused as not found; the emulator's answers for both diverge from the recorded refusal.
Fix: the PublicIp branch of DisassociateAddress and of DescribeAddresses' filters.
Traces: ec2.disassociate-address-by-public-ip-of-an-unassociated-vpc-address-rejected, ec2.describe-addresses-by-a-released-public-ip-rejected.

Why (all seven): address allocation, recovery and release are the normal lifecycle of an Elastic IP. A client that releases and re-allocates an address loses it for good, a client that passes the Amazon pool or a border group gets an error AWS never returns, and a client branching on InvalidAddress.NotFound concludes the address is gone when the request was merely scoped wrongly.

## Evidence
Expected (AWS) vs Actual (emulator):
1) AllocateAddress(PublicIpv4Pool='amazon') succeeds vs InvalidParameterValue "Invalid value 'amazon' for publicIpv4Pool. No address pool of this account has an address to allocate".
2) AllocateAddress(Address=<just released>) returns a new AllocationId vs InvalidAddress.NotFound "The Elastic IP address '3.0.0.2' does not exist or is not available.".
3) emulator: InvalidParameterValue "Invalid value 'us-west-2-zzz-9' for networkBorderGroup. Region 'us-west-2' advertises addresses from 'us-west-2'".
4) ReleaseAddress(NetworkBorderGroup='us-west-2-lax-1'|'us-west-2-sim-1') vs InvalidAddress.NotFound "The Elastic IP address '3.0.0.2' does not exist or is not available.".
5) InvalidParameterValue '10.73.1.21 is not mapped to the interface eni-...' vs InvalidParameterValue "Invalid value '10.73.1.21' for privateIpAddress. The network interface 'eni-...' does not have that private IP address".
6) association on the secondary address reads (association match, interface match, private ip) = (False, False, None).
7) DisassociateAddress/DescribeAddresses by public IP diverge from the recorded refusal.

## Steps to Reproduce
1) AllocateAddress(Domain='vpc', PublicIpv4Pool='amazon').
2) AllocateAddress, ReleaseAddress, then AllocateAddress(Address=<that address>).
3) AllocateAddress(NetworkBorderGroup='us-west-2-zzz-9').
4) AllocateAddress, then ReleaseAddress(AllocationId=..., NetworkBorderGroup=<another existing group>) and with an unknown group.
5) AssociateAddress(AllocationId=..., NetworkInterfaceId=eni, PrivateIpAddress=<an address not on the eni>).
6) Assign a secondary private IP, AssociateAddress against it, then DescribeAddresses.
7) DisassociateAddress(PublicIp=<a VPC address>) and DescribeAddresses(PublicIps=[<a released address>]).
