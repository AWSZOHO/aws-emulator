Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them
Issue-Key: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them|<lambda>#5|Timeout|lambda: ec2.describe_instances(InstanceIds=[instance_id]),
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 1956257470a66da01b2189e9d021582a520c6ef2

# ec2__ssm: the transit-gateway cross-VPC forwarding and blackhole data-plane scenario still reaches no verdict — the check is killed at its 60 s budget while bringing the managed nodes up and driving Run Command

> _Note: this issue was identified against the code base at commit `1956257470a66da01b2189e9d021582a520c6ef2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceInformation

## Description
Cause 1 of 1: the transit-gateway cross-VPC data-plane scenario never produces an observable answer — the check is killed at its replay budget (`Check timed out after 60.0s`) before a single forwarding, blackhole or route-restore leg is evaluated. It builds two VPCs attached to one transit gateway, runs a server and a client instance from the AL2023 public-parameter AMI with the AmazonSSMManagedInstanceCore profile, then polls SSM for the nodes and drives the TCP legs from inside the guests over Run Command; the whole budget is consumed in those bring-up/poll loops.

AWS: ec2:RunInstances into two VPCs (10.60.0.0/16 and 10.61.0.0/16) whose route tables each carry a route to the transit gateway produces instances whose SSM agent registers, so ssm:DescribeInstanceInformation lists each InstanceId with PingStatus 'Online' (Smithy com.amazonaws.ssm#AmazonSSM: DescribeInstanceInformation -> InstanceInformationList, member InstanceInformation$PingStatus -> PingStatus enum with Online/ConnectionLost/Inactive), and ssm:SendCommand(DocumentName='AWS-RunShellScript') followed by ssm:GetCommandInvocation returns Status 'Success' with the script's bytes in StandardOutputContent (Smithy: GetCommandInvocation$StandardOutputContent @length max 24000, Status -> CommandInvocationStatus). On that basis a client observes that the TGW forwards TCP between the two VPCs (the far guest logs the client's private address out of 10.60.0.0/16), that blackholing or deleting the forward route — or blackholing only the return route — DROPS the packets so the client's SYN is simply unanswered (a socket timeout, never a connection refusal, which is what proves the transit gateway made the decision), and that restoring each route resumes the traffic. Reference: https://docs.aws.amazon.com/vpc/latest/tgw/tgw-route-tables.html (the SYN-drop-vs-RST distinction is recorded behavior only).
Emulator: no leg of that is ever answered. The replay reports `[mismatch] ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them -> Check timed out after 60.0s`; the run is spent in the loops that wait for DescribeInstanceInformation to report PingStatus 'Online' for the server and the client and for the in-guest listener/client output that SendCommand + GetCommandInvocation carry. Neither the forwarding leg, nor the blackholed/deleted forward route, nor the blackholed return route, nor the restore legs are evaluated, so the emulator serves no status, no stdout and no reachability verdict for transit-gateway route-table forwarding at all.
Why: a client that provisions a transit gateway and expects cross-VPC reachability, or relies on a blackhole route to stop traffic, gets no observable answer from the emulator — its managed nodes never come Online and its in-guest probes never return output, so every reachability decision hangs instead of resolving, and a test suite built on this scenario can neither pass nor fail.
Fix: the EC2 instance / SSM-agent registration state that makes a launched instance reach PingStatus 'Online' and the Run Command execution path that actually runs AWS-RunShellScript in the guest and returns its stdout, plus the VPC data-plane forwarding decision that consults transit-gateway route tables (treating a blackhole or absent route as a silent drop).
Traces: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them.

Related but not covering: open issues 20261219T224535Z-ec2-ssm-the-transit-gateway-forwarding-and-blackhole.md and 20261219T230144Z-ec2-ssm-2-causes-the-transit-gateway-cross.md describe this same scenario, but neither carries this check's current replay key (the replay is killed at a different frame), so this failure is unowned; 20261115T000000Z-ec2-ssm-a-managed-nodes-guest-has-no-network-programs.md covers the guests' missing network programs, not the bring-up/Run Command stall seen here.

## Evidence
Failing check ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them, verdict [mismatch]. Replay detail: "Error: Check timed out after 60.0s" — no assertion inside the check was ever reached.

Expected (AWS): the scenario completes inside its budget, with ssm:DescribeInstanceInformation reporting PingStatus 'Online' for both nodes and ssm:GetCommandInvocation returning Status 'Success' with the guest script's stdout, and then each leg deciding: TCP to 10.61.1.10:8080 connects across the transit gateway and the server logs a client address inside 10.60.0.0/16; with the forward route blackholed, deleted, or the return route blackholed, the client's connection attempt ends as an unanswered SYN (timeout) and not a refusal; restoring each route makes it connect again. Both guests stay healthy throughout and teardown removes everything the check created.

Actual (emulator): the check is killed at 60 s while still in `_poll(lambda: _agent_view(ssm, iid), lambda i: i is not None and i.get('PingStatus') == 'Online', ...)` over DescribeInstanceInformation and in the SendCommand/GetCommandInvocation phases that carry the in-guest listener and client. No forwarding, blackhole or restore verdict is produced. VPC/subnet/instance ids, the generated name prefix and the nonce are per-run values; the requirement is that nodes reach Online and Run Command returns guest stdout quickly enough for the scenario to decide, and that TGW route-table state (route present / blackholed / deleted, on each direction) governs whether the packet is forwarded or silently dropped.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Run check ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them. It creates two VPCs (10.60.0.0/16 with subnet 10.60.1.0/24 and 10.61.0.0/16 with subnet 10.61.1.0/24) in one AZ, a security group on the server admitting only tcp/8080 from 10.60.0.0/16, an instance role with arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore, a transit gateway with a VPC attachment per VPC and a route per VPC route table targeting the TGW, and t3.micro server/client instances from the /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 parameter.
3. Observe that the check never leaves the ssm:DescribeInstanceInformation 'Online' poll and the ssm:SendCommand(AWS-RunShellScript) + ssm:GetCommandInvocation phases, and is killed at the 60 s budget.
4. Compare with AWS, where both nodes report PingStatus 'Online', the in-guest client connects to the server across the transit gateway, each blackholed/deleted route leg leaves the SYN unanswered (timeout, not a refusal), and restoring the route resumes traffic.
5. Re-replay check ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them.
