Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them
Issue-Key: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them|_poll#5|Timeout|time.sleep(min(interval_s, max(0.0, deadline - time.monotonic())))
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: c793a15818dc8166c6caef90b0d98e9d35102cff

# ec2__ssm: the transit-gateway cross-VPC forwarding and blackhole data-plane scenario reaches no verdict — the check is killed at its 60 s budget in the managed-node bring-up and Run Command phases

> _Note: this issue was identified against the code base at commit `c793a15818dc8166c6caef90b0d98e9d35102cff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceInformation

## Description
Cause 1 of 1: the transit-gateway cross-VPC data-plane scenario produces no observable answer — the replay is killed at its budget (`Check timed out after 60.0s`) before a single forwarding, blackhole, delete or restore leg is evaluated. The suite marked this failure neither ALREADY FILED nor OWNED, so no open issue carries its current replay key. Related but NOT covering: open issues 20261219T224535Z-ec2-ssm-the-transit-gateway-forwarding-and-blackhole.md, 20261219T230144Z-ec2-ssm-2-causes-the-transit-gateway-cross.md and 20261221T225314Z-ec2-ssm-the-transit-gateway-cross-vpc-forwarding.md describe the same scenario but none carries this check's replay key (the run is killed at a different frame), and 20261111T133150Z-ec2-ssm-4-net-new-causes-guests-never.md covers guests never coming Online in other scenarios, not this one.

AWS: two VPCs (10.60.0.0/16 and 10.61.0.0/16) attached to one transit gateway, each VPC route table carrying a route for the peer CIDR targeting the TGW and the TGW route table carrying a static route per attachment, give instances launched from the AL2023 public-parameter AMI with the AmazonSSMManagedInstanceCore profile that register as managed nodes: ssm:DescribeInstanceInformation lists each InstanceId with PingStatus 'Online' (Smithy com.amazonaws.ssm#AmazonSSM: DescribeInstanceInformation -> InstanceInformationList; InstanceInformation$PingStatus -> PingStatus enum Online/ConnectionLost/Inactive), and ssm:SendCommand(DocumentName='AWS-RunShellScript') followed by ssm:GetCommandInvocation returns Status 'Success' with the script's bytes in StandardOutputContent (Smithy: GetCommandInvocation$Status -> CommandInvocationStatus, $StandardOutputContent @length max 24000, $ResponseCode default 0). On that basis a client observes that the TGW forwards TCP between the two VPCs (the far guest logs a client address inside 10.60.0.0/16), that blackholing or deleting the forward route — or blackholing only the return route — DROPS the packet so the client's SYN is simply unanswered (a socket timeout, never a connection refusal, which is what proves the transit gateway made the decision), and that restoring each route resumes the traffic. Reference: https://docs.aws.amazon.com/vpc/latest/tgw/tgw-route-tables.html; the SYN-drop-vs-RST distinction is recorded behavior only.

Emulator: none of that is answered. The replay reports `[mismatch] ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them -> Check timed out after 60.0s`; the whole budget is consumed in the bring-up/poll loops — the transit gateway and attachments settling, then DescribeInstanceInformation polled for PingStatus 'Online' on the server and client, then the SendCommand/GetCommandInvocation phases that carry the in-guest listener and client. No status, no guest stdout and no reachability verdict is served for transit-gateway route-table forwarding.

Why: a client that provisions a transit gateway and expects cross-VPC reachability, or relies on a blackhole route to stop traffic, gets no answer at all from the emulator. Its managed nodes never report Online and its in-guest probes never return output, so every reachability decision hangs instead of resolving; a working TGW path and a broken one are indistinguishable, and a suite built on this scenario can neither pass nor fail.

Fix: the EC2 instance / SSM-agent registration state that makes a launched instance reach PingStatus 'Online' and the Run Command execution path that actually runs AWS-RunShellScript in the guest and returns its stdout to GetCommandInvocation, plus the VPC data-plane forwarding decision that consults transit-gateway route tables, treating a blackholed or absent route as a silent drop rather than a refusal.

Traces: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them.

## Evidence
Failing check ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them, verdict [mismatch].
Actual (emulator): "Error: Check timed out after 60.0s" — no assertion inside the check is ever reached; the run is spent polling ec2:DescribeTransitGateways/attachment state and ssm:DescribeInstanceInformation for PingStatus 'Online', and in the SendCommand/GetCommandInvocation phase that starts the in-guest HTTP listener and runs the client probe.
Expected (AWS): the scenario completes inside its budget — DescribeInstanceInformation reports PingStatus 'Online' for both nodes, GetCommandInvocation returns Status 'Success' with ResponseCode 0 and the guest script's stdout, and then each leg decides: TCP from the client VPC to the server's private address on tcp/8080 connects across the transit gateway and the server logs a client address inside 10.60.0.0/16; with the forward route blackholed, deleted, or the return route blackholed, the client's connection attempt ends as an unanswered SYN (timeout, not a refusal); restoring each route makes it connect again, both guests stay healthy, and teardown removes everything created.
VPC/subnet/instance/attachment ids, the generated name prefix and the nonce are per-run values; the requirement is that the nodes reach Online and Run Command returns guest stdout quickly enough for the scenario to decide, and that TGW route-table state (present / blackholed / deleted, per direction) governs forwarding versus a silent drop.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Run check ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them. It creates two VPCs (10.60.0.0/16 with subnet 10.60.1.0/24 and 10.61.0.0/16 with subnet 10.61.1.0/24) in one AZ, a server security group admitting only tcp/8080 from 10.60.0.0/16, an instance role with arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore, a transit gateway with one VPC attachment per VPC plus a static TGW route per VPC CIDR and a VPC route per table targeting the TGW, and t3.micro server/client instances from /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64.
3. Observe that the check never leaves the ssm:DescribeInstanceInformation 'Online' poll and the ssm:SendCommand(AWS-RunShellScript) + ssm:GetCommandInvocation phases, and is killed at the 60 s budget with no leg evaluated.
4. Compare with AWS, where both nodes report PingStatus 'Online', the in-guest client connects to the server across the transit gateway, each blackholed/deleted route leg leaves the SYN unanswered (timeout, not a refusal), and restoring the route resumes traffic.
5. Re-replay check ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them to confirm the fix.
