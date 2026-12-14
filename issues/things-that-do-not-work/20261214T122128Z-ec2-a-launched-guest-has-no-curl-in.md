Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic ec2.secip-secondary-private-ip-is-reachable-from-a-peer-only-when-the-eni-holds-it
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic|_leg2_nothing_moves_into_the_overlap#5|AssertionError|assert got["rc"] == _CURL_TIMEOUT, (
Issue-Key: ec2.secip-secondary-private-ip-is-reachable-from-a-peer-only-when-the-eni-holds-it|_poll#30|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 2a167f49c08d31703aa77bef30473ba9514a7f78

# ec2: a launched guest has no curl in its command environment (in-guest probe exits 127), and the secondary-private-IP reachability scenario never completes

> _Note: this issue was identified against the code base at commit `2a167f49c08d31703aa77bef30473ba9514a7f78`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Two net-new root causes in the EC2 instance data plane. They are separate causes because they fail with different signatures and a fix for one does not close the other. The open issue 20261115T003554Z-ec2-guests-observe-nothing-in-guest-commands-exit.md describes the same family and even lists ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic, but it describes Cause 2 of that issue as an invocation that reports NO stdout and NO exit code at all; what the emulator now returns is a completed invocation carrying exit code 127, which is a different defect on the same surface and does not match that issue's replay key. The open issues 20261113T123420Z-ec2-data-plane-a-launched-guest-never-runs.md and 20261115T122414Z-ec2-in-guest-commands-return-no-output-so-vpc-routing-is-unobservable.md cover neighbouring symptoms but neither carries these checks' keys.

Cause 1 of 2: an in-guest shell script that invokes curl(1) terminates with exit code 127 — the launched guest's command environment does not contain curl, so no HTTP-level data-plane observation is possible from inside the instance.
AWS: recorded behavior only — EC2's Smithy model (com.amazonaws.ec2#AmazonEC2) describes nothing about guest userland. A running instance launched from the current Amazon Linux AMI (resolved through the SSM public parameter /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64) has curl on PATH; a script of the form `CODE=$(curl -s -m 8 -o /tmp/body -w '%{http_code}' http://<target>:<port>/nonce); RC=$?` returns curl's own exit status, which for this scenario is 28 ("Operation timeout") when the VPC router DROPS the packet and 7 ("Failed to connect") when a host refuses it. Exit code 127 is the shell's fixed "command not found" status and is never a curl exit status.
Emulator: the invocation completes and reports rc 127 with empty stdout: {'rc': 127, 'code': '', 'body': ''}. The control-plane half of the same check succeeded — the overlapping-CIDR peering was created and transitioned to failed as AWS does — so the divergence is confined to the guest's command environment.
Why: a client cannot distinguish a dropped packet (curl 28) from a refused connection (curl 7) from a missing binary (127). Every reachability conclusion drawn from inside an instance — whether a peering, a route, a security-group rule or a NACL is actually carrying traffic — becomes unavailable, and the shell's 127 is indistinguishable from a genuine application failure in the customer's own user-data or SSM document.
Why (variable vs fixed): 127 is the fixed text of the divergence; the target address, port and nonce in the script are values taken from the request and the check's own state.
Fix: the EC2 instance data plane's guest image / guest-execution component — the surface that materialises the AMI's userland for in-guest command execution — must provide the base userland the resolved Amazon Linux AMI provides (curl among it) so a script's exit status is the program's own, not the shell's not-found status.
Traces: ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic (assertion at _leg2_nothing_moves_into_the_overlap, "the packet must be DROPPED (curl 28), not refused (curl 7): {'rc': 127, ...}").

Cause 2 of 2: the secondary-private-IP reachability scenario makes no progress and is killed at the harness's 60s cap, with no emulator response recorded for the call it is waiting on.
AWS: recorded behavior only. The scenario builds its own VPC with one public subnet and a self-referencing security group, creates an instance profile carrying AmazonSSMManagedInstanceCore, launches an m5.large (a family that supports several ENIs and several IPv4 addresses per ENI), then assigns and unassigns a secondary private address and probes it from a peer in the same subnet. Against AWS every one of those calls answers, and the check's own convergence polls (120-180s budgets) are what absorb the time.
Emulator: the check never reaches an assertion at all — the only outcome recorded is "Error: Check timed out after 60.0s". Comparable heavyweight data-plane checks in the same suite do reach their assertions well inside the same cap, so the emulator normally answers these calls promptly. Hypothesis: one call on this path (CreateVpc/CreateSubnet/RunInstances with an instance profile, AssignPrivateIpAddresses, or the SSM registration wait) does not return.
Why: a request that never returns is worse than a wrong answer — a client has no error code to branch on, no status to retry and no way to time-box the operation; SDK retries stack up behind it and the caller hangs.
Fix: the EC2 operation handlers on the secondary-private-address path (AssignPrivateIpAddresses / UnassignPrivateIpAddresses and the network-interface state they mutate) and the RunInstances/instance-profile path they depend on — whichever of them is not answering must answer.
Traces: ec2.secip-secondary-private-ip-is-reachable-from-a-peer-only-when-the-eni-holds-it.

## Evidence
Cause 1 — Expected (recorded AWS behavior): an in-guest script invoking curl against an address in the overlapping space that no peering can deliver returns curl's timeout status, rc 28, with an empty body; a refusal would be rc 7.
Actual: AssertionError: L2 from A's guest into the overlapping space that no peering can deliver: the packet must be DROPPED (curl 28), not refused (curl 7): {'rc': 127, 'code': '', 'body': ''}
(127 is the shell's fixed "command not found" status; the target address 10.65.9.10, the port 8080 and the nonce are values from the check's own request/state, not part of the requirement.)
The same check's control-plane legs passed: the overlapping-CIDR peering was accepted and then reached 'failed', and a route to the peer CIDR was refused.

Cause 2 — Expected (recorded AWS behavior): the scenario completes — every control-plane call answers and the check reaches its reachability assertions.
Actual: Error: Check timed out after 60.0s. No assertion was reached and no emulator response was recorded; the check was killed before its first reachability leg.

## Steps to Reproduce
Cause 1:
1. Resolve the SSM public parameter /aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64 to an AMI id.
2. RunInstances a t3.micro from that AMI into a subnet with an internet gateway, a default route, MapPublicIpOnLaunch and an instance profile carrying arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore; wait for 'running'.
3. Run an AWS-RunShellScript SSM document in the guest containing `curl -s -m 8 -o /tmp/body -w '%{http_code}' http://<any-unroutable-address>:8080/nonce; echo $?`.
4. AWS prints curl's own exit status (28 for a dropped packet, 7 for a refusal); the emulator prints 127 with empty stdout, i.e. curl is not present in the guest.
Replay: behavioral check ec2.dpeer-overlapping-cidr-peering-fails-and-never-carries-traffic.

Cause 2:
1. CreateVpc 10.0.0.0/16 with an internet gateway, a route table carrying 0.0.0.0/0 to the gateway, a subnet 10.0.1.0/24 in an AZ that offers m5.large, MapPublicIpOnLaunch=true and a security group permitting IpProtocol '-1' from itself.
2. Create a role trusting ec2.amazonaws.com with AmazonSSMManagedInstanceCore attached plus its instance profile; RunInstances two m5.large instances into that subnet with the profile.
3. AssignPrivateIpAddresses a secondary address to one instance's ENI and probe it from the peer, then UnassignPrivateIpAddresses and probe again.
4. Against AWS every call answers and the check proceeds; against the emulator the check makes no progress and is killed at the 60s cap with no response recorded.
Replay: behavioral check ec2.secip-secondary-private-ip-is-reachable-from-a-peer-only-when-the-eni-holds-it.
