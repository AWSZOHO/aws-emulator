Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.vscan-deprecated-ami-guest-has-more-pending-security-updates-than-the-current-ami ec2__ssm.e2e-count-windows-server-managed-nodes-lifecycle
Issue-Key: ec2__ssm.vscan-deprecated-ami-guest-has-more-pending-security-updates-than-the-current-ami|run#12|AssertionError|assert seen["old"][0] == "100", (
Issue-Key: ec2__ssm.e2e-count-windows-server-managed-nodes-lifecycle|_poll#6|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 4b32a1fbbbb1e8d38872a5cc119a13cbfbccec81

# ec2__ssm: 2 causes — the in-guest yum security-update state is identical on a deprecated and a current AL2 AMI (check-update --security exits 0, never 100), and the Windows/Linux managed-node fleet lifecycle never progresses

> _Note: this issue was identified against the code base at commit `4b32a1fbbbb1e8d38872a5cc119a13cbfbccec81`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SendCommand

## Description
Two net-new root causes in the ec2 + ssm guest-execution surface. Neither is named by any open issue.

Cause 1 of 2 — the guest's package-manager security state does not depend on the AMI the instance was launched from, so `yum check-update --security` never signals pending updates.
Failing check: ec2__ssm.vscan-deprecated-ami-guest-has-more-pending-security-updates-than-the-current-ami
AWS: recorded behavior only — nothing in the SSM Smithy model describes guest package state; the requirement is the package manager's own documented exit-code contract, exercised through SendCommand(DocumentName='AWS-RunShellScript'). yum/dnf `check-update` exits 100 when updates matching the filter are available, 0 when none are, and non-zero-other on error; with `--security` the filter is security advisories. So on a host launched from a DEPRECATED Amazon Linux 2 build, which by definition is behind the current AL2 AMI, `yum -q check-update --security` must exit 100, `yum -q updateinfo list security` must list at least one advisory, and that advisory count must be strictly greater than the count on a host launched from the AMI named by the SSM public parameter /aws/service/ami-amazon-linux-latest/amzn2-ami-hvm-x86_64-gp2 in the same subnet. Both guests must report OS 'amzn-2' from /etc/os-release.
Emulator: the Run Command invocation itself succeeds (Status 'Success', ResponseCode 0) and the OS marker reads amzn-2, but the deprecated-build guest reports CU-RC '0' — `yum check-update --security` claims nothing is pending. The guest's yum state is a fixed, up-to-date snapshot that is the same whichever ImageId the instance was launched from; the deprecated AMI carries no backlog of security advisories.
Why: a client doing patch/vulnerability assessment through Run Command — the standard way to scan a fleet before AWS-RunPatchBaseline — reads 'no security updates pending' from every host regardless of how stale its image is. Agent-side exit-code branching (`check-update; if [ $? -eq 100 ]; then patch; fi`) never takes the patch branch, so a scan that must flag a deprecated image silently reports the fleet clean, and the deprecated-vs-current comparison a scanner is built on returns equal counts.
Fix: the in-guest package-manager model behind AWS-RunShellScript execution — the guest image/package state must be derived from the launching AMI (a deprecated AL2 build carrying a non-empty security-advisory backlog relative to the current one), and the yum shim must honour the exit-code contract (100 when the `--security` filter matches at least one advisory, 0 only when it matches none) and make `yum updateinfo list security` enumerate those advisories. It belongs in the guest-execution/AMI state, not in the SendCommand handler's validation or serializer.

Cause 2 of 2 — the Windows/Linux managed-node fleet lifecycle makes no observable progress; the check is killed with no phase ever completing.
Failing check: ec2__ssm.e2e-count-windows-server-managed-nodes-lifecycle
AWS: recorded behavior only — the check deploys a four-node CloudFormation fleet (one node per role: Windows Server 2022, Windows Server 2016, Ubuntu 22.04 and one more), waits for every node's SSM agent to report PingStatus 'Online' via DescribeInstanceInformation, requires SSM's own platform predicate to count exactly the Windows Server 2022 node and not the Windows Server 2016 node nor the Ubuntu 22.04 node whose PlatformVersion also contains "22", then requires that terminating every node empties both the count and the managed-node list and that destroying the stack fully releases it. The check documents measured AWS timings: a terminated node leaves DescribeInstanceInformation within ~21 s and its inventory record reads 'Terminated' within ~31 s.
Emulator: the check is terminated with 'Check timed out after 60.0s' and its phase journal — registered first precisely so it prints even after a timeout — emits nothing, so not one of the four declared phases (deploy, solve, cleanup, destroy) completed. No stack reached CREATE_COMPLETE, no node registered, and no assertion about the platform predicate was ever reached. Hypothesis: the four-node stack never settles, or agent registration for the Windows nodes never happens, so the deploy phase blocks; the suite's per-check budget was not lifted, so the symptom surfaces as a bare 60 s kill rather than the check's own 900 s registration deadline.
Why: a client deploying a mixed Windows/Linux managed-node fleet through CloudFormation and then driving it through SSM gets no usable fleet at all — the whole deploy/solve/cleanup/destroy lifecycle for this estate is unreachable, so the Windows-platform node count and the termination-propagation behaviour behind it cannot be relied on.
Fix: the CloudFormation-driven EC2 instance + SSM agent registration path for a multi-platform node fleet and SSM's platform predicate over PlatformName/PlatformVersion; the per-check time budget for this check should also be lifted as its sibling long-deadline ec2__ssm checks are, so the real divergence is reported instead of a bare kill.

Traces: the two failing check ids in trace_ids.

## Evidence
Cause 1 — ec2__ssm.vscan-deprecated-ami-guest-has-more-pending-security-updates-than-the-current-ami
  probe sent through SendCommand(DocumentName='AWS-RunShellScript'):
    yum -q check-update --security >/tmp/… 2>&1; echo "CU-RC $?"
    printf 'SEC-ADVISORIES %s\n' "$(yum -q updateinfo list security 2>/dev/null | wc -l)"
    printf 'OS %s\n' "$(. /etc/os-release; echo $ID-$VERSION_ID)"
  expected on the deprecated-AL2 host: CU-RC 100, SEC-ADVISORIES > 0, and SEC-ADVISORIES(old) > SEC-ADVISORIES(new) where 'new' is launched from the AMI in /aws/service/ami-amazon-linux-latest/amzn2-ami-hvm-x86_64-gp2.
  actual: invocation Status 'Success', ResponseCode 0, OS 'amzn-2', but
    AssertionError: `yum check-update --security` exits 100 exactly when security updates are pending; on the deprecated build it exited '0'
  i.e. the guest reports the same, fully-patched security state for a deprecated AMI as for the current one. (The concrete AMI ids and instance ids are per-run values; the requirement is the exit code and the strict ordering of advisory counts.)

Cause 2 — ec2__ssm.e2e-count-windows-server-managed-nodes-lifecycle
  expected: deploy a four-node fleet (CREATE_COMPLETE with one Output per role, every id matching i-*), every node's SSM PingStatus 'Online' within the check's 900 s registration deadline, SSM's platform predicate counting exactly the Windows Server 2022 node, then termination emptying the count and the managed-node list within ~300 s and the stack destroy releasing it.
  actual: Error: Check timed out after 60.0s — and the cleanup-registered phase journal printed nothing, so none of the phases (deploy, solve, cleanup, destroy) produced a result. No Output set, no registration, no platform count observed.

## Steps to Reproduce
Cause 1:
1. Boot the emulator. Create a VPC/subnet/security group and an instance profile carrying arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore.
2. Resolve two AMIs: a DEPRECATED Amazon Linux 2 build via DescribeImages (name glob 'amzn2-ami-hvm-2.0.*-x86_64-gp2', an older deprecated entry) and the current one via GetParameter(Name='/aws/service/ami-amazon-linux-latest/amzn2-ami-hvm-x86_64-gp2').
3. RunInstances one t3.micro from each AMI into the same subnet with that profile; wait for DescribeInstanceInformation PingStatus 'Online' for both.
4. On each host, SendCommand(DocumentName='AWS-RunShellScript', Parameters={'commands': ['yum -q check-update --security >/tmp/cu 2>&1; echo "CU-RC $?"', 'printf \'SEC-ADVISORIES %s\\n\' "$(yum -q updateinfo list security 2>/dev/null | wc -l)"', 'printf \'OS %s\\n\' "$(. /etc/os-release; echo $ID-$VERSION_ID)"']}) and read StandardOutputContent from GetCommandInvocation.
   Observed: CU-RC 0 on the deprecated host. Expected: CU-RC 100, a non-zero SEC-ADVISORIES count, and that count strictly greater than the current host's.

Cause 2:
1. Boot the emulator. CreateStack with the four-node Windows/Linux managed-node fleet template (deployments/w22n-managed-node-fleet/template.json in the check), which exports one instance id per role.
2. Wait for CREATE_COMPLETE and read the Outputs; then poll DescribeInstanceInformation until all four nodes report PingStatus 'Online'.
   Observed: nothing completes — the check is killed at 60 s with no phase result. Expected: the stack reaches CREATE_COMPLETE with four i-* Outputs and every agent registers, then SSM's Windows-Server-2022 platform predicate counts exactly one node, TerminateInstances empties the count and the managed-node list, and DeleteStack releases the estate.
