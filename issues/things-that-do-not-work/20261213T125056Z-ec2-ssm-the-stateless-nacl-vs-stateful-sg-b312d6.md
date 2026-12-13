Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful
Issue-Key: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful|_wait_terminated#5|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 08dba2bd766d9cb9981649461a8017a9a788085f

# ec2__ssm: the stateless-NACL vs stateful-SG data-plane scenario reaches no verdict — the replay exhausts its whole budget with no packet-path decision (1 cause)

> _Note: this issue was identified against the code base at commit `08dba2bd766d9cb9981649461a8017a9a788085f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNetworkAclEntry

## Description
Cause 1 of 1: a scenario that builds a VPC with a client and a server subnet, a security group allowing inbound tcp/8080, and a custom network ACL, then measures reachability FROM INSIDE a managed node, never produces any answer. The replay reports only `Check timed out after 60.0s` — no leg of the scenario is ever observed.

Failing check ids for this cause: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful

NOTE ON EXISTING ISSUES: the open issue 20261213T090604Z-ec2-ssm-the-stateless-nacl-vs-stateful-sg.md describes this same scenario, and 20261115T000000Z-ec2-ssm-a-managed-nodes-guest-has-no-network-programs.md describes the sibling MTU / transit-gateway / VPC-peering capability gap; the replay did not mark this check as OWNED by either (neither carries this run's replay key for it), so it is filed here and those issues are named rather than duplicated silently.

AWS: a network ACL is STATELESS and a security group is STATEFUL. Smithy (com.amazonaws.ec2#AmazonEC2): CreateNetworkAclEntry requires NetworkAclId, RuleNumber (integer), Protocol (string), RuleAction (enum allow|deny) and Egress (boolean), with optional CidrBlock/Ipv6CidrBlock/IcmpTypeCode/PortRange, and returns an empty body (output shape Unit, no modeled errors). The model carries the entry's shape only and says nothing about packet behaviour, so the data-plane requirement is AWS's documented VPC behaviour (https://docs.aws.amazon.com/vpc/latest/userguide/vpc-network-acls.html, https://docs.aws.amazon.com/vpc/latest/userguide/vpc-security-groups.html) plus recorded behavior only: with inbound tcp/8080 allowed on the server's security group, a NACL EGRESS deny entry on the client subnet's return path makes the in-guest HTTP GET die as a silent DROP (the client's exit status is the timeout class, curl exit 28), never as a refusal (curl exit 7); after that deny is removed and instead only the security group's EGRESS is narrowed, the same GET still returns the server's body, because the security group tracks the established connection. NACL entries are evaluated in RuleNumber order, lowest first, first match wins.

Emulator: the check reaches no assertion at all. The only detail the replay carries is `Check timed out after 60.0s`: the fixture never settles, because the emulator models no packet path between two ENIs (so no network-ACL-entry or security-group admission decision can be asked of it) and the managed node's guest has no program that can serve or dial a TCP port.

Why: a client that uses a managed node as its observation point into the VPC — the standard way to verify that a NACL deny is stateless while a security group is stateful — gets no answer instead of a wrong one. An exhausted budget is worse than a wrong verdict: the user cannot distinguish "the rule did not take effect" from "the emulator cannot evaluate rules", and any infrastructure test asserting that a deny really blocks traffic, or that a narrowed SG egress does not, hangs rather than fails.

Fix: the VPC data-plane model — an admission decision between two ENIs that evaluates security-group rules statefully and network-ACL entries statelessly in RuleNumber order, each direction independently — together with the guest programs that read it (a bounded TCP/HTTP listener and a client whose exit status distinguishes a DROP from a REFUSAL), supplied by the instance's guest environment rather than synthesised per check. The handlers for CreateNetworkAclEntry / ReplaceNetworkAclAssociation / AuthorizeSecurityGroupEgress must feed that model, and every step must settle inside the harness budget instead of blocking.

Traces: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful (verdict `mismatch`, detail `Check timed out after 60.0s`).

## Evidence
Replay of simparity-behavioral-aws-v1 against this checkout.

Check: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful
Verdict: mismatch
Detail (the whole of it): `Error: Check timed out after 60.0s`

Expected (AWS / the recording): with the server's security group allowing tcp/8080 inbound from the VPC CIDR, (1) an in-guest HTTP GET from the client instance to the server's private address on tcp/8080 returns the server's body (HTTP 200); (2) after CreateNetworkAcl + CreateNetworkAclEntry(Egress=true, RuleAction="deny", Protocol="6", a PortRange covering the return path, a RuleNumber below the allow entry) is associated onto the client subnet with ReplaceNetworkAclAssociation, the same GET fails as a DROP — the client reports the timeout class (curl exit 28), never a refusal (exit 7) — because the ACL is stateless and the server's inbound allow does not cover the return path; (3) after the deny entry is removed and instead only the server's security-group EGRESS is narrowed, the GET returns the server's body again, because the security group is stateful. The CIDRs, rule numbers, instance ids and body nonce above are this recording's values filling that template; the requirement is the drop-vs-refuse distinction and the stateless/stateful asymmetry.

Actual (emulator): none of those legs is ever observed. No assertion fails and no response is produced; the harness kills the check at its 60 s budget. No packet-path decision is served, and the guest has no listener/client program able to produce one.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Replay simparity-behavioral-aws-v1 and re-run check id `ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful`.
3. Or directly:
   a. CreateVpc 10.71.0.0/16; CreateSubnet for a client CIDR and a server CIDR in two AZs.
   b. Create an IAM role/instance profile carrying arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore; RunInstances one t3.micro in each subnet with that profile and an Amazon Linux 2023 AMI resolved from /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64.
   c. Poll ssm DescribeInstanceInformation until both nodes report PingStatus Online.
   d. AuthorizeSecurityGroupIngress tcp/8080 from the VPC CIDR on the server's group; SendCommand AWS-RunShellScript on the server to start an HTTP listener on tcp/8080.
   e. SendCommand AWS-RunShellScript on the client: an HTTP GET of the server's private address on tcp/8080. Expected: HTTP 200 from the guest.
   f. CreateNetworkAcl in the VPC; CreateNetworkAclEntry(Egress=true, Protocol="6", RuleAction="deny", a RuleNumber lower than a companion allow entry, the server CIDR and the matching PortRange); ReplaceNetworkAclAssociation onto the client subnet; re-run the GET. Expected: the client times out (drop, exit 28), not refused (exit 7).
   g. Delete the deny entry, narrow the server security group's EGRESS instead, re-run the GET. Expected: HTTP 200 still — the security group is stateful.
   Actual: steps (e)-(g) never return; the scenario does not complete within the replay budget.
