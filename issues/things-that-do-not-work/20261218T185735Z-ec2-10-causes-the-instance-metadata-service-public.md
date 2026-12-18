Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.launch-with-metadata-tags-enabled-serves-launch-tags-to-the-guest ec2.instance-metadata-tags-join-the-tag-store-to-the-link-local-path ec2.imds-http-endpoint-disabled-makes-the-link-local-address-unreachable ec2.imdsv2-required-refuses-the-unauthenticated-metadata-read ec2.imdsv2-placement-and-interface-metadata-match-describe-calls ec2.vscan-public-dns-name-appears-only-once-vpc-dns-hostnames-is-enabled ec2.vscan-public-exposure-derivation-selects-only-the-host-with-a-public-ip ec2.reboot-keeps-addresses-dns-names-interface-and-root-volume ec2.reboot-instances-dry-run-follows-a-tag-conditioned-policy ec2.monitor-instances-on-stopped-instance-survives-start ec2.modify-instance-event-window-rewrites-every-field-but-its-id ec2.metadata-options-modify-on-a-terminated-instance-rejected ec2.modify-instance-maintenance-options-reboot-migration-enabled-value-rejected
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.launch-with-metadata-tags-enabled-serves-launch-tags-to-the-guest|run#24|AssertionError|assert served_keys == api_keys, (
Issue-Key: ec2.instance-metadata-tags-join-the-tag-store-to-the-link-local-path|_legs#3|PublishedUrlRejected|addr = ctx.endpoint_host(ip, _AGENT_PORT)
Issue-Key: ec2.imds-http-endpoint-disabled-makes-the-link-local-address-unreachable|_legs#3|PublishedUrlRejected|addr = ctx.endpoint_host(ip, _AGENT_PORT)
Issue-Key: ec2.imdsv2-required-refuses-the-unauthenticated-metadata-read|_legs#3|PublishedUrlRejected|addr = ctx.endpoint_host(ip, _AGENT_PORT)
Issue-Key: ec2.imdsv2-placement-and-interface-metadata-match-describe-calls|_metadata#19|Timeout|raise AssertionError(f"no metadata report on the console after {budget_s:.0f}s; "
Issue-Key: ec2.vscan-public-dns-name-appears-only-once-vpc-dns-hostnames-is-enabled|run#16|AssertionError|assert after["PublicDnsName"].startswith("ec2-" + ip.replace(".", "-") + "."), (
Issue-Key: ec2.vscan-public-exposure-derivation-selects-only-the-host-with-a-public-ip|run#18|AssertionError|assert dns.startswith("ec2-" + ip.replace(".", "-") + "."), (
Issue-Key: ec2.reboot-keeps-addresses-dns-names-interface-and-root-volume|_console_wait#16|AssertionError|raise AssertionError(f"gave up waiting for {what}")
Issue-Key: ec2.reboot-instances-dry-run-follows-a-tag-conditioned-policy|run#22|AssertionError|assert allowed == _DRY_RUN, f"dry run while the tag matches: expected {_DRY_RUN!r}, got {allowed!r}"
Issue-Key: ec2|MonitorInstances|InvalidState
Issue-Key: ec2|ModifyInstanceEventWindow|InvalidInstanceEventWindowCronExpression
Issue-Key: ec2.metadata-options-modify-on-a-terminated-instance-rejected|run#10|AssertionError|assert refused == (
Issue-Key: ec2.modify-instance-maintenance-options-reboot-migration-enabled-value-rejected|run#21|AssertionError|assert got == expected, f"RebootMigration {bad!r} refused as {got!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: ff42e7579fdc8ba24403fdeefa377100f38698a1

# ec2 — 10 causes: the instance metadata service, public DNS names and instance read-back diverge

> _Note: this issue was identified against the code base at commit `ff42e7579fdc8ba24403fdeefa377100f38698a1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyInstanceMetadataOptions

## Description
Ten net-new root causes on the IMDS link-local surface, the public DNS name an instance publishes, and instance-level read-backs. Open issues 20261129T110909Z-ec2-iam-imds-instance-profile-credentials-carry-an.md and the guest-userland issues cover other IMDS checks; none carries these.

Cause 1 of 10: instance metadata tags are not served on the link-local path.
AWS: with InstanceMetadataTags enabled, http://169.254.169.254/latest/meta-data/tags/instance lists exactly the instance's tag keys, and each key resolves to its value.
Emulator: tags/instance lists [] while the API reports ['Name', 'launch-probe', 'sim2real'] for the same instance.
Why: software that reads its own tags from IMDS (a documented pattern) sees nothing.
Fix: the IMDS handler's tags/instance tree, joined to the instance tag store.
Checks: ec2.launch-with-metadata-tags-enabled-serves-launch-tags-to-the-guest, ec2.instance-metadata-tags-join-the-tag-store-to-the-link-local-path.

Cause 2 of 10: HttpEndpoint=disabled still answers on 169.254.169.254.
AWS: with the metadata HTTP endpoint disabled, the link-local address is unreachable from the guest.
Emulator: the address keeps answering.
Why: a hardening control a client sets is not enforced; a security test passes against AWS and fails here, or vice versa.
Fix: the IMDS listener's per-instance HttpEndpoint gate.
Checks: ec2.imds-http-endpoint-disabled-makes-the-link-local-address-unreachable.

Cause 3 of 10: HttpTokens=required still serves unauthenticated reads.
AWS: with IMDSv2 required, a GET without X-aws-ec2-metadata-token is refused (401).
Emulator: the read is served.
Why: the IMDSv1 lockdown a client relies on is not real.
Fix: the IMDS token gate.
Checks: ec2.imdsv2-required-refuses-the-unauthenticated-metadata-read.

Cause 4 of 10: the IMDSv2 placement and network-interface documents do not match the describe calls.
AWS: /latest/meta-data/placement/* and /network/interfaces/macs/* agree with DescribeInstances and DescribeNetworkInterfaces for the same instance.
Emulator: they diverge.
Why: a guest that configures itself from IMDS gets different facts than the control plane reports.
Fix: the IMDS document builder, sourced from instance state.
Checks: ec2.imdsv2-placement-and-interface-metadata-match-describe-calls.

Cause 5 of 10: PublicDnsName encodes the loopback address instead of the instance's public IP.
AWS: once VPC DNS hostnames are enabled, the instance's PublicDnsName encodes its public IPv4 address as its first label (ec2-<a>-<b>-<c>-<d>.<region>.compute.amazonaws.com), and it appears once.
Emulator: the name encodes '127.0.0.1'.
Why: anything resolving or parsing the public DNS name of an instance gets the loopback address; public-exposure derivation selects the wrong hosts.
Fix: the serializer that mints PublicDnsName from the instance's public address.
Checks: ec2.vscan-public-dns-name-appears-only-once-vpc-dns-hostnames-is-enabled, ec2.vscan-public-exposure-derivation-selects-only-the-host-with-a-public-ip.

Cause 6 of 10: a reboot does not preserve the first boot's identity on the console.
AWS: addresses, DNS names, the primary interface and the root volume all survive RebootInstances, and the console output still carries the first boot's id.
Emulator: the check gives up waiting for the first boot's id on the console.
Why: a client cannot distinguish a reboot from a stop/start.
Fix: the reboot path's console-output and instance-identity state.
Checks: ec2.reboot-keeps-addresses-dns-names-interface-and-root-volume.

Cause 7 of 10: RebootInstances DryRun does not follow a tag-conditioned policy.
AWS: the dry run answers DryRunOperation only when the caller's tag-conditioned policy allows the instance, and UnauthorizedOperation otherwise.
Emulator: the dry-run answer does not follow the condition.
Why: permission pre-flight checks are unreliable.
Fix: authorization evaluation on the RebootInstances DryRun path.
Checks: ec2.reboot-instances-dry-run-follows-a-tag-conditioned-policy.

Cause 8 of 10: MonitorInstances on a stopped instance does not survive a start.
AWS: detailed monitoring enabled while an instance is stopped is still enabled after it starts.
Emulator: the setting is lost across the start.
Why: monitoring configured ahead of a start silently reverts.
Fix: the instance monitoring state across the stop/start transition.
Checks: ec2.monitor-instances-on-stopped-instance-survives-start.

Cause 9 of 10: ModifyInstanceEventWindow does not rewrite every field but its id.
AWS: a modify replaces the name, the time ranges and the cron expression, keeping only the window id.
Emulator: some fields are retained.
Why: a client cannot repurpose a window; stale schedules remain in force.
Fix: ModifyInstanceEventWindow handler/state.
Checks: ec2.modify-instance-event-window-rewrites-every-field-but-its-id.

Cause 10 of 10: instance-modify refusal wording and an unvalidated maintenance-option enum.
AWS: modifying a terminated instance's metadata options is refused with AWS's own IncorrectInstanceState text, and an out-of-enum RebootMigration value is refused.
Emulator: answers IncorrectInstanceState with "The instance 'i-…' is not in a state from which it can be modified." (its own template; variable part is the instance id), and accepts the out-of-enum RebootMigration value.
Why: wrong refusal text and a missing enum check.
Fix: ModifyInstanceMetadataOptions / ModifyInstanceMaintenanceOptions validation and messages.
Checks: ec2.metadata-options-modify-on-a-terminated-instance-rejected, ec2.modify-instance-maintenance-options-reboot-migration-enabled-value-rejected.

## Evidence
Replay excerpts:
- launch-with-metadata-tags-enabled-serves-launch-tags-to-the-guest: "tags/instance listed [], the API reports ['Name', 'launch-probe', 'sim2real']"
- vscan-public-dns-name-appears-only-once-vpc-dns-hostnames-is-enabled: "the new public DNS name must encode '3.0.0.2', got '127.0.0.1'"
- vscan-public-exposure-derivation-selects-only-the-host-with-a-public-ip: "PublicDnsName must encode '3.0.0.2' as its first label, got '127.0.0.1'"
- reboot-keeps-addresses-dns-names-interface-and-root-volume: "gave up waiting for the first boot's id on the console"
- metadata-options-modify-on-a-terminated-instance-rejected: answered ('IncorrectInstanceState', "The instance 'i-027e5a369a33797f8' is not in a state from which it can be modified.")

## Steps to Reproduce
Boot the emulator and replay the suite. Causes 1-4 read 169.254.169.254 from a launched guest and compare with DescribeInstances; cause 5 reads PublicDnsName after enabling VPC DNS hostnames; causes 6-10 exercise reboot/monitor/event-window/modify paths.
