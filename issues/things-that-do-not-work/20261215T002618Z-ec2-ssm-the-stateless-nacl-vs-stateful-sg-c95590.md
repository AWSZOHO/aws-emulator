Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful
Issue-Key: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful|<lambda>#5|Timeout|lambda: ec2.delete_security_group(GroupId=s)))
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 05df7b7f0952ee1617085728994252028403443a

# ec2__ssm: the stateless-NACL vs stateful-SG data-plane scenario never reaches a verdict — the NACL/SG admission decision is never served and the check is killed at its budget

> _Note: this issue was identified against the code base at commit `05df7b7f0952ee1617085728994252028403443a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkAclEntry

## Description
Cause 1 of 1: the scenario that proves a network ACL is STATELESS while a security group is STATEFUL — build a VPC with a client subnet and a server subnet in two AZs, allow tcp/8080 inbound on the server's group, associate a custom allow-all network ACL on each subnet, then measure reachability from inside a managed node — produces no answer at all. The replay's entire detail is `Check timed out after 60.0s`: not one leg of the scenario is ever observed.

Failing check ids for this cause: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful

NOTE ON EXISTING ISSUES: two open issues describe this same scenario — 20261213T090604Z-ec2-ssm-the-stateless-nacl-vs-stateful-sg.md and 20261213T125056Z-ec2-ssm-the-stateless-nacl-vs-stateful-sg-b312d6.md — and 20261115T000000Z-ec2-ssm-a-managed-nodes-guest-has-no-network-programs.md covers the sibling MTU / transit-gateway / VPC-peering capability gap. This replay did NOT mark the check as OWNED by any of them (none carries this run's replay key for it), so the failure is filed here and those issues are named rather than silently assumed to cover it.

AWS: Smithy (com.amazonaws.ec2#AmazonEC2): CreateNetworkAclEntry takes NetworkAclId, RuleNumber (integer), Protocol (string), RuleAction (enum allow|deny) and Egress (boolean) as required members, with optional CidrBlock/Ipv6CidrBlock/IcmpTypeCode/PortRange, and returns an empty body (output shape Unit, no modeled errors); ReplaceNetworkAclAssociation returns the NewAssociationId. The model describes the entry's shape only and says nothing about packet handling, so the data-plane requirement is AWS's documented VPC behaviour (vpc-network-acls / vpc-security-groups) plus recorded behavior only: with the server group allowing tcp/8080 from the VPC CIDR, (1) an in-guest HTTP GET from the client node to the server's private address on tcp/8080 returns HTTP 200 and the server's body, and the server's access log gains a hit; (2) after a NACL EGRESS deny entry covering the client CIDR and the guest's own ephemeral source-port range is added to the server subnet's ACL at a rule number BELOW the allow, the same GET dies as a silent DROP — the guest client reports the timeout class (curl exit 28), never a refusal (exit 7) — and the server logs no new hit, because the ACL is stateless and the inbound allow does not cover the return path; (3) deleting that entry restores HTTP 200; (4) an ingress deny at rule 90 above the allow at 100 blocks, and an identical allow added at rule 80 wins, because entries are first-match-wins by RuleNumber ascending; (5) narrowing only the security group's egress still returns the body, because a security group is stateful. The CIDRs, rule numbers, port 8080, instance ids and the body nonce are this recording's values filling that template; the requirements are the drop-vs-refuse distinction, the RuleNumber ordering and the stateless/stateful asymmetry.

Emulator: no assertion in the check is ever reached. The only thing the replay carries is `Check timed out after 60.0s` — the scenario neither settles nor fails: the emulator serves no admission decision between two ENIs for network-ACL entries or security-group rules, and the managed node's guest has no program that can serve or dial a TCP port, so every reachability poll in the check (each of which re-drives SendCommand AWS-RunShellScript and waits for a terminal invocation) spins until the harness kills the run.

Why: a client that uses a managed node as its observation point into the VPC — the standard way to verify that a NACL deny really blocks traffic statelessly while a narrowed security-group egress does not — gets no answer at all rather than a wrong one. An exhausted budget is worse than a wrong verdict: the user cannot tell "the rule has not converged" from "the emulator cannot evaluate rules", and any infrastructure test asserting a deny blocks, or that rule order beats specificity, hangs instead of failing.

Fix: the EC2 VPC data-plane model — an ENI-to-ENI admission decision that evaluates security-group rules statefully and network-ACL entries statelessly per direction in ascending RuleNumber order, first match wins — fed by the CreateNetworkAclEntry / DeleteNetworkAclEntry / ReplaceNetworkAclAssociation / AuthorizeSecurityGroup{Ingress,Egress} handlers and their state, plus the guest-side programs that read it (a bounded TCP/HTTP listener and a client whose exit status distinguishes a DROP from a REFUSAL) in the instance guest environment. Every step must settle inside the harness budget instead of blocking.

Traces: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful (verdict `mismatch`, detail `Check timed out after 60.0s`).

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout.

Check: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful
Verdict: mismatch
Detail (the whole of it): `Error: Check timed out after 60.0s`

Expected (AWS / the recording): L1 — in-guest GET from the client node to the server's private address on tcp/8080 returns the server's body with HTTP 200 and the server's access-log hit count increases. L2 — after CreateNetworkAclEntry(NetworkAclId=<server subnet ACL>, RuleNumber=50, Protocol="6", RuleAction="deny", Egress=true, CidrBlock=<client CIDR>, PortRange=<the ephemeral range read out of the guest>), the same GET fails with the guest client's TIMEOUT status (curl exit 28), an empty body, and NO new access-log hit. L3 — DeleteNetworkAclEntry(RuleNumber=50, Egress=true) restores the 200 and the log hit. L4a — an ingress deny at RuleNumber 90 above the allow at 100 blocks the request with the same timeout class. L4b — an identical allow at RuleNumber 80 beats the still-present deny at 90 and the 200 returns. Finally, narrowing only the server group's egress leaves the GET succeeding, because the security group is stateful. Those rule numbers, CIDRs and the port are the recording's values filling the template; the requirement is drop-not-refuse, RuleNumber ordering, and stateless-vs-stateful.

Actual (emulator): none of those legs is ever observed. No HTTP status, no error code and no refusal is produced at all — the harness kills the check at its 60 s budget with no packet-path decision served and no guest-side listener or client able to produce one.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Replay simparity-behavioral-aws-v1 and re-run check id `ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful`.
3. Or directly:
   a. CreateVpc 10.71.0.0/16; CreateSubnet for a client CIDR and a server CIDR in two different AZs (plus one for interface endpoints).
   b. CreateSecurityGroup for client and server; AuthorizeSecurityGroupIngress tcp/8080 from the VPC CIDR on the server's group.
   c. CreateNetworkAcl in the VPC with allow-all entries at RuleNumber 100 in both directions; ReplaceNetworkAclAssociation to put it on each subnet in place of the default.
   d. Create an IAM role/instance profile carrying arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore; RunInstances one t3.micro per subnet with that profile and an AL2023 AMI; poll ssm DescribeInstanceInformation until both report PingStatus Online.
   e. SendCommand AWS-RunShellScript on the server to start an HTTP listener on tcp/8080 serving a known body; SendCommand on the client to GET http://<server private ip>:8080/. Expected: HTTP 200 with that body.
   f. CreateNetworkAclEntry on the server subnet's ACL with Egress=true, Protocol="6", RuleAction="deny", RuleNumber=50, CidrBlock=<client CIDR>, PortRange=<the guest's /proc/sys/net/ipv4/ip_local_port_range>; re-run the GET. Expected: the client TIMES OUT (drop, exit 28), is not refused (exit 7), and the server logs no new request.
   g. DeleteNetworkAclEntry(RuleNumber=50, Egress=true); re-run the GET. Expected: HTTP 200 again.
   h. CreateNetworkAclEntry ingress deny at RuleNumber 90, then an identical allow at RuleNumber 80; re-run the GET after each. Expected: blocked at 90, allowed once 80 exists.
   i. Remove the ACL entries and instead narrow the server group's egress; re-run the GET. Expected: still HTTP 200 (stateful security group).
   Actual: steps (e)-(i) never return a verdict; the scenario is killed at the replay budget.
