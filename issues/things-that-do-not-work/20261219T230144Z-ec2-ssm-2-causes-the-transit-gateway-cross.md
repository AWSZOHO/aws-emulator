Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful
Issue-Key: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them|_wait_terminated#5|Timeout|time.sleep(2)
Issue-Key: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful|_drop_role#5|Timeout|return
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: c15b3d7d9ed07fd87926cc4270ee2b483666ffee

# ec2__ssm: 2 causes — the transit-gateway cross-VPC forwarding scenario and the stateless-NACL vs stateful-SG scenario both reach no verdict, the checks are killed at their 60 s budget while polling for a managed node to come Online and for in-guest Run Command output

> _Note: this issue was identified against the code base at commit `c15b3d7d9ed07fd87926cc4270ee2b483666ffee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeInstanceInformation

## Description
Two ec2__ssm data-plane checks are killed at their replay budget (`Check timed out after 60.0s`) without ever reaching a single assertion about the behaviour they exist to prove. Both drive the EC2 VPC data plane from inside a managed node: they create the VPC/subnet/route-table/security-group/NACL fixture, run instances, then poll SSM for the node and shell out through Run Command to make and observe TCP connections. Neither reaches the leg that decides anything, so the emulator serves no verdict at all for transit-gateway route-table forwarding or for the stateless-NACL/stateful-SG distinction.

Cause 1 of 2: the transit-gateway cross-VPC forwarding scenario never progresses past node bring-up / in-guest execution.
AWS: `ec2.RunInstances` into two VPCs attached to a transit gateway, with a route per VPC route table targeting the TGW, produces two instances whose SSM agent registers; `ssm.DescribeInstanceInformation` then lists each `InstanceId` with `PingStatus` "Online" (Smithy: DescribeInstanceInformation -> InstanceInformationList, member PingStatus), and `ssm.SendCommand` with `DocumentName=AWS-RunShellScript` followed by `ssm.GetCommandInvocation` returns `Status` "Success" with the script's bytes in `StandardOutputContent` (Smithy: GetCommandInvocation.StandardOutputContent @length max 24000, Status -> CommandInvocationStatus). On that basis a client can observe that the TGW forwards TCP between the two VPCs, that blackholing or deleting the forward route (or blackholing only the return route) silently DROPS the packets (an unanswered SYN, not an RST), and that restoring each route resumes the traffic.
Emulator: the check never gets a verdict out of the emulator — it is killed at the 60 s budget while still in the polling loops that wait for `DescribeInstanceInformation` to report `PingStatus == "Online"` for the server and the client and for the in-guest listener/client legs that `SendCommand`+`GetCommandInvocation` carry. No forwarding, blackhole or route-restore leg is ever evaluated. Note that fixed issue 20261213T192619Z-ec2-ssm-the-transit-gateway-forwarding-scenario-reaches.md claimed this scenario; it still reaches no verdict (the failure is a budget exhaustion, not a refusal, so this is reported as the standing defect rather than as a refusal regression).
Why: a client that provisions a transit gateway and expects cross-VPC reachability, or that relies on a blackhole route to stop traffic, gets no observable answer: its managed nodes never come Online and its Run Command probes never return output, so every reachability decision it would make from the emulator hangs instead of resolving.
Fix: the EC2 instance/SSM-agent registration state that makes a node Online, and the Run Command execution path that runs a shell script in the guest and returns its stdout, plus the VPC data-plane forwarding decision that consults transit-gateway route tables (including blackhole and deleted routes).
Traces: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them

Cause 2 of 2: the stateless-NACL vs stateful-SG scenario never progresses past node bring-up / in-guest execution.
AWS: with a VPC whose main route table carries only the local route and two instances in different subnets, `ssm.SendCommand`/`GetCommandInvocation` let a client run `curl` in the guest and read its exit status. AWS then shows that a network ACL is stateless — an egress DENY entry on the return path drops an otherwise-allowed inbound tcp/8080 connection (curl exit 28, operation timeout, i.e. a dropped packet, not exit 7, failed to connect) — while a security group is stateful, so narrowing its egress still lets the reply through, and that NACL entries are matched in rule-number order. Reference: https://docs.aws.amazon.com/vpc/latest/userguide/vpc-network-acls.html and .../vpc-security-groups.html (recorded behavior only for the curl exit-code mapping).
Emulator: the check is killed at the 60 s budget with no admission decision served — it never leaves the fixture build / poll phase (usable zones, VPC available, instances, SSM agent Online, in-guest curl via Run Command), so neither the stateless-NACL drop nor the stateful-SG pass-through is ever observed, and the rule-number ordering is never exercised.
Why: a client cannot distinguish NACL from security-group semantics against the emulator at all; code whose correctness depends on a NACL egress deny blocking a reply, or on a security group not needing an explicit egress rule for a reply, gets no answer and simply stalls.
Fix: the same managed-node/Run Command execution path, plus the VPC packet-admission decision that must evaluate network ACL entries statelessly in rule-number order and security-group rules statefully.
Traces: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful

Neighbouring open issues look similar but do not carry either check's replay key, so neither covers these: 20261213T090604Z-ec2-ssm-the-stateless-nacl-vs-stateful-sg.md, 20261213T125056Z-ec2-ssm-the-stateless-nacl-vs-stateful-sg-b312d6.md, 20261215T002618Z-ec2-ssm-the-stateless-nacl-vs-stateful-sg-c95590.md, 20261215T170505Z-ec2-ssm-the-stateless-nacl-vs-stateful-sg-cabc87.md, 20261219T195849Z-ec2-ssm-ec2-guest-data-plane-and-inventory.md and 20261115T000000Z-ec2-ssm-a-managed-nodes-guest-has-no-network-programs.md.

## Evidence
Expected: each check completes inside its budget, having asserted its data-plane verdicts — for the TGW check, that TCP is forwarded between the two VPCs (the far guest logs the client's private address in 10.60.0.0/16), that a blackholed or deleted forward route and a blackholed return route each leave the client's SYN unanswered (kind == "timeout", never a refusal), and that restoring each route resumes traffic; for the NACL check, that a NACL egress deny on the return path drops an allowed inbound tcp/8080 connection (curl exit 28) while a narrowed SG egress still passes it, with NACL entries matched by rule number. Along the way `ssm.DescribeInstanceInformation` reports PingStatus "Online" for every node and `ssm.GetCommandInvocation` returns Status "Success" with the script's stdout in StandardOutputContent.

Actual (replay output):
  [mismatch] ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them -> "Check timed out after 60.0s"
  [mismatch] ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful -> "Check timed out after 60.0s"
In both cases the run is consumed by the poll loops shown in the check source: `_poll(lambda: _agent_view(ssm, iid), lambda i: i is not None and i.get("PingStatus") == "Online", ...)` over paginated DescribeInstanceInformation, and `_run_phase` / `_server_view`, which SendCommand AWS-RunShellScript and then poll GetCommandInvocation for the guest's output. No forwarding, blackhole, NACL or SG leg is ever evaluated, so no status, error code or message is produced for them.

## Steps to Reproduce
1. Boot the emulator and replay the behavioral suite.
2. Run check ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them: it creates two VPCs (10.60.0.0/16, 10.61.0.0/16) with one subnet each, a transit gateway with an attachment per VPC and a route per VPC route table targeting the TGW, runs a t3.micro server and client from the AL2023 public-parameter AMI with the AmazonSSMManagedInstanceCore instance profile, then polls ssm.DescribeInstanceInformation for PingStatus "Online" and drives the TCP legs with ssm.SendCommand (AWS-RunShellScript) + ssm.GetCommandInvocation. Observe that the check is killed at 60 s inside those poll loops.
3. Run check ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful: it creates a 10.71.0.0/16 VPC with a client and a server subnet, instances in each, an inbound tcp/8080 security-group rule, and NACL entries, then uses the same Online poll and in-guest curl over Run Command to test the return path. Observe the same 60 s budget exhaustion with no admission decision.
4. Compare with AWS, where both scenarios complete and each leg yields the documented drop/pass verdict.
