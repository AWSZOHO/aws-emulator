Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.arm64-t4g-micro-guest-reports-aarch64 ec2.nvme-instance-store-guest-device-path-rejected-as-an-ebs-attachment-point ec2.nvme-instance-store-serial-to-device-mapping-and-data-survive-a-reboot ec2.ec2-instance-type-change-is-visible-to-the-guest-and-matches-the-catalog ec2.ec2-stop-start-preserves-root-volume-bytes-and-reassigns-the-public-ip
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.arm64-t4g-micro-guest-reports-aarch64|run#25|AssertionError|assert _marker(out, "GUEST-SH-EMACHINE") == _EM_AARCH64, (
Issue-Key: ec2.nvme-instance-store-guest-device-path-rejected-as-an-ebs-attachment-point|run#27|AssertionError|assert message == (
Issue-Key: ec2.nvme-instance-store-serial-to-device-mapping-and-data-survive-a-reboot|_run_guest#35|AssertionError|assert inv["Status"] == "Success", (
Issue-Key: ec2.ec2-instance-type-change-is-visible-to-the-guest-and-matches-the-catalog|_poll_until#27|Timeout|time.sleep(interval_s)
Issue-Key: ec2.ec2-stop-start-preserves-root-volume-bytes-and-reassigns-the-public-ip|_poll_until#25|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 7e70298902675e2a2503670c8c3e549f713027c5

# ec2: 5 net-new causes — guest /bin/sh is not a real aarch64 ELF object, the guest userland has no mkfs, AttachVolume's non-EBS-device-name refusal is re-worded as an in-use attachment point, and two instance-data-plane scenarios never settle

> _Note: this issue was identified against the code base at commit `7e70298902675e2a2503670c8c3e549f713027c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachVolume

## Description
Five distinct net-new root causes in the ec2 emulator, all grounded in failing behavioral checks that the replay report does not mark ALREADY FILED or OWNED.

Cause 1 of 5: an arm64 (t4g) guest's own /bin/sh is not an aarch64 ELF object.
AWS: recorded behavior only (no Smithy surface governs guest contents). RunInstances with InstanceType t4g.micro on the arm64 AL2023 AMI (/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-arm64) boots a Graviton guest whose userland binaries are aarch64 ELF objects: the ELF header of /bin/sh carries e_machine = 183 (EM_AARCH64), which is the only way the guest kernel could have executed the shell that produced the check's own output.
Emulator: the check reads the ELF header of the very /bin/sh that answered it and finds e_machine empty — `AssertionError: the guest's own /bin/sh must be an EM_AARCH64 (183) object for the kernel to have executed it; its ELF header says e_machine=''`. The file the guest serves at /bin/sh has no ELF header at all, so the "guest" is not executing a real arm64 userland.
Why: a client that selects a Graviton instance type to validate that its own arm64 artifacts run there gets a host that reports an architecture it cannot actually execute; any architecture-sensitivity test (the whole point of choosing t4g) is meaningless, and a cross-architecture regression passes in the emulator and fails on AWS.
Fix: the EC2 guest image/data-plane layer that materialises the root filesystem for an arm64 AMI — it must place real EM_AARCH64 binaries (or at minimum an ELF header consistent with the advertised architecture) rather than a placeholder file.
Traces: ec2.arm64-t4g-micro-guest-reports-aarch64.

Cause 2 of 5: AttachVolume at a non-EBS device name is refused with the wrong message (and the wrong error class).
AWS: Smithy: AttachVolume input members Device (String, required), InstanceId, VolumeId; the ec2Query protocol models no errors on the operation, so the status/code/message are recorded behavior only. The recording shows HTTP 400 with Code `InvalidParameterValue` and message `Value (/dev/nvme1n1) for parameter device is invalid. /dev/nvme1n1 is not a valid EBS device name.` — an NVMe instance-store guest path is not an EBS attachment point (https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/device_naming.html). Fixed text of that message: `Value (` + `) for parameter device is invalid. ` + ` is not a valid EBS device name.`; the variable parts are the request's Device value, substituted twice.
Emulator: the error code is right but the message is `Invalid value '/dev/nvme1n1' for unixDevice. Attachment point /dev/nvme1n1 is already in use` — the wording of a *different* refusal class (attachment point already occupied), re-using the `unixDevice` parameter name and claiming an occupancy conflict that does not exist.
Why: a client that parses or logs the refusal cannot distinguish "this device name is not a valid EBS attachment point" from "that attachment point is taken". The first is a permanent request defect (pick a /dev/xvd* name), the second is retryable after a detach — so a client built on AWS's message retries forever or mis-reports the cause to its operator.
Fix: the AttachVolume handler's Device validation — classify a device name outside the EBS device-naming space as an invalid-parameter-value on `device` and emit AWS's wording, before the attachment-point occupancy check runs.
Traces: ec2.nvme-instance-store-guest-device-path-rejected-as-an-ebs-attachment-point.

Cause 3 of 5: the launched guest's userland has no filesystem tooling, so no block-device scenario can write bytes.
AWS: recorded behavior only. An AL2023 guest reached through SSM RunCommand can create a filesystem on an attached NVMe block device (`mkfs.ext4 /dev/nvme1n1`) and write to it; the command document returns Status `Success` with rc 0.
Emulator: the in-guest script fails with Status `Failed`, rc=127 and stderr `sh: mkfs.ext4: command not found` — the guest root filesystem ships no e2fsprogs (and, given Cause 1, essentially no userland at all).
Why: every scenario that proves data durability — instance-store serial-to-device mapping surviving a reboot, nonce bytes persisting, volume growth becoming usable — is unobservable. A client cannot validate any storage behavior against the emulator, and an absent program is reported as a guest script failure rather than as a missing capability.
Fix: the guest image the EC2 data plane boots — it must provide the standard AL2023 userland (at least the coreutils/e2fsprogs programs the SSM command documents invoke). Related open issue 20261107T075601Z-ec2-guest-observable-checks-have-no-linux-userland.md describes the same family of gap but does not carry this check's replay key.
Traces: ec2.nvme-instance-store-serial-to-device-mapping-and-data-survive-a-reboot.

Cause 4 of 5: the instance-type-change data-plane scenario never reaches a verdict.
AWS: recorded behavior only. StopInstances, ModifyInstanceAttribute(InstanceType) and StartInstances settle, and the guest then reports the new type's vCPU/memory, matching DescribeInstanceTypes for that type.
Emulator: the check is killed with `Check timed out after 60.0s` — no step of the flow (stop, modify, start, guest observation) settles inside the budget, so the emulator reaches no verdict at all for a type change.
Why: a client that resizes an instance and waits for it to come back gets a flow that never completes; a change that AWS makes observable is simply never observable here.
Fix: the stop/modify-instance-attribute/start state machine and the guest-observation path it feeds — whichever step does not progress must settle so the scenario terminates.
Traces: ec2.ec2-instance-type-change-is-visible-to-the-guest-and-matches-the-catalog.

Cause 5 of 5: the stop/start root-volume-and-public-IP scenario never reaches a verdict.
AWS: recorded behavior only. A stop/start cycle preserves the bytes on the root EBS volume and assigns the instance a *new* public IPv4 address (the previous auto-assigned address is released).
Emulator: the check is killed with `Check timed out after 60.0s`; the flow never completes, so neither the byte-preservation nor the public-IP reassignment is ever observed.
Why: a client relying on "root volume survives a stop/start, the public IP does not" — the standard reason to use an Elastic IP — gets no answer from the emulator at all.
Fix: the StopInstances/StartInstances lifecycle and the address-reassignment it triggers, plus the guest read-back path the scenario uses.
Traces: ec2.ec2-stop-start-preserves-root-volume-bytes-and-reassigns-the-public-ip.

## Evidence
Cause 1 — expected: /bin/sh on a t4g.micro arm64 guest has ELF e_machine = 183 (EM_AARCH64). Actual: `AssertionError: the guest's own /bin/sh must be an EM_AARCH64 (183) object for the kernel to have executed it; its ELF header says e_machine=''`.

Cause 2 — AttachVolume(VolumeId=<gp3 volume>, InstanceId=<t3/nitro instance>, Device=/dev/nvme1n1).
  Expected: HTTP 400, Code InvalidParameterValue, Message `Value (/dev/nvme1n1) for parameter device is invalid. /dev/nvme1n1 is not a valid EBS device name.`
  Actual:   Code InvalidParameterValue, Message `Invalid value '/dev/nvme1n1' for unixDevice. Attachment point /dev/nvme1n1 is already in use`
  (fixed text is `Value (...) for parameter device is invalid. ... is not a valid EBS device name.`; the only variable part is the request's Device value, which appears twice.)

Cause 3 — expected: SSM RunCommand `mkfs.ext4 /dev/nvme1n1 && write nonce` returns Status Success, rc 0. Actual: `the guest script was 'Failed' ('Failed'); rc=127 stdout='' stderr="sh: mkfs.ext4: command not found\n"`.

Cause 4 — expected: the resize flow completes and the guest's reported vCPU count matches DescribeInstanceTypes for the new type. Actual: `Check timed out after 60.0s` (no verdict).

Cause 5 — expected: after stop/start the root volume's bytes are unchanged and the public IPv4 address differs from the pre-stop address. Actual: `Check timed out after 60.0s` (no verdict).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. Cause 1: run `ec2.arm64-t4g-micro-guest-reports-aarch64` — launch t4g.micro from the arm64 AL2023 AMI parameter and read the ELF header of the guest's /bin/sh through SSM.
3. Cause 2: create a gp3 volume in the instance's AZ, then call AttachVolume with Device='/dev/nvme1n1' (the guest path of the instance-store namespace) and compare Error.Code and Error.Message to AWS's.
4. Cause 3: run `ec2.nvme-instance-store-serial-to-device-mapping-and-data-survive-a-reboot`, or simply SendCommand AWS-RunShellScript with `mkfs.ext4 /dev/nvme1n1` and read the invocation's Status/rc/stderr.
5. Cause 4: run `ec2.ec2-instance-type-change-is-visible-to-the-guest-and-matches-the-catalog` (stop, ModifyInstanceAttribute InstanceType t3.micro -> t3.xlarge, start, read vCPUs in guest).
6. Cause 5: run `ec2.ec2-stop-start-preserves-root-volume-bytes-and-reassigns-the-public-ip` (write bytes to the root volume, stop, start, re-read bytes and the public IPv4 address).
