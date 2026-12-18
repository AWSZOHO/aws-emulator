Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.flow-log-to-a-bucket-whose-policy-has-no-room-for-delivery-grants-rejected ec2.delete-gateway-endpoints-all-succeed-empty-unsuccessful-and-routes-removed ec2.gateway-edge-association-with-a-route-outside-the-vpc-cidr-rejected ec2.ingress-rule-description-over-255-characters-rejected ec2.ipv6-border-group-without-amazon-provided-block-rejected ec2.multiattach-detaching-one-guest-leaves-the-other-attachment-live-and-its-bytes-intact ec2.route-server-propagation-into-an-unassociated-vpc-table-rejected ec2.vpc-encryption-control-efs-exclusion-off-enum-rejected ec2.delete-transit-gateway-with-vpc-attachment-rejected ec2.disassociate-transit-gateway-route-table-not-associated-rejected ec2.describe-instances-ipv6-address-filters-match-only-own-dual-stack-instance ec2.ec2-attach-volume-to-a-device-name-already-in-use-rejected ec2.vpc-name-resolution-sts-interface-endpoint-private-dns-and-policy-deny-in-a-private-subnet
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.flow-log-to-a-bucket-whose-policy-has-no-room-for-delivery-grants-rejected|run#20|AssertionError|assert refused.get("FlowLogIds") == [], (
Issue-Key: ec2.delete-gateway-endpoints-all-succeed-empty-unsuccessful-and-routes-removed|run#28|AssertionError|assert got == want, f"a repeat delete of deleted endpoints reported {got!r}, expected {want!r}"
Issue-Key: ec2.gateway-edge-association-with-a-route-outside-the-vpc-cidr-rejected|_refused#13|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {answer!r}")
Issue-Key: ec2.ingress-rule-description-over-255-characters-rejected|run#15|AssertionError|assert got == expected, f"a {_LIMIT + 1}-character description gave {got!r}, expected {expected!r}"
Issue-Key: ec2.ipv6-border-group-without-amazon-provided-block-rejected|_refusal#9|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: ec2.multiattach-detaching-one-guest-leaves-the-other-attachment-live-and-its-bytes-intact|_poll_until#31|Timeout|time.sleep(interval_s)
Issue-Key: ec2.route-server-propagation-into-an-unassociated-vpc-table-rejected|run#17|AssertionError|assert got == want, f"propagating into the other VPC's table answered {got!r}, want {want!r}"
Issue-Key: ec2.vpc-encryption-control-efs-exclusion-off-enum-rejected|run#8|AssertionError|assert (ready["Mode"], _efs_state(ready)) == ("monitor", None), (
Issue-Key: ec2.delete-transit-gateway-with-vpc-attachment-rejected|run#19|AssertionError|assert (code, message) == (
Issue-Key: ec2.disassociate-transit-gateway-route-table-not-associated-rejected|run#25|AssertionError|assert (code, message) == (
Issue-Key: ec2|RunInstances|NotImplemented
Issue-Key: ec2.ec2-attach-volume-to-a-device-name-already-in-use-rejected|_run_guest#24|AssertionError|assert inv["Status"] == "Success", (
Issue-Key: ec2.vpc-name-resolution-sts-interface-endpoint-private-dns-and-policy-deny-in-a-private-subnet|_probe#2|AssertionError|assert inv["ResponseCode"] == 0, (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ff42e7579fdc8ba24403fdeefa377100f38698a1

# ec2 — 10 causes: flow logs, gateway endpoints, multi-attach, route server, VPC encryption control and remaining refusal gaps

> _Note: this issue was identified against the code base at commit `ff42e7579fdc8ba24403fdeefa377100f38698a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFlowLogs

## Description
The remaining ten net-new root causes from this sweep.

Cause 1 of 10: CreateFlowLogs does not check that the destination bucket's policy has room for the delivery grants.
AWS: refuses the flow log when the bucket policy cannot accept the log-delivery statements.
Emulator: creates it (['fl-00000000000000098']).
Why: a flow log that can never deliver is reported as created.
Fix: the CreateFlowLogs S3 destination validation.
Checks: ec2.flow-log-to-a-bucket-whose-policy-has-no-room-for-delivery-grants-rejected.

Cause 2 of 10: deleting gateway VPC endpoints in a batch does not remove their routes.
AWS: DeleteVpcEndpoints over gateway endpoints returns all successes with an empty Unsuccessful list AND removes the prefix-list routes those endpoints installed.
Emulator: the routes survive the delete.
Why: traffic keeps being routed to a prefix list for an endpoint that no longer exists.
Fix: the DeleteVpcEndpoints gateway path's route cleanup.
Checks: ec2.delete-gateway-endpoints-all-succeed-empty-unsuccessful-and-routes-removed.

Cause 3 of 10: a gateway (edge) route-table association with a route outside the VPC CIDR.
AWS: refuses the association.
Emulator: accepts it.
Why: an edge association AWS forbids is created.
Fix: AssociateRouteTable gateway/edge validation.
Checks: ec2.gateway-edge-association-with-a-route-outside-the-vpc-cidr-rejected.

Cause 4 of 10: security-group rule descriptions are not length-checked.
AWS: refuses an ingress rule description over 255 characters.
Emulator: accepts it.
Why: a description AWS truncates/refuses is stored.
Fix: AuthorizeSecurityGroupIngress rule-description validation.
Checks: ec2.ingress-rule-description-over-255-characters-rejected.

Cause 5 of 10: an IPv6 NetworkBorderGroup without an Amazon-provided IPv6 block.
AWS: refuses the association.
Emulator: accepts it.
Why: an IPv6 border group with no address source is created.
Fix: AssociateVpcCidrBlock IPv6 border-group validation.
Checks: ec2.ipv6-border-group-without-amazon-provided-block-rejected.

Cause 6 of 10: detaching one guest from a multi-attach volume drops the other attachment.
AWS: the surviving attachment stays live and its bytes are intact.
Emulator: it does not.
Why: a multi-attach consumer loses its volume when an unrelated consumer detaches.
Fix: the volume attachment state for MultiAttachEnabled volumes.
Checks: ec2.multiattach-detaching-one-guest-leaves-the-other-attachment-live-and-its-bytes-intact.

Cause 7 of 10: route-server propagation into a route table that is not associated with the route server.
AWS: refuses the propagation.
Emulator: accepts it.
Why: BGP routes are propagated into a table AWS would never accept.
Fix: EnableRouteServerPropagation association check.
Checks: ec2.route-server-propagation-into-an-unassociated-vpc-table-rejected.

Cause 8 of 10: VPC encryption control defaults and its exclusion enum.
AWS: a new VPC encryption control reports the mode and EFS exclusion the request asked for, and an off-enum EFS exclusion value is refused with EC2's own error.
Emulator: a new control reports Mode 'monitor' and EFS exclusion 'disabled' regardless, and the off-enum value is not refused as AWS refuses it.
Why: the encryption posture a client set is not the one reported.
Fix: the VPC encryption-control state and its validation.
Checks: ec2.vpc-encryption-control-efs-exclusion-off-enum-rejected.

Cause 9 of 10: DeleteTransitGateway / DisassociateTransitGatewayRouteTable IncorrectState wording.
AWS: refuses a gateway that still has non-deleted attachments, and a disassociate for a table the attachment is not associated with, each with AWS's own IncorrectState text.
Emulator: answers ('IncorrectState', 'tgw-… has non-deleted Transit Gateway Attachments and cannot be deleted.') and ('IncorrectState', 'tgw-attach-… is not associated with tgw-rtb-…') — its own templates (the ids are the variable parts).
Why: unmatched refusal text on two teardown paths.
Fix: those two refusal messages.
Checks: ec2.delete-transit-gateway-with-vpc-attachment-rejected, ec2.disassociate-transit-gateway-route-table-not-associated-rejected.

Cause 10 of 10: DescribeInstances IPv6 filters, and guest-observable paths that depend on a userland the launched guest does not have.
AWS: the ipv6-address / network-interface.ipv6-addresses.ipv6-address filters select only the caller's dual-stack instance; a guest can format a filesystem (mkfs.ext4) on an attached volume and can open an HTTPS URL with urllib, so AttachVolume device-name conflicts and interface-endpoint private-DNS policy behaviour are observable.
Emulator: the IPv6 filters do not select correctly, and the guest scripts fail with rc=127 "sh: mkfs.ext4: command not found" and a urllib traceback, so those checks cannot reach the behaviour under test. This is the same guest-userland root cause as open issue 20261115T003554Z-ec2-guests-observe-nothing-in-guest-commands-exit.md, which does not carry these three checks.
Why: a client cannot filter instances by IPv6 address, and guest-observable EC2 behaviour cannot be exercised at all.
Fix: the DescribeInstances IPv6 filters, and the guest image/userland the emulator boots for launched instances.
Checks: ec2.describe-instances-ipv6-address-filters-match-only-own-dual-stack-instance, ec2.ec2-attach-volume-to-a-device-name-already-in-use-rejected, ec2.vpc-name-resolution-sts-interface-endpoint-private-dns-and-policy-deny-in-a-private-subnet.

## Evidence
Replay excerpts:
- flow-log-to-a-bucket-whose-policy-has-no-room-for-delivery-grants-rejected: "a flow log to a bucket with no policy room was created: ['fl-00000000000000098']"
- vpc-encryption-control-efs-exclusion-off-enum-rejected: "a new control reports Mode 'monitor' and EFS exclusion 'disabled'"
- delete-transit-gateway-with-vpc-attachment-rejected: "unexpected refusal for a gateway with an attachment: ('IncorrectState', 'tgw-0000000000000009a has non-deleted Transit Gateway Attachments and cannot be deleted.')"
- disassociate-transit-gateway-route-table-not-associated-rejected: "unexpected refusal for a table the attachment is not associated with: ('IncorrectState', 'tgw-attach-0000000000000009d is not associated with tgw-rtb-0000000000000009c')"
- ec2-attach-volume-to-a-device-name-already-in-use-rejected: "round-tripping a nonce through vol-000000000000000b3: the guest script was 'Failed' ('Failed'); rc=127 stdout='' stderr='sh: mkfs.ext4: command not found\n'"
- vpc-name-resolution-sts-interface-endpoint-private-dns-and-policy-deny-in-a-private-subnet: "the probe script itself failed on the guest (status='Failed' rc=1): stderr='Traceback ... File \"urllib.request\", line 187, in urlopen ...'"

## Steps to Reproduce
Boot the emulator and replay the suite. Causes 1-8 each send one EC2 request and read back the result or assert the refusal; cause 9 asserts two teardown refusal messages; cause 10 filters DescribeInstances by IPv6 address and runs two guest-observable scenarios.
