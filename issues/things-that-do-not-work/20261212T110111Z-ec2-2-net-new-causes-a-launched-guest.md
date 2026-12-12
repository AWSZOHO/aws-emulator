Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.ebsio-multi-attach-shares-one-volume-with-two-instances-while-a-plain-volume-is-refused ec2.ebsio-snapshot-restored-into-another-availability-zone-carries-the-payload ec2.ec2-ebs-volume-bytes-survive-detach-and-reattach-to-a-different-instance ec2.ipam-deprovision-cidr-under-live-vpc-accepted-then-rejected-as-failed-deprovision
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.ebsio-multi-attach-shares-one-volume-with-two-instances-while-a-plain-volume-is-refused|run#39|AssertionError|assert a_fields is not None, (
Issue-Key: ec2.ebsio-snapshot-restored-into-another-availability-zone-carries-the-payload|run#22|AssertionError|assert a_fields is not None, (
Issue-Key: ec2.ec2-ebs-volume-bytes-survive-detach-and-reattach-to-a-different-instance|run#22|AssertionError|assert a_fields is not None, (
Issue-Key: ec2.ipam-deprovision-cidr-under-live-vpc-accepted-then-rejected-as-failed-deprovision|run#11|AssertionError|assert settled["State"] == "failed-deprovision", f"the busy CIDR settled at {settled!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: a0cdeca4dfb007ba5891fc0295cf65c2928471bf

# ec2: 2 net-new causes — a launched guest emits no user-data output at all on the serial console, and DeprovisionIpamPoolCidr settles a CIDR a live VPC still draws from as 'deprovisioned' instead of 'failed-deprovision'

> _Note: this issue was identified against the code base at commit `a0cdeca4dfb007ba5891fc0295cf65c2928471bf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunInstances

## Description
Two net-new root causes in the EC2 service, both replayed in this sweep and neither carried by an open issue's replay key.

Cause 1 of 2: a launched guest emits NO user-data output on the serial console — the report line is absent entirely.
AWS: RunInstances with UserData executes the decoded script inside the guest; a script that echoes a marker line followed by command substitutions (a sha256sum of a block device, its size, a filesystem UUID) emits that whole line on the serial console, where GetConsoleOutput returns it after the cloud-init transcript. Smithy: RunInstances.UserData is modelled only as a base64 string with no behavioural trait, so this is recorded behavior only — the recordings show the complete marker line, with every computed field, in the console output.
Emulator: no marker line appears at all. Each check parses the guest's report as None: "guest A never reported a write — it said None" / "instance A never reported a write — it said None". The console the emulator serves ends in a canned boot/cloud-init transcript (ENA device version, 'EXT4-fs: mounted root', 'Run /init as init process', systemd lines, and ci-info lines for instance-id / instance-type / image-id / availability-zone / private-ip-address / launch-time) and then stops; nothing produced by the decoded user-data script is ever appended. This is a stronger divergence than the one the open issue 20261113T123420Z-ec2-data-plane-a-launched-guest-never-runs.md describes (there the console still carried the script's literal marker and nonce, only the computed fields were missing); that issue does not carry these checks' current replay keys, which now assert on the report being absent rather than on it being short.
Why: a client that bootstraps through user-data — formatting and checksumming an attached volume, self-identifying through IMDS, signalling readiness — sees a running, healthy instance whose script left no trace whatsoever. Nothing distinguishes 'the script ran and printed nothing' from 'the script never ran', so every guest-observable workflow silently reads an empty result instead of a value or a failure.
Fix: the instance-runtime component that boots a guest and feeds it UserData (the RunInstances handler's guest/boot projection and the console-output stream it feeds) must execute the decoded script and append its real stdout/stderr to the stream GetConsoleOutput serves.
Traces: ec2.ebsio-multi-attach-shares-one-volume-with-two-instances-while-a-plain-volume-is-refused, ec2.ebsio-snapshot-restored-into-another-availability-zone-carries-the-payload, ec2.ec2-ebs-volume-bytes-survive-detach-and-reattach-to-a-different-instance.

Cause 2 of 2: DeprovisionIpamPoolCidr on a CIDR a live VPC allocation still draws from settles at 'deprovisioned' instead of 'failed-deprovision' with a FailureReason.
AWS: the call is accepted and answers the CIDR in the transient state 'pending-deprovision'; because the range is still allocated to a live resource, the asynchronous work FAILS and the record settles at the terminal state 'failed-deprovision' carrying a FailureReason whose Message explains why, while the VPC and its pool allocation both survive. Smithy: IpamPoolCidrState enum values are pending-provision | provisioned | failed-provision | pending-deprovision | deprovisioned | failed-deprovision | pending-import | failed-import, and IpamPoolCidr.FailureReason is an IpamPoolCidrFailureReason {Code: cidr-not-available|limit-exceeded, Message}. A child pool with no allocations is the positive control: it settles at 'deprovisioned'.
Emulator: the busy CIDR settles at the success state with no FailureReason — the record read back through GetIpamPoolCidrs is {'Cidr': '10.0.0.0/16', 'State': 'deprovisioned', 'IpamPoolCidrId': 'ipam-pool-cidr-<id>', 'NetmaskLength': 16}. The handler's documented contract (services/service-com-amazonaws-ec2-amazonec2/src/ops/deprovision_ipam_pool_cidr.rs) is to owe 'deprovisioned' unconditionally one transition delay later; it never consults the pool's allocations, so both the busy and the idle pool take the same path and the two outcomes are indistinguishable.
Why: a client that deprovisions a range and polls for its terminal state is told the range left the pool while the VPC allocated from it is still live and still listed against the pool — so it believes the address space is free and reuses or re-provisions it elsewhere, and it never sees the FailureReason that tells it which dependency to clear first.
Fix: the DeprovisionIpamPoolCidr handler and the IPAM pool-CIDR state machine it writes through (services/service-com-amazonaws-ec2-amazonec2/src/ops/deprovision_ipam_pool_cidr.rs and the deprovision writer in src/state.rs) must settle a range that still has allocations at 'failed-deprovision' with a populated FailureReason, leaving the allocation and the VPC intact, and keep 'deprovisioned' for a range with none.
Traces: ec2.ipam-deprovision-cidr-under-live-vpc-accepted-then-rejected-as-failed-deprovision.

## Evidence
Cause 1 — AssertionError: "guest A never reported a write — it said None; last 2KB of console was \" ... [0.351109] Run /init as init process\\n[0.379914] systemd[1]: systemd 252 running in system mode ... cloud-init[...]: ci-info: instance-id: i-<id>\\n ... ci-info: boot: 1 ...\"" (ebsio-multi-attach, ebsio-snapshot-restored) and "instance A never reported a write — it said None" (ec2-ebs-volume-bytes-survive-detach-and-reattach). Expected: a marker line emitted by the user-data script, carrying the nonce and the fields it computed in the guest. Got: no marker line anywhere in the console stream, only the canned boot/cloud-init transcript.

Cause 2 — AssertionError: "the busy CIDR settled at {'Cidr': '10.0.0.0/16', 'State': 'deprovisioned', 'IpamPoolCidrId': 'ipam-pool-cidr-0000000000000008a', 'NetmaskLength': 16}". Expected State 'failed-deprovision' with a non-empty FailureReason.Message (the CIDR and the id shown are this run's values; the requirement is the state and the presence of FailureReason). The first answer to DeprovisionIpamPoolCidr was correctly 'pending-deprovision'; only the settled state diverges. The idle-pool positive control settled at 'deprovisioned' as AWS does.

## Steps to Reproduce
Cause 1:
1. RunInstances a t3.micro from the AL2023 AMI with UserData that writes a marker line to the console, e.g. a shell script that echoes 'SIM2REAL-WROTE' followed by a nonce and command substitutions (sha256sum of an attached block device, its size in bytes).
2. Poll GetConsoleOutput for that instance until the boot transcript appears.
3. Observe the console ends at the canned cloud-init transcript: the marker line the script echoes never appears, so the guest's report parses as None.

Cause 2:
1. CreateIpam, create a private scope and a top-level pool, and provision a CIDR to it.
2. CreateIpamPool as a child of that pool and ProvisionIpamPoolCidr with NetmaskLength=16 — it settles 'provisioned'.
3. CreateVpc with Ipv4IpamPoolId set to the child pool and Ipv4NetmaskLength=24, and confirm GetIpamPoolAllocations lists one vpc allocation.
4. DeprovisionIpamPoolCidr(IpamPoolId=<child>, Cidr=<the /16>) — answered 'pending-deprovision'.
5. Poll GetIpamPoolCidrs for that IpamPoolCidrId until the state no longer starts with 'pending-': it reads 'deprovisioned' with no FailureReason instead of 'failed-deprovision' with one.
