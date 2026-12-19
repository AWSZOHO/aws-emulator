Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful ec2__ssm.vscan-inventory-omits-a-host-whose-profile-role-lacks-the-ssm-core-policy-until-it-is-attached
Issue-Key: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them|_wait_terminated#5|Timeout|return
Issue-Key: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful|_wait_terminated#5|Timeout|for r in _call_with_retry(
Issue-Key: ec2__ssm.vscan-inventory-omits-a-host-whose-profile-role-lacks-the-ssm-core-policy-until-it-is-attached|_info#21|Timeout|return rows[0] if rows else None
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: a95d0c8548c840074eaa33bd4bd161e7c0849e29

# ec2__ssm: EC2 guest data-plane and inventory scenarios never reach a verdict — the checks are killed at the 60 s budget while still building or waiting on the guest

> _Note: this issue was identified against the code base at commit `a95d0c8548c840074eaa33bd4bd161e7c0849e29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Two causes, both showing as the same symptom: a scenario that builds EC2 instances and then drives them through SSM never produces any verdict — the harness kills it at its 60 s budget with no assertion having been evaluated, so neither the accept nor the refuse side of the behavior is observable.

Cause 1 of 2: cross-VPC and intra-VPC packet-forwarding scenarios never reach their legs.
AWS: recorded behavior only (the checks cite https://docs.aws.amazon.com/vpc/latest/tgw/tgw-route-tables.html and https://docs.aws.amazon.com/vpc/latest/userguide/vpc-network-acls.html). On AWS the fixture — two VPCs attached to a transit gateway, or one VPC with a client and a server subnet — comes up, the guests register with SSM, and Run Command drives a TCP probe whose outcome distinguishes a DROPPED packet (unanswered SYN: socket timeout / curl exit 28) from a REFUSED one (RST: ConnectionRefusedError / curl exit 7). Blackholing or deleting a transit-gateway route, or denying the return path in a NACL, must turn a connected leg into a timeout; restoring the route resumes it; and a narrowed security-group egress must still let an established connection's return traffic through because security groups are stateful while NACLs are not.
Emulator: both checks are killed at the 60 s budget inside _build/_legs — the fixture (VPCs, subnets, route tables, transit gateway + attachments + associations, security groups, instances, and the guests reporting to SSM) never becomes ready in time, so not one leg's packet verdict is ever read. The result is 'Check timed out after 60.0s' with no divergence detail at all.
Why: the statefulness of security groups versus the statelessness of NACLs, and transit-gateway route blackholing, are the behaviors these scenarios exist to pin down. A client cannot distinguish 'the emulator forwards packets correctly' from 'the emulator never got far enough to forward one', so a connectivity regression in either path would go unreported.
Fix: whichever step of the EC2 bring-up path (RunInstances to running, the SSM agent reporting the instance Online, transit-gateway attachment/association reaching available) does not settle — the instance lifecycle and the SSM managed-node registration behind it, not the checks' assertions.
Traces: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them, ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful.

Cause 2 of 2: the inventory-after-policy-attachment scenario never reaches a verdict.
AWS: recorded behavior only. A host whose instance profile role lacks AmazonSSMManagedInstanceCore never appears as a managed node and contributes no inventory; attaching the policy makes the same host register and its inventory appear. The check's own budget for a fresh agent to report Online is 600 s.
Emulator: killed at the 60 s budget, so neither the omission before attachment nor the appearance after it is ever observed.
Why: the authorization-driven part of managed-node registration — a host without the core policy must not become managed — is left unverified in both directions.
Fix: the managed-node registration path (instance-profile role evaluation and the Online transition) and/or the time it takes the emulator to settle a freshly launched instance.
Traces: ec2__ssm.vscan-inventory-omits-a-host-whose-profile-role-lacks-the-ssm-core-policy-until-it-is-attached.

## Evidence
All three checks report exactly 'Error: Check timed out after 60.0s' with no response captured.

- dtgw: killed inside run() between _build(ctx, ec2, ssm, iam, st) and _legs(ec2, ssm, st, ctx=ctx); the fixture it builds is two VPCs (10.60.0.0/16, 10.61.0.0/16), their subnets, a transit gateway with both attachments and route-table associations, security groups and two t3.micro instances from the AL2023 SSM public AMI parameter.
- nacls: killed in the same place; fixture is one VPC (10.71.0.0/16) with client/server/endpoint subnets, NACLs and two instances.
- vscan: killed while waiting for the managed node to report Online — the check documents a 600 s deadline (_SSM_ONLINE_DEADLINE_S = 600) because a fresh agent legitimately takes minutes on AWS, and states the suite's per-check budget is raised for it; the emulator run is cut at 60 s.

No assertion in any of the three ever executed, so no expected-vs-actual value pair exists beyond 'a verdict' vs 'no verdict'.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it, then replay simparity-behavioral-aws-v1.
2. Cause 1 — create two VPCs, attach both to a transit gateway, associate and propagate their attachments, launch one t3.micro per VPC from /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 with an instance profile carrying AmazonSSMManagedInstanceCore, and wait for both to be Online in ssm.describe_instance_information before running the TCP probe via SendCommand. The build must settle fast enough for the legs to run.
3. Cause 2 — launch an instance whose instance-profile role does NOT carry AmazonSSMManagedInstanceCore, confirm it never appears as a managed node and contributes no inventory, then iam.attach_role_policy(...AmazonSSMManagedInstanceCore) and confirm the same host registers and its inventory appears.
4. Re-replay every check id in trace_ids; each must reach a verdict (pass or a real divergence) instead of being killed at the budget.
