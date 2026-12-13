Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful
Issue-Key: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful|_endpoint_state#5|Timeout|return "gone"
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: b4f8cec595ad59c16e5d1b279f7ee175d2c3c528

# ec2__ssm: the stateless-NACL vs stateful-SG data-plane scenario never completes — no packet path or guest HTTP client exists, so the check exhausts its whole budget (1 cause)

> _Note: this issue was identified against the code base at commit `b4f8cec595ad59c16e5d1b279f7ee175d2c3c528`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkAclEntry

## Description
Cause 1 of 1: a scenario that builds a VPC, two subnets, a security group and a custom network ACL and then measures reachability FROM INSIDE a managed node never produces an answer — the emulator exposes no VPC packet path and the guest has no HTTP client to exercise it with, so the replay burns its entire 60 s budget and returns nothing instead of a measurement.

Failing check ids for this cause: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful

AWS: a network ACL is STATELESS and a security group is STATEFUL. With inbound tcp/8080 allowed on the server's security group, a NACL EGRESS deny entry on the return path drops the response and the client's connection dies as a TIMEOUT (curl exit 28, a silent drop), not a refusal (curl exit 7); the same leg narrowed only on the security group's EGRESS still succeeds, because the SG tracks the connection and lets the reply back regardless of its egress rules. NACL entries are evaluated in RuleNumber order, lowest first, and the first match wins. Smithy: CreateNetworkAclEntry takes required NetworkAclId, RuleNumber (integer), Protocol, RuleAction (enum allow|deny) and Egress (boolean), with optional CidrBlock and PortRange — the model carries the entry's shape but says nothing about packet behaviour, so the data-plane requirement is AWS's documented VPC behaviour (https://docs.aws.amazon.com/vpc/latest/userguide/vpc-network-acls.html, https://docs.aws.amazon.com/vpc/latest/userguide/vpc-security-groups.html) plus recorded behavior only: every blocked leg of the recording reports curl exit 28, i.e. the packets are dropped, and every permitted leg returns the server's body.

Emulator: the check does not reach any single assertion — the replay reports only `Check timed out after 60.0s`. Nothing in the fixture settles: the emulator models no packet path between two interfaces, so no NACL-entry or security-group admission decision can be asked of it, and the managed node's guest has no program that can serve or dial a TCP port (the same capability gap described for the MTU, transit-gateway and VPC-peering scenarios in the open issue 20261115T000000Z-ec2-ssm-a-managed-nodes-guest-has-no-network-programs.md — that issue does NOT carry this check's replay key, so this check is still unowned, and it adds the NACL stateless-vs-SG-stateful decision to the capability that issue asks for).

Why: a client that uses a managed node as its observation point into the VPC — the standard way to verify that a NACL deny is stateless while a security group is stateful — gets no answer at all. Worse, a wrong answer would at least be visible; an exhausted budget means a user cannot distinguish "the rule did not take effect" from "the emulator cannot evaluate rules", and any infrastructure test that asserts a deny actually blocks traffic, or that a narrowed SG egress does not, will hang rather than fail.

Fix: the VPC data-plane model (an admission decision between two ENIs that evaluates security-group rules statefully and network-ACL entries statelessly in RuleNumber order, both directions independently) and the guest programs that read it, supplied to the guest shell session as programs the instance's environment installs rather than as per-check synthesised output: a bounded TCP/HTTP listener and a client whose exit status distinguishes a DROP (timeout) from a REFUSAL. A path the model says drops a packet must look to the guest like a drop. It also needs to settle inside the harness budget rather than block.

Traces: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful (reported as `mismatch`, detail `Check timed out after 60.0s`).

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout.

Check: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful
Verdict: mismatch
Detail (whole of it): `Error: Check timed out after 60.0s`

Expected (AWS / the recording): after CreateNetworkAcl + CreateNetworkAclEntry(Egress=true, RuleAction="deny", Protocol="6", PortRange covering the ephemeral return range, RuleNumber chosen below the allow entry) is associated with the client subnet, an in-guest HTTP GET from the client instance to the server's private address on tcp/8080 fails as a DROP — the client reports a timeout (curl exit 28), never a refusal (exit 7) — and the server's inbound allow is irrelevant to the return path because the ACL is stateless. After the deny entry is removed and instead the server's SECURITY GROUP egress is narrowed, the same GET still returns the server's body, because the security group is stateful and admits the reply to an established inbound connection. NACL entries are matched in RuleNumber order.

Actual (emulator): no leg of the scenario is ever observed. The check produces no assertion failure and no response at all; the harness kills it at its 60 s budget. No packet-path decision is served and the guest has no listener/client program to produce one.

Note: the sibling checks ec2__ssm.mtu-*, ec2__ssm.dtgw-* and ec2__ssm.sep-network-truth-* fail in the same capability and are already filed under 20261115T000000Z-ec2-ssm-a-managed-nodes-guest-has-no-network-programs.md; that issue's Issue-Trace-Ids / Issue-Key lines do not include this check, so this check is not covered by it.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Replay simparity-behavioral-aws-v1 and re-run check id `ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful`.
3. Or directly:
   a. CreateVpc 10.71.0.0/16; CreateSubnet 10.71.10.0/24 (client) and 10.71.11.0/24 (server) in two AZs.
   b. Create an IAM role/instance profile carrying arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore; RunInstances one t3.micro in each subnet with that profile and an Amazon Linux 2023 AMI resolved from /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64.
   c. Poll ssm DescribeInstanceInformation until both report PingStatus Online.
   d. SendCommand AWS-RunShellScript on the server to start a listener on tcp/8080; allow tcp/8080 inbound from the client CIDR on the server's security group.
   e. SendCommand AWS-RunShellScript on the client: `curl --max-time 5 -s -o /dev/null -w '%{http_code}' http://10.71.11.10:8080/`.
      Expected: HTTP 200 from the guest.
   f. CreateNetworkAcl in the VPC, CreateNetworkAclEntry(Egress=true, RuleNumber=100, Protocol="6", RuleAction="deny", CidrBlock=10.71.11.0/24, PortRange 8080-8080) and a lower-priority allow entry; ReplaceNetworkAclAssociation onto the client subnet. Re-run the curl.
      Expected: curl exits 28 (timeout — the packet is dropped), not 7.
   g. Remove the deny entry; instead narrow the server security group's EGRESS to nothing and re-run the curl.
      Expected: HTTP 200 still — the security group is stateful.
   Actual: none of steps (e)-(g) ever return; the scenario does not complete within the replay budget.
