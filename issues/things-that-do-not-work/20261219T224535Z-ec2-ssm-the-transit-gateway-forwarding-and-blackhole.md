Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them
Issue-Key: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them|_wait_terminated#5|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: d1a844f83008eb0e659bedb46db4223a95e0a375

# ec2__ssm: the transit-gateway forwarding and blackhole data-plane scenario reaches no verdict — the check is killed at its 60 s budget

> _Note: this issue was identified against the code base at commit `d1a844f83008eb0e659bedb46db4223a95e0a375`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateTransitGateway

## Description
Cause 1 of 1: the two-VPC transit-gateway data-plane scenario never produces anything to grade.
AWS: recorded behavior only. A transit gateway attached to two VPCs forwards TCP between a client guest in VPC A and a server guest in VPC B (the far host logs the client's private IP); blackholing or deleting the forward route, or blackholing only the return route, stops the traffic as a dropped SYN (connect timeout, not a refusal/RST), while both guests stay healthy in SSM, and restoring each route resumes the traffic.
Emulator: no leg of that is observed — the replayed check ends with "Check timed out after 60.0s" and no graded assertion. The check launches two t3.micro guests from the AL2023 SSM public parameter, waits for them to become SSM-managed and drives the probes with RunShellScript, so the budget is consumed before the first forwarding probe returns. Hypothesis: the guests never reach a state the scenario can probe from (managed instance / in-guest command execution), so the transit-gateway routing behaviour is never reached at all.
Why: every client claim this scenario stands for — that a transit gateway actually carries packets between attached VPCs, and that a blackhole route drops them as a timeout rather than a refusal — is unverifiable on the emulator, and the scenario hangs instead of answering.
Fix: the ec2 guest data plane behind this scenario (instance reaching a state SSM can run commands on, and transit-gateway attachment/route-table forwarding and blackhole handling for guest traffic).
Traces: ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them. Related but not covering it: open issue 20261219T195849Z-ec2-ssm-ec2-guest-data-plane-and-inventory.md reports other ec2__ssm checks killed at the 60 s budget but does not carry this check's replay key.

## Evidence
Check ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them
  expected: client->server TCP on port 8080 across the transit gateway connects (server logs the client's private IP); with the forward route blackholed or deleted, or the return route blackholed, the connect ends as kind == 'timeout' (a dropped SYN), never ConnectionRefusedError; restoring each route resumes the connection, both guests staying healthy.
  actual:   no verdict — "Error: Check timed out after 60.0s" with nothing graded.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (run_behavioral_suite); the check ec2__ssm.dtgw-transit-gateway-forwards-packets-between-two-vpcs-and-a-blackholed-route-stops-them is killed at 60 s.
2. By hand: create VPC A (10.60.0.0/16, subnet 10.60.1.0/24) and VPC B (10.61.0.0/16, subnet 10.61.1.0/24), a transit gateway with an attachment to each VPC, and routes in both VPC route tables pointing the peer CIDR at the transit gateway.
3. Launch a t3.micro guest in each subnet from /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 with the AmazonSSMManagedInstanceCore profile; wait for both to be SSM-managed.
4. Start a listener on 10.61.1.10:8080 in VPC B and connect to it from the VPC A guest via SSM RunShellScript: the connection must succeed and the server must see the client's private IP.
5. Blackhole the forward transit-gateway route (then delete it, then blackhole only the return route) and re-run the probe: each must fail as a connect timeout, and restoring the route must resume traffic.
