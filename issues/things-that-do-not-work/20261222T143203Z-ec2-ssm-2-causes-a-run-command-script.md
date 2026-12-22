Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.mtu-tcp-negotiates-a-segment-size-that-reveals-the-path-mtu-without-losing-a-byte ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful
Issue-Key: ec2__ssm.mtu-tcp-negotiates-a-segment-size-that-reveals-the-path-mtu-without-losing-a-byte|_legs#5|AssertionError|assert "SIM2REAL_LISTENING" in sink["StandardOutputContent"], (
Issue-Key: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful|<lambda>#5|Timeout|sent = _call_with_retry(lambda: ssm.send_command(
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 6a0433c675c70730f2c543c97e418f4e8e47f93b

# ec2__ssm: 2 causes — a Run Command script that starts a background TCP listener leaves nothing listening in the guest, and the stateless-NACL vs stateful-SG data-plane scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `6a0433c675c70730f2c543c97e418f4e8e47f93b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Two net-new root causes in the EC2+SSM in-guest data plane, both grounded in failing behavioural checks of this run. Neither was marked ALREADY FILED or OWNED by the replay report.

Cause 1 of 2: a Run Command (AWS-RunShellScript) script that starts a long-lived background TCP listener leaves no listening socket in the guest.
Failing check: ec2__ssm.mtu-tcp-negotiates-a-segment-size-that-reveals-the-path-mtu-without-losing-a-byte
AWS: recorded behavior only — the Smithy model describes only the carriage of the invocation result (ssm GetCommandInvocation output members ResponseCode (integer, default 0), Status (CommandInvocationStatus), StandardOutputContent (@length max 24000), StandardErrorContent (@length max 8000)); it says nothing about guest semantics. On real AWS the managed node runs the script in a real guest OS, so a script that writes a Python TCP server to /tmp, launches it with `nohup setsid python3 ... &`, sleeps, and then probes with `ss -ltn | grep -q ':<port> '` finds the socket bound on 0.0.0.0:<port> and prints its "listening" marker; the port then accepts connections from a peer instance for the rest of the scenario.
Emulator: the invocation is reported as having succeeded (ResponseCode 0, no stderr asserted), but the in-guest probe of the listener state reports the NOT-listening branch — StandardOutputContent is the not-listening marker alone ('SIM2REAL_NOT_LISTENING\n'). So the backgrounded process either never runs or its bound socket is not visible to the guest's own socket table, and every subsequent leg of the scenario (the client instance connecting to the peer's private and public address) has nothing to connect to.
Why: a client that uses Run Command to stand up a helper daemon (a listener, an agent, a test sink) on a managed node sees a successful invocation and then finds the port dead. Any flow that builds a two-instance guest-to-guest data path through Run Command — connectivity probes, MTU/MSS measurement, health endpoints, port-forwarding prerequisites — cannot be reproduced against the emulator even though every control-plane call returned success. Reporting ResponseCode 0 for a script whose own verification branch failed also hides the fault from the caller.
Fix: the guest execution backend behind the SSM Run Command document handler (AWS-RunShellScript plugin execution) and the guest network stack that owns listening sockets — a backgrounded process detached with nohup/setsid must survive the invocation and its bound TCP socket must appear in the guest's socket table and accept connections from in-VPC peers. Note the similar but distinct open issue 20261201T092720Z-cloudformation-ec2-ssm-a-run-command-script-that.md (filed under cloudformation__ec2__ssm, loopback connect); this check is the ec2__ssm two-instance form and was not marked OWNED by it.
Traces: ec2__ssm.mtu-tcp-negotiates-a-segment-size-that-reveals-the-path-mtu-without-losing-a-byte — assertion at _legs(): "the peer is not listening on 9001, so neither leg below would measure the network: 'SIM2REAL_NOT_LISTENING\n'".

Cause 2 of 2: the stateless-NACL vs stateful-security-group scenario never reaches an admission verdict — the check is killed at its 60 s budget.
Failing check: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful
AWS: recorded behavior only for the timing; the modelled behaviour under test is that a network ACL is stateless (an egress deny on the return path drops an otherwise-allowed inbound tcp/8080 connection, which the client observes as a silent drop — curl exit 28, operation timeout — not a refusal) while a security group is stateful (a narrowed SG egress still lets the established connection's return traffic through), and that NACL entries are matched in rule-number order. On real AWS the whole fixture (VPC, three subnets, interface endpoints for ssm/ssmmessages/ec2messages, two instances, custom NACLs) builds and the probe legs answer, so the scenario produces a packet-path decision.
Emulator: the check produces no verdict at all — it is cut off with "Check timed out after 60.0s" while still building the fixture or waiting on the in-guest probe legs, so the NACL/SG admission decision is never served.
Why: a client cannot establish from the emulator whether a NACL deny on the return path drops a connection or whether an SG keeps it, which is the central difference between the two filtering layers; nothing in the VPC filtering surface can be exercised end-to-end.
Fix: whatever step in this path does not settle — the interface-endpoint availability transition, the SSM agent coming Online on the two instances, or the in-guest curl legs through the NACL/SG filters — in the EC2 VPC endpoint/instance state machine and the guest data-plane filtering. Several open issues report the same check reaching no verdict (20261213T125056Z-ec2-ssm-the-stateless-nacl-vs-stateful-sg-b312d6.md, 20261215T002618Z-ec2-ssm-the-stateless-nacl-vs-stateful-sg-c95590.md, 20261215T170505Z-ec2-ssm-the-stateless-nacl-vs-stateful-sg-cabc87.md, 20261219T230144Z-ec2-ssm-2-causes-the-transit-gateway-cross.md); the replay report did not mark this check OWNED by any of them, so it is filed here and those are named for reference.
Traces: ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful — "Check timed out after 60.0s".

## Evidence
Cause 1 — ec2__ssm.mtu-tcp-negotiates-a-segment-size-that-reveals-the-path-mtu-without-losing-a-byte:
  Guest script (AWS-RunShellScript on the peer instance): writes /tmp/sink.py (socket bound to 0.0.0.0:9001, listen(8)), starts it with `nohup setsid python3 /tmp/sink.py >/tmp/sink.log 2>&1 </dev/null &`, `sleep 2`, then `ss -ltn | grep -q ':9001 ' && echo SIM2REAL_LISTENING || echo SIM2REAL_NOT_LISTENING`.
  Expected (real AWS): GetCommandInvocation ResponseCode 0 and StandardOutputContent containing 'SIM2REAL_LISTENING'; the peer then accepts the two TCP connections the sender makes.
  Actual (emulator): ResponseCode 0 but StandardOutputContent == 'SIM2REAL_NOT_LISTENING\n'. AssertionError: "the peer is not listening on 9001, so neither leg below would measure the network: 'SIM2REAL_NOT_LISTENING\n'".

Cause 2 — ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful:
  Expected (real AWS): the scenario completes and yields a packet-path decision — with inbound tcp/8080 allowed, a NACL egress deny on the return path makes the client's curl exit 28 (silent drop), while a narrowed SG egress still lets the established connection through, and NACL entries match by rule number.
  Actual (emulator): no response for any leg; the run is terminated by the harness with "Check timed out after 60.0s" having served no admission decision.

## Steps to Reproduce
Cause 1: create a VPC (10.86.0.0/16) with one subnet, an internet gateway and a 0.0.0.0/0 route, a security group admitting tcp/9001 from the VPC CIDR, and launch two Amazon Linux 2023 instances with an instance profile carrying AmazonSSMManagedInstanceCore; wait for both to report PingStatus Online. SendCommand AWS-RunShellScript to the peer with a script that writes a Python TCP server binding 0.0.0.0:9001, starts it with `nohup setsid python3 /tmp/sink.py >/tmp/sink.log 2>&1 </dev/null &`, sleeps 2 s, and echoes the result of `ss -ltn | grep -q ':9001 '`. GetCommandInvocation returns ResponseCode 0 with StandardOutputContent 'SIM2REAL_NOT_LISTENING' instead of 'SIM2REAL_LISTENING'; a subsequent connect from the second instance to the peer's private or public address on 9001 has no listener to reach.

Cause 2: replay ec2__ssm.nacls-are-stateless-but-security-groups-are-stateful — build a VPC (10.71.0.0/16) with client/server/endpoint subnets, interface endpoints for ssm, ssmmessages and ec2messages, permissive custom NACLs on the client and server subnets, a server SG admitting tcp/8080 from the VPC CIDR, and two managed instances; then deny the return path on the client NACL and curl the server from the client. The check never reaches any leg and is killed at its 60 s budget.
