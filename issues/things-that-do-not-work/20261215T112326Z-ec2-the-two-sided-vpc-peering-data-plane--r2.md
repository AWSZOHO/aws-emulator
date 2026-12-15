Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides|_inv#5|Timeout|return ssm.get_command_invocation(CommandId=command_id, InstanceId=instance_id)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ab451926bfd9e39d98cd660d6e3e6a2e4cfe83e5

# ec2: the two-sided VPC-peering data-plane scenario never settles — the check is killed by the suite deadline before any leg is observed

> _Note: this issue was identified against the code base at commit `ab451926bfd9e39d98cd660d6e3e6a2e4cfe83e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVpcPeeringConnection

## Description
Cause 1 of 1: the fixture for the bidirectional peering check (two VPCs, mutual peer routes, one guest on each side) never reaches the point where traffic can be observed, so neither the 'both routes present' leg nor the 'one route removed' leg is ever exercised.

AWS: recorded behavior only for the data plane; the control-plane steps are modelled (com.amazonaws.ec2 CreateVpcPeeringConnection / AcceptVpcPeeringConnection: a requester-side connection reaches pending-acceptance, and acceptance moves it to active). On AWS the recording shows the whole fixture settling: peering pending-acceptance, then active after AcceptVpcPeeringConnection, mutual CreateRoute entries on both route tables, both guests launched and their SSM agents reaching PingStatus=Online over their own internet gateways, after which TCP to :8080 crosses the peering while BOTH route tables hold the peer route and fails with curl exit 28 (operation timeout, i.e. a DROPPED packet) when one side's route is removed.

Emulator: the check is killed by the suite's deadline — "Error: Check timed out after 60.0s" — before any assertion is reported. The scenario blocks in one of its fixture polls: peering reaching pending-acceptance (180s budget), peering reaching active after acceptance (300s budget), or each side's SSM agent coming Online (600s budget). Hypothesis: one of those states is never reached for a two-VPC, two-guest fixture — sibling peering checks in this service do get answers (they are owned by other issues), so the emulator is not uniformly slow here.

Why: a client cannot build the canonical two-sided peering topology and see it work: the scenario that proves a peering carries traffic only when both route tables hold the peer route hangs instead of answering, so neither the positive nor the negative routing behaviour is observable.

Fix: the peering lifecycle state machine (CreateVpcPeeringConnection/AcceptVpcPeeringConnection status transitions) and the launch/SSM-registration path for a second guest in a second VPC must settle their terminal states, so the fixture completes and the route-driven forwarding legs can be evaluated.

Traces: ec2.dpeer-bidirectional-traffic-needs-the-peer-route-on-both-sides (mismatch; "Check timed out after 60.0s"). No open issue carries this check: 20261207T230701Z-ec2-the-pending-acceptance-vpc-peering-blackhole-check.md owns the blackhole-until-accepted sibling and 20261214T122128Z-ec2-a-launched-guest-has-no-curl-in.md owns the overlapping-CIDR sibling; both of those checks reached an answer, this one does not.

## Evidence
Expected: the fixture settles (peering pending-acceptance -> active after acceptance, peer routes added to both route tables, both guests' SSM agents reporting PingStatus=Online), then TCP to the peer's :8080 succeeds from both sides while both routes are present and fails with curl exit 28 once one side's route is removed.
Actual: no leg is reached; the suite reports "Error: Check timed out after 60.0s" while the check is still inside _build()/_poll() waiting on a fixture state (peering status, or an SSM agent coming Online).

## Steps to Reproduce
1. Create two VPCs (10.61.0.0/16 and 10.62.0.0/16), one subnet and one internet gateway each, and an instance role with AmazonSSMManagedInstanceCore.
2. CreateVpcPeeringConnection between them, poll for pending-acceptance, AcceptVpcPeeringConnection, poll for active.
3. CreateRoute for the peer CIDR on both route tables.
4. RunInstances one t3.micro guest per side from the AL2023 AMI with the instance profile attached, and poll ssm DescribeInstanceInformation for PingStatus=Online on both.
5. The scenario does not reach the traffic legs within the suite's budget.
