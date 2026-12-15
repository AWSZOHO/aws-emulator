Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.dipv6-guest-ipv6-egress-flows-through-the-egress-only-gateway-and-stops-when-its-route-is-removed ec2.dipv6-inbound-ipv6-from-another-vpc-is-blocked-by-the-egress-only-gateway-while-outbound-succeeds ec2.dipv6-revoking-the-ipv6-security-group-rule-leaves-ipv6-blocked-while-ipv4-still-flows ec2.op-contract-assignIpv6Addresses-b
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.dipv6-guest-ipv6-egress-flows-through-the-egress-only-gateway-and-stops-when-its-route-is-removed|_poll#66|Timeout|time.sleep(interval_s)
Issue-Key: ec2.dipv6-inbound-ipv6-from-another-vpc-is-blocked-by-the-egress-only-gateway-while-outbound-succeeds|run#35|AssertionError|assert sp.get("selfv6", {}).get("code") == "200", (
Issue-Key: ec2.dipv6-revoking-the-ipv6-security-group-rule-leaves-ipv6-blocked-while-ipv4-still-flows|run#64|AssertionError|assert selves.get("self6", {}).get("code") == "200", (
Issue-Key: ec2.op-contract-assignIpv6Addresses-b|run#7|AssertionError|assert info["message"] == expected, f"expected message {expected!r}, got {info['message']!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 6417ad206a4fcdf631f89499d43b56349086b04a

# ec2: 4 net-new causes — the guest has no usable IPv6 data plane (curl -6 exits 127), the in-guest listener answers 404 on an existing directory, the egress-only-gateway egress scenario never completes, and AssignIpv6Addresses' NotFound message says "interface ID" instead of "networkInterface ID"

> _Note: this issue was identified against the code base at commit `6417ad206a4fcdf631f89499d43b56349086b04a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssignIpv6Addresses

## Description
Four net-new root causes in the ec2 emulator, all surfaced by behavioral checks that carry no owning issue. They are numbered below; each must be closed before this issue is submitted as fixed.

=== Cause 1 of 4: a launched guest cannot reach its OWN global IPv6 address, so the whole IPv6 data plane is unusable ===
AWS: recorded behavior only (the Smithy model describes the control plane, not guest networking). In AWS, an instance in a dual-stack subnet is assigned a globally routable IPv6 address on its primary ENI, and a process listening on an AF_INET6 socket with IPV6_V6ONLY cleared answers a connection to that address from the instance itself. Traffic to an instance's own address never traverses a security group, so this leg succeeds unconditionally: `curl -6 -sS -o /dev/null -w '%{http_code} %{remote_ip}' http://[<its own IPv6>]:8080/` exits 0 and reports an HTTP status and an IPv6 peer address.
Emulator: the identical probe exits 127 with no output, so the harness records `code=000 remote=none`. The reported guest stdout is `SIM2REAL-ID label=listener listen=LISTEN,0,128,0.0.0.0:8080,0.0.0.0:* / SIM2REAL-P label=self6 rc=127 code=000 remote=none / SIM2REAL-P label=self4 rc=0 code=404 remote=none`. The IPv4 leg of the SAME probe function, the SAME binary and the SAME listener exits 0, so `curl` exists in the guest and runs — only the `-6` family dispatch fails, exiting with the shell's "command not found" status 127. Two things also diverge in that one line: the listener is reported bound to `0.0.0.0:8080` rather than the `[::]:8080` the script asks for (it binds AF_INET6 with IPV6_V6ONLY cleared), which is itself evidence that the guest has no IPv6 socket family at all.
Why: every IPv6 behavior a client can observe through a guest becomes untestable and silently wrong. A client that builds a dual-stack VPC, assigns IPv6 addresses and expects its workload to serve or reach IPv6 gets an instance whose stack answers only IPv4, with no error from any control-plane call — the control plane reports IPv6 addresses the data plane cannot use. Reachability conclusions drawn from the emulator (egress-only gateway behavior, IPv6 security-group enforcement, IPv6 routing) are all vacuous.
Fix: the guest runtime / instance data plane — the component that provisions the guest's network stack and its userland network tooling for a launched instance must give the instance its assigned IPv6 address on the primary interface, bind AF_INET6 sockets as requested, and make the guest's `curl` (or whatever shim stands in for it) honour `-6`.
Traces: ec2.dipv6-inbound-ipv6-from-another-vpc-is-blocked-by-the-egress-only-gateway-while-outbound-succeeds, ec2.dipv6-revoking-the-ipv6-security-group-rule-leaves-ipv6-blocked-while-ipv4-still-flows.

=== Cause 2 of 4: the in-guest HTTP listener answers 404 for an existing directory the IPv4 leg reaches ===
AWS: recorded behavior only. A guest running `python3 -m`-style `http.server.SimpleHTTPRequestHandler` with its working directory set to an existing directory answers `GET /` with HTTP 200 and a directory listing; 404 is the answer for a path that does not exist.
Emulator: the IPv4 leg to the guest's own address on tcp/8080 returns `rc=0 code=404` (recorded as `SIM2REAL-P label=self4 rc=0 code=404 remote=none`) even though the connection completed and the directory `/tmp/sim2real-empty` had just been created by the same script. Note also `remote=none`: `%{remote_ip}` comes back empty on a connection that succeeded, so the guest's HTTP client does not report the peer address it connected to.
Why: a client cannot use an in-guest HTTP server as ground truth for anything. Any scenario that distinguishes "the listener answered" from "the request was blocked" by status code reads a 404 as an answer with the wrong body semantics, and any scenario that attributes a connection to a peer address gets nothing at all. The status code a guest process produces is part of what the emulator serves, so a 404 where the process would return 200 is an emulator defect.
Fix: the guest runtime's filesystem/loopback HTTP path — whatever synthesises the response for a connection to a guest-local listener must serve the listening process's real answer (200 plus listing for an existing directory) and must populate the client's remote-peer field with the address actually connected to.
Traces: ec2.dipv6-revoking-the-ipv6-security-group-rule-leaves-ipv6-blocked-while-ipv4-still-flows, ec2.dipv6-inbound-ipv6-from-another-vpc-is-blocked-by-the-egress-only-gateway-while-outbound-succeeds.

=== Cause 3 of 4: the egress-only-internet-gateway egress scenario never completes ===
AWS: recorded behavior only. The scenario launches an instance into a dual-stack subnet, has the guest reach an AWS dual-stack endpoint (`https://dynamodb.<region>.api.aws/`) over IPv6 through an egress-only internet gateway, then removes the ::/0 route to that gateway and observes egress stop. Against AWS this completes well inside the suite's per-check budget.
Emulator: the check makes no progress and is killed — `Error: Check timed out after 60.0s`. Its two sibling checks in the same `ipv6-data-plane` group get as far as launching two instances and running guest commands inside the same budget, so the budget itself is not the obstacle: some call in this scenario hangs rather than answering. No status, no error code and no response are produced at all.
Why: a hang is worse than a wrong answer — a client gets no response and no error to act on, and the egress-only-gateway contract (IPv6 egress permitted, IPv6 ingress refused, egress withdrawn when its route is removed) is entirely unverifiable.
Fix: the egress-only internet gateway / IPv6 route-table path in the ec2 handler and state, plus whichever guest egress call fails to return; every operation must answer within a bounded time even when it is going to answer with a refusal.
Traces: ec2.dipv6-guest-ipv6-egress-flows-through-the-egress-only-gateway-and-stops-when-its-route-is-removed.

=== Cause 4 of 4: AssignIpv6Addresses' InvalidNetworkInterfaceID.NotFound message names the wrong field ===
AWS: Smithy: AssignIpv6Addresses takes required member `NetworkInterfaceId` (target `NetworkInterfaceId`, ec2QueryName `NetworkInterfaceId`); the operation models no errors, so the refusal is recorded behavior only. On a well-formed but nonexistent ENI id AWS answers HTTP 400 with error code `InvalidNetworkInterfaceID.NotFound` and the message `The networkInterface ID '<id>' does not exist`. The fixed text of that template is `The networkInterface ID '` ... `' does not exist`; the only variable part is `<id>`, the `NetworkInterfaceId` value copied from the request. AWS uses the distinct wording `The interface ID '<id>' is malformed` for the separate `InvalidNetworkInterfaceId.Malformed` boundary, so "networkInterface ID" vs "interface ID" is the discriminator between the two classes, not a cosmetic difference.
Emulator: the code and the status are right, but the message reads `The interface ID '<id>' does not exist` — it uses the Malformed template's noun phrase ("interface ID") with the NotFound suffix. Observed: expected `The networkInterface ID 'eni-0fedcba987654321f' does not exist`, got `The interface ID 'eni-0fedcba987654321f' does not exist` (the id shown is the request's value, not part of the template).
Why: clients and tooling that match on AWS's refusal text to tell a nonexistent ENI from a malformed one see the malformed phrasing on the not-found path and misclassify the failure.
Fix: the AssignIpv6Addresses handler's validation/refusal path for the ENI lookup in the ec2 service — emit the NotFound message template with the `networkInterface ID` noun phrase, keeping the Malformed path's wording distinct.
Traces: ec2.op-contract-assignIpv6Addresses-b.

## Evidence
Cause 1 — expected: `curl -6 http://[<instance's own global IPv6>]:8080/` from the guest exits 0 and reports an HTTP status plus an IPv6 `%{remote_ip}`. Actual (replay): `SIM2REAL-P label=self6 rc=127 code=000 remote=none`, while the IPv4 leg of the same probe on the same listener gives `rc=0`. Guest stdout also shows the AF_INET6 listener reported as `LISTEN,0,128,0.0.0.0:8080,0.0.0.0:*` instead of `[::]:8080`. Assertion: "the one listener must answer on the server's OWN IPv6 address, or nothing below isolates the security group" / "the server must be able to reach its OWN global IPv6 address on tcp/8080".

Cause 2 — expected: HTTP 200 for `GET /` against a listener whose working directory is the just-created `/tmp/sim2real-empty`. Actual: `SIM2REAL-P label=self4 rc=0 code=404 remote=none` — 404, and an empty `%{remote_ip}` on a connection that completed.

Cause 3 — expected: the scenario runs to completion (IPv6 egress through the egress-only gateway succeeds, then stops once its ::/0 route is deleted). Actual: `Error: Check timed out after 60.0s`; no response at all. Sibling checks in the same group complete two instance launches and several guest invocations inside the same budget.

Cause 4 — expected: HTTP 400, code `InvalidNetworkInterfaceID.NotFound`, message `The networkInterface ID '<NetworkInterfaceId from the request>' does not exist`. Actual: HTTP 400, code `InvalidNetworkInterfaceID.NotFound` (correct), message `The interface ID 'eni-0fedcba987654321f' does not exist` — the wrong noun phrase, which is the one AWS reserves for `InvalidNetworkInterfaceId.Malformed`. Replay assertion: `AssertionError: expected message "The networkInterface ID 'eni-0fedcba987654321f' does not exist", got "The interface ID 'eni-0fedcba987654321f' does not exist"`.

## Steps to Reproduce
1. Clone the repo and boot the emulator, then replay the behavioral suite.
2. Cause 4 (fastest): call `AssignIpv6Addresses` with `NetworkInterfaceId=eni-0fedcba987654321f` and `Ipv6AddressCount=1`. The code is `InvalidNetworkInterfaceID.NotFound` but the message reads `The interface ID '...' does not exist` instead of `The networkInterface ID '...' does not exist`. Then call it with `NetworkInterfaceId=not-an-eni-id` to see the Malformed wording the NotFound path has borrowed.
3. Causes 1 and 2: create a dual-stack VPC and subnet (IPv4 CIDR plus an Amazon-provided /64), launch two t3.micro instances with an SSM-capable instance profile, wait for `running` and for SSM to report them online. Via Run Command on the server, start the dual-family listener (`http.server` on an AF_INET6 socket bound to `('::', 8080)` with `IPV6_V6ONLY` cleared, serving an empty directory), then run `curl -6 -sS --max-time 12 -o /dev/null -w '%{http_code} %{remote_ip}' http://[<server's own IPv6>]:8080/` and the same command with `-4` against `http://<server's own private IPv4>:8080/`. The `-6` invocation exits 127 with no output; the `-4` invocation exits 0 but returns 404 with an empty `%{remote_ip}`.
4. Cause 3: run the same setup with an egress-only internet gateway and a ::/0 route to it, and have the guest `curl -6 https://dynamodb.<region>.api.aws/`. The scenario never returns and is killed at the 60s budget.
5. Re-replay exactly the four check ids in `trace_ids` to confirm a fix.
