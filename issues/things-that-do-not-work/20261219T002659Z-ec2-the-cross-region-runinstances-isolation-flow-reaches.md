Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.ec2mr-byvpc-launch-with-another-regions-subnet-or-security-group-rejected ec2.ena-queue-count-above-the-m8i-flex-2xlarge-interface-maximum-rejected ec2.ena-queue-count-over-the-m8gb-large-interface-maximum-rejected ec2.nfwr-workload-instance-default-route-resolves-dmz-attachment ec2.run-instances-enclave-options-rejected-on-unsupported-type ec2.run-instances-subnet-zone-mismatched-availability-zone-rejected ec2.tgwc-attachment-second-route-table-association-rejected ec2.tgwc-attachments-associate-propagate-and-route-both-vpcs ec2.tgwc-unpropagated-route-table-blocked-from-return-route ec2.transit-gateway-connect-fifth-peer-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 13c6b13b154b7bb758a8888d1c844db07719aa0a

# ec2: the cross-Region RunInstances isolation flow reaches no verdict — the check is killed at its 60 s budget with no refusal and no launch observed

> _Note: this issue was identified against the code base at commit `13c6b13b154b7bb758a8888d1c844db07719aa0a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
One cause.

Cause 1 of 1: the two-Region RunInstances isolation flow never produces an answer the check can grade. Failing check id: ec2.ec2mr-byvpc-launch-with-another-regions-subnet-or-security-group-rejected.

AWS: RunInstances is modelled with no error shapes (Smithy: RunInstances input ImageId/MinCount/MaxCount/NetworkInterfaces, output Reservation, errors: [] — the EC2 query protocol carries its refusals as error codes), so the requirement here is the recorded behaviour of the two refusals and the two accepted launches. A RunInstances in one Region whose NetworkInterfaces[0].SubnetId is a subnet of another Region is refused with error code InvalidSubnetID.NotFound and the message "The subnet ID '<subnet-id>' does not exist" — fixed text "The subnet ID '", "' does not exist", with the subnet id taken verbatim from the request. A RunInstances using the caller Region's own subnet but a SecurityGroup id from the other Region is refused with error code InvalidGroup.NotFound and the message "The security group '<group-id>' does not exist in VPC '<vpc-id>'" — fixed text "The security group '", "' does not exist in VPC '", "'", with the group id from the request and the VPC id of the named subnet from state. Neither refusal launches anything (DescribeInstances filtered by the request's Name tag returns no instance in either Region), and the same ids used in their own Region launch one instance that DescribeInstances reports under that VPC with the requested SubnetId and SecurityGroups. Every one of those calls is a control-plane call that answers immediately; the check's own settle polls are capped at 120 s and poll only DescribeVpcs/DescribeInstances.

Emulator: the check reaches no assertion at all. The replay reports only "the check timed out: its process outlived its 60s budget and was killed" — no refusal code, no message, no Reservation and no DescribeInstances read were captured, so the flow produced no gradable answer inside the budget the suite gives it.

Why: a client doing the ordinary two-Region thing (create VPC+subnet+security group in two Regions, then launch) gets neither of AWS's two refusals nor a settled launch within a session; it cannot tell a cross-Region id apart from a valid one, and anything built on that isolation (region-pinned provisioning, cross-Region guard rails) stalls instead of failing fast.

Hypothesis: the flow spends the budget either on RunInstances/DescribeInstances not answering promptly or on launched instances never becoming visible to a DescribeInstances vpc-id filter, so the check's first settle poll never converges.

Fix: the RunInstances handler and its subnet/security-group resolution (the Region-scoped lookup of SubnetId and NetworkInterfaces[].Groups) plus the instance state/read-back path that DescribeInstances serves — it must answer the two refusals above synchronously and make an accepted launch visible to a vpc-id filtered DescribeInstances.

Related open issue (similar, but it does NOT carry this check's replay key, so it does not cover it): 20261111T133150Z-ec2-4-net-new-causes-resources-leak-across.md (resources leak across Regions).

Traces: ec2.ec2mr-byvpc-launch-with-another-regions-subnet-or-security-group-rejected.

## Evidence
Expected: RunInstances in us-west-2 with the us-east-1 subnet answers (InvalidSubnetID.NotFound, "The subnet ID '<subnet-id>' does not exist"); RunInstances in us-west-2 with its own subnet and the us-east-1 group answers (InvalidGroup.NotFound, "The security group '<group-id>' does not exist in VPC '<vpc-id>'"); neither leaves an instance; the same-Region launch is visible to DescribeInstances(Filters=[vpc-id]) with the requested SubnetId and SecurityGroups.
Actual: no response at all was captured — the suite reports '[mismatch] ec2.ec2mr-byvpc-launch-with-another-regions-subnet-or-security-group-rejected / Error: the check timed out: its process outlived its 60s budget and was killed'. The check's own polls are capped at 120 s and nothing was graded.

## Steps to Reproduce
1. In us-east-1 and us-west-2 each: CreateVpc, CreateSubnet (in a zone offering t3.micro), CreateSecurityGroup, waiting for the VPC to read 'available'.
2. In us-west-2: RunInstances(ImageId=<al2023 ami>, InstanceType=t3.micro, MinCount=1, MaxCount=1, NetworkInterfaces=[{DeviceIndex:0, SubnetId:<us-east-1 subnet>}]) — expect InvalidSubnetID.NotFound.
3. In us-west-2: RunInstances(..., NetworkInterfaces=[{DeviceIndex:0, SubnetId:<us-west-2 subnet>, Groups:[<us-east-1 group>]}]) — expect InvalidGroup.NotFound.
4. DescribeInstances(Filters=[{tag:Name}]) in both Regions — expect no instance from the refused launches.
5. In us-east-1: RunInstances with its own subnet and group; DescribeInstances(Filters=[{vpc-id}]) must report it with that SubnetId and group.
Replay: ec2.ec2mr-byvpc-launch-with-another-regions-subnet-or-security-group-rejected.
