Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.arm64-t4g-micro-guest-reports-aarch64 ec2.nvme-instance-store-serial-to-device-mapping-and-data-survive-a-reboot ec2.ec2-instance-type-change-is-visible-to-the-guest-and-matches-the-catalog ec2.ec2-stop-start-preserves-root-volume-bytes-and-reassigns-the-public-ip
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.arm64-t4g-micro-guest-reports-aarch64|run#25|AssertionError|assert _marker(out, "GUEST-SH-EMACHINE") == _EM_AARCH64, (
Issue-Key: ec2.nvme-instance-store-serial-to-device-mapping-and-data-survive-a-reboot|_run_guest#35|AssertionError|assert inv["Status"] == "Success", (
Issue-Key: ec2.ec2-instance-type-change-is-visible-to-the-guest-and-matches-the-catalog|_poll_until#27|Timeout|time.sleep(interval_s)
Issue-Key: ec2.ec2-stop-start-preserves-root-volume-bytes-and-reassigns-the-public-ip|_poll_until#25|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 7e70298902675e2a2503670c8c3e549f713027c5

# ec2: the guest an instance presents has no program images and no filesystem tooling, so four guest-observable checks never reach a verdict

> _Note: this report is the GUEST-OBSERVABLE half of
> `issues/things-that-now-work/20261213T234419Z-ec2-5-net-new-causes-guest-bin-sh.md`, re-filed on its
> own when that report's `AttachVolume` cause (a device name outside the EBS device-naming space
> refused with the occupancy refusal's wording) was fixed. These four trace ids and their replay keys
> moved here and are no longer carried there, so none of them is reported as working. The code base
> may have drifted from commit `7e70298902675e2a2503670c8c3e549f713027c5`._

## Operation
RunInstances

## Description
Four causes, all of them the same missing capability: the guest an instance presents has no program
IMAGES and no filesystem tooling, so nothing a check reads off the guest's own files or block devices
is observable. The sibling report
`issues/things-that-do-not-work/20261107T075601Z-ec2-guest-observable-checks-have-no-linux-userland.md`
describes the same family and carries these same trace ids under DIFFERENT replay keys (its keys are
the earlier, further-upstream failures); these four keys are the ones that remain once each check
gets past them.

Cause 1 of 4: an arm64 (t4g) guest's own `/bin/sh` is not an aarch64 ELF object.
AWS: recorded behavior only (no Smithy surface governs guest contents). RunInstances with
InstanceType t4g.micro on the arm64 AL2023 AMI
(/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-arm64) boots a Graviton guest whose
userland binaries are aarch64 ELF objects: the ELF header of /bin/sh carries e_machine = 183
(EM_AARCH64), which is the only way the guest kernel could have executed the shell that produced the
check's own output.
Emulator: the check reads the ELF header of the very /bin/sh that answered it and finds e_machine
empty — `AssertionError: the guest's own /bin/sh must be an EM_AARCH64 (183) object for the kernel to
have executed it; its ELF header says e_machine=''`. Driven through both guest seams
(`run_in_instance_guest` and `AWS-RunShellScript` over Systems Manager), the guest holds no `/bin/sh`
FILE at all: `cat /bin/sh`, `od /bin/sh` and `head -c 20 /bin/sh` each answer `No such file or
directory`, `readelf` and `file` are not programs of the guest, and the guest's own `python3` (which
the Systems Manager guest substrate provides) raises `FileNotFoundError` for the path. Only the `/bin`
and `/usr/bin` DIRECTORIES exist.
Why: a client that selects a Graviton instance type to validate that its own arm64 artifacts run
there gets a host that reports an architecture it cannot actually execute; any
architecture-sensitivity test (the whole point of choosing t4g) is meaningless, and a
cross-architecture regression passes in the emulator and fails on AWS.
Fix: the guest's program images have to EXIST as files whose bytes are a real ELF header for the
machine's advertised architecture. The blocker is below it: the shared guest substrate holds a file's
contents as a Rust `String`
(`services/common/src/posix_shell_volume.rs`, whose `put_file`/`seal_file`/`stored_files` are all
`&str`), and `e_machine = 183` is the byte `0xB7`, which no UTF-8 string can carry — so that volume
has to gain byte-valued files before any ELF header can exist in it, and the Systems Manager guest
substrate's own file bridge (`service-com-amazonaws-ssm-amazonssm`'s `state::guest_python`) has to
read them too.
Traces: ec2.arm64-t4g-micro-guest-reports-aarch64.

Cause 2 of 4: the launched guest's userland has no filesystem tooling, so no block-device scenario can
write bytes.
AWS: recorded behavior only. An AL2023 guest reached through SSM RunCommand can create a filesystem on
an attached NVMe block device (`mkfs.ext4 /dev/nvme1n1`) and write to it; the command document returns
Status `Success` with rc 0.
Emulator: the in-guest script fails with Status `Failed`, rc=127 and stderr
`sh: mkfs.ext4: command not found`. Probing the guest shows `mkfs`, `mkfs.ext4`, `mount`, `umount`,
`blkid` and `e2label` are all `command not found`, while `dd`, `lsblk`, `blockdev`, `df`, `stat`,
`findmnt` and `readlink` are present — so a guest can address a device and copy raw bytes through it,
and can do nothing with a FILESYSTEM on it.
Why: every scenario that proves data durability — instance-store serial-to-device mapping surviving a
reboot, nonce bytes persisting, volume growth becoming usable — is unobservable. A client cannot
validate any storage behavior against the emulator, and an absent program is reported as a guest
script failure rather than as a missing capability.
Fix: a FILESYSTEM that lives on a block device of the guest, and the programs that make and mount one
— a new concern in the EC2 guest layer beside `src/state/guest_block_devices.rs` and
`src/state/guest_disk_io.rs` (which already hold the devices and their bytes). The command grammar is
already shared: `services/common/src/posix_shell_mounts.rs` reads a `mount(8)`/`umount(8)` line for
every service whose data plane a machine mounts, and `services/common/src/posix_shell_volume.rs`'s
`MountedTree`/`MountFacts` is the mount facility the EFS data plane already drives — so what is
missing is the EC2 side: `mkfs`/`mkfs.ext4` writing a filesystem onto the named device, `blkid`
reporting it, `mount` exposing its tree, and the tree persisting in the DEVICE's bytes across a reboot
(and vanishing on a stop, for an instance store).
Traces: ec2.nvme-instance-store-serial-to-device-mapping-and-data-survive-a-reboot.

Cause 3 of 4: the instance-type-change data-plane scenario never reaches a verdict.
AWS: recorded behavior only. StopInstances, ModifyInstanceAttribute(InstanceType) and StartInstances
settle, and the guest then reports the new type's vCPU/memory, matching DescribeInstanceTypes for that
type.
Emulator: the check is killed with `Check timed out after 60.0s`. What it is NOT: the control plane
and the agent path both settle. Driven end to end, `StopInstances` reaches `stopped`,
`ModifyInstanceAttribute(InstanceType)` moves the type, `StartInstances` reaches `running`, the guest
of the restarted instance reports the NEW type's vCPU count (`nproc` answering 4 after a
t3.micro -> t3.xlarge change), the node is reported `Online` again by
`DescribeInstanceInformation` and a Run Command invocation succeeds in the restarted guest — all
inside about ten seconds. So what this check waits on is the guest-OBSERVATION half it shares with
causes 1 and 2: the computed fields the user-data program is expected to write to the console (the
sibling report `20261113T123420Z-ec2-data-plane-a-launched-guest-never-runs.md` records the shape of
that observation).
Why: a client that resizes an instance and waits for it to come back gets a flow that never completes;
a change that AWS makes observable is simply never observable here.
Fix: whatever the guest-observation path these checks poll does not produce — not the stop/modify/start
state machine, which settles.
Traces: ec2.ec2-instance-type-change-is-visible-to-the-guest-and-matches-the-catalog.

Cause 4 of 4: the stop/start root-volume-and-public-IP scenario never reaches a verdict.
AWS: recorded behavior only. A stop/start cycle preserves the bytes on the root EBS volume and assigns
the instance a *new* public IPv4 address (the previous auto-assigned address is released).
Emulator: the check is killed with `Check timed out after 60.0s`. As for cause 3, the control plane
half is correct: a stop releases the auto-assigned address (the stopped instance reports none) and the
start assigns a DIFFERENT one, and the guest answers a script again afterwards. The flow that does not
complete is the guest read-back the check polls.
Why: a client relying on "root volume survives a stop/start, the public IP does not" — the standard
reason to use an Elastic IP — gets no answer from the emulator at all.
Fix: the guest read-back path the scenario uses, which is the same missing capability as causes 1
and 2.
Traces: ec2.ec2-stop-start-preserves-root-volume-bytes-and-reassigns-the-public-ip.

## Evidence
Cause 1 — expected: /bin/sh on a t4g.micro arm64 guest has ELF e_machine = 183 (EM_AARCH64). Actual:
`AssertionError: the guest's own /bin/sh must be an EM_AARCH64 (183) object for the kernel to have
executed it; its ELF header says e_machine=''`. Probed directly: `cat /bin/sh` → rc 1,
`cat: /bin/sh: No such file or directory`; `od -An -tu2 -j18 -N2 /bin/sh` → rc 1, same diagnostic;
`readelf -h /bin/sh` → rc 127, `sh: readelf: command not found`.

Cause 2 — expected: SSM RunCommand `mkfs.ext4 /dev/nvme1n1 && write nonce` returns Status Success,
rc 0. Actual: `the guest script was 'Failed' ('Failed'); rc=127 stdout='' stderr="sh: mkfs.ext4:
command not found\n"`. `mount`, `umount`, `blkid` and `e2label` answer the same way.

Cause 3 — expected: the resize flow completes and the guest's reported vCPU count matches
DescribeInstanceTypes for the new type. Actual: `Check timed out after 60.0s` (no verdict), although
each API step and the guest's own `nproc` answer correctly when driven directly.

Cause 4 — expected: after stop/start the root volume's bytes are unchanged and the public IPv4 address
differs from the pre-stop address. Actual: `Check timed out after 60.0s` (no verdict), although the
address is released on the stop and a different one assigned on the start when driven directly.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite.
2. Cause 1: run `ec2.arm64-t4g-micro-guest-reports-aarch64` — launch t4g.micro from the arm64 AL2023
   AMI parameter and read the ELF header of the guest's /bin/sh through SSM.
3. Cause 2: run `ec2.nvme-instance-store-serial-to-device-mapping-and-data-survive-a-reboot`, or
   simply SendCommand AWS-RunShellScript with `mkfs.ext4 /dev/nvme1n1` and read the invocation's
   Status/rc/stderr.
4. Cause 3: run `ec2.ec2-instance-type-change-is-visible-to-the-guest-and-matches-the-catalog` (stop,
   ModifyInstanceAttribute InstanceType t3.micro -> t3.xlarge, start, read vCPUs in guest).
5. Cause 4: run `ec2.ec2-stop-start-preserves-root-volume-bytes-and-reassigns-the-public-ip` (write
   bytes to the root volume, stop, start, re-read bytes and the public IPv4 address).
