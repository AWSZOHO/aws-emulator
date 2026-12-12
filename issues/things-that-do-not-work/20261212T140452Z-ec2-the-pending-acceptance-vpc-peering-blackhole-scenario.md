Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted|_poll#6|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 66af6aa07df56511ed59e1dad96c33d71897a950

# ec2: the pending-acceptance VPC peering blackhole scenario reaches no verdict — a launched SSM-capable guest never becomes an Online managed node, so the route-State/blackhole observation is never made

> _Note: this issue was identified against the code base at commit `66af6aa07df56511ed59e1dad96c33d71897a950`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Cause 1 of 1: a guest launched from an SSM-capable AMI with an instance profile carrying AmazonSSMManagedInstanceCore and an internet-gateway default route never registers as a Systems Manager managed node, so the fixture's pre-leg barrier never clears and the whole VPC-peering route-State scenario is killed at the suite's 60 s budget with no assertion graded. Failing check: ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted.

NOTE ON RELATED OPEN ISSUES: open issue 20261207T230701Z-ec2-the-pending-acceptance-vpc-peering-blackhole-check.md describes this same symptom and lists this very check in its Issue-Trace-Ids, but the replay did NOT mark this check as OWNED by it (its recorded replay key names a different frame, `<lambda>#6` inside the ssm.send_command retry wrapper, while the check now dies at the suite budget), so this key is not carried by it. Open issues 20261115T003554Z-ec2-guests-observe-nothing-in-guest-commands-exit.md, 20261115T122414Z-ec2-in-guest-commands-return-no-output-so-vpc-routing-is-unobservable.md and 20261111T133150Z-ec2-4-net-new-causes-resources-leak-across.md record the same never-Online / no-in-guest-output family for neighbouring checks, and 20261212T075923Z-ec2-2-net-new-causes-an-accepted-spot.md carries the sibling check ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides for the identical barrier. None of them covers this check's replay key.

AWS:      the registration half is recorded behavior only — ssm:DescribeInstanceInformation reports a booted, SSM-capable instance with PingStatus 'Online' within minutes, after which ssm:SendCommand with document AWS-RunShellScript executes in the guest and the invocation ends 'Success' carrying the command's stdout. The behavior the check then grades is modelled EC2 state: Smithy (services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json) declares Route$State targeting RouteState, enum values [active, blackhole, filtered], documented "The state of the route. The blackhole state indicates that the route's target isn't available", and Route$VpcPeeringConnectionId as the peering target; VpcPeeringConnectionStateReasonCode enumerates [initiating-request, pending-acceptance, active, deleted, rejected, failed, expired, provisioning, deleting]. Recorded behavior: CreateRoute against a peering connection still in pending-acceptance is ACCEPTED and the route is reported with State 'blackhole', and it DROPS TCP in both directions (an in-guest curl exits 28, operation timeout — not 7, failed to connect); AcceptVpcPeeringConnection moves the peering to 'active' and the same, unrewritten routes report State 'active' and then carry traffic between the two VPCs' private addresses; DeleteVpcPeeringConnection returns both routes to State 'blackhole' and traffic stops again.

Emulator: the check produces no verdict at all — `Error: Check timed out after 60.0s`. Nothing about blackhole-vs-active routing is observed, so the emulator's answer there is unknown rather than correct. Everything that precedes the first graded leg is a bounded poll on emulator-served state, in order: ssm:DescribeInstanceInformation polled until PingStatus == 'Online' for side a and side b (timeout 600 s, interval 2 s, described as "the SSM agent on side <k> (<instance-id>) coming Online over its own internet gateway <igw-id>"), then a 420 s poll that each guest answers its own nonce on http://127.0.0.1:8080/ via AWS-RunShellScript. The steps before the barrier do succeed: ssm:GetParameter for /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64, both VPCs, subnets, internet gateways, security groups, the instance role/profile and both RunInstances with pinned private addresses. Hypothesis: the launched guests never reach managed-node registration and/or in-guest command execution returns no stdout, so the barrier can never clear inside any budget.

Why:      a client cannot validate VPC peering against this emulator at all. The control-plane Route$State it reads may look right while packets are not actually gated by it, and the standard way to confirm reachability — running a command in the guest through Systems Manager — returns nothing, so a peering or route-table misconfiguration is indistinguishable from a working one. Any client that polls DescribeInstanceInformation for PingStatus 'Online' before doing work (the documented prerequisite for SendCommand) waits forever.

Fix:      the EC2 data plane's instance boot path and its SSM managed-node registration — the agent's reachability to the ssm/ssmmessages/ec2messages endpoints and the instance-information state DescribeInstanceInformation reads — plus the in-guest command execution SendCommand drives, under services/service-com-amazonaws-ec2-amazonec2 (guest/data-plane support and its SSM Run Command integration); and, once the barrier clears, the route-table state behind create_route/describe_route_tables that must mark a route whose target is a pending-acceptance or deleted peering connection 'blackhole', flip it to 'active' on acceptance without rewriting the route, and drop or forward its packets accordingly.

Traces:   ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted. The instance, VPC, igw and peering ids and the generated nonces/names in the recording are per-run values; the PingStatus 'Online' registration, the blackhole/active/blackhole Route$State sequence and the drop-vs-carry outcomes are the requirement.

## Evidence
From the replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (1869/2297 passed, 81.4%; bootstrap_signal false — EC2 and SSM both answered).

Check ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted, verdict mismatch, listed under service heading `ec2`:
  Actual: "Error: Check timed out after 60.0s" — the check is killed with no response and no assertion recorded. The last waits it is killed inside are the two ssm:DescribeInstanceInformation PingStatus 'Online' polls (one per side) and then the 127.0.0.1:8080 own-nonce poll driven through ssm:SendCommand / AWS-RunShellScript.
  Expected once the barrier passes: CreateRoute(RouteTableId=<side rtb>, DestinationCidrBlock=<peer VPC CIDR>, VpcPeeringConnectionId=<pcx>) against a peering still in pending-acceptance is accepted, and DescribeRouteTables reports that route with State 'blackhole' on BOTH sides; an in-guest curl to the peer's private address on TCP 8080 exits 28 (operation timeout) in both directions while each host still answers its own listener on 127.0.0.1:8080; AcceptVpcPeeringConnection(VpcPeeringConnectionId=<pcx>) moves the peering to 'active' and the same two routes report State 'active' with nothing rewritten, after which each side retrieves the peer's nonce over the peering; DeleteVpcPeeringConnection returns both routes to State 'blackhole' and the curl exits 28 again.

Model grounding: Smithy RouteState = [active, blackhole, filtered]; Route$State documented as "The state of the route. The blackhole state indicates that the route's target isn't available"; VpcPeeringConnectionStateReasonCode includes pending-acceptance, active and deleted.

Contrast: the sibling check ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic DOES reach its assertions in this same replay, so the peering control plane answers; it is the guest/managed-node barrier that never clears for this check.

## Steps to Reproduce
Replay the behavioral suite and re-run ec2.dpeer-route-is-blackhole-until-the-peering-is-accepted. Individually:
1. Build two VPCs (10.63.0.0/16 and 10.64.0.0/16), each with a /24 subnet in one availability zone (10.63.1.0/24 and 10.64.1.0/24), an internet gateway with a default route, and a security group admitting TCP 8080 from the peer VPC CIDR; create an instance profile/role carrying arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore.
2. Resolve the AMI with ssm:GetParameter(Name="/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64") and RunInstances one t3.micro per side with that instance profile, pinning PrivateIpAddress 10.63.1.10 and 10.64.1.10.
3. Poll ssm:DescribeInstanceInformation until both instances report PingStatus "Online" — the emulator stalls here and never reports Online — then ssm:SendCommand(DocumentName="AWS-RunShellScript") to start a listener on 8080 on each host and confirm each answers its own nonce on http://127.0.0.1:8080/.
4. CreateVpcPeeringConnection(VpcId=<a>, PeerVpcId=<b>) and do NOT accept it; wait for pending-acceptance, then CreateRoute on both route tables targeting the peering. DescribeRouteTables must report State "blackhole" for both routes and an in-guest curl to the peer address must exit 28.
5. AcceptVpcPeeringConnection: the peering reaches "active" and both routes report State "active" (unrewritten) and carry the peer's nonce in both directions.
6. DeleteVpcPeeringConnection: both routes return to State "blackhole" and the curl exits 28 again.
