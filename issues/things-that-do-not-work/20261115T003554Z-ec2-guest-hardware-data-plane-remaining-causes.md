Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.ec2-instance-store-bytes-vanish-across-stop-start-while-ebs-bytes-persist ec2.nvme-instance-store-guest-device-path-rejected-as-an-ebs-attachment-point ec2.nvme-instance-store-serial-to-device-mapping-and-data-survive-a-reboot ec2.cpuopts-topology-survives-a-stop-start-cycle ec2.arm64-t4g-micro-guest-reports-aarch64 ec2.arm64-x86-64-binary-execution-in-the-guest-rejected ec2.arm64-x86-64-payload-runs-on-t3-micro-and-is-rejected-on-t4g-micro ec2.secip-hot-attached-second-eni-appears-in-the-guest-as-a-new-interface-with-its-own-address ec2.hibernate-guest-process-and-its-in-memory-value-survive-the-resume
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.ec2-instance-store-bytes-vanish-across-stop-start-while-ebs-bytes-persist|_run_guest#30|AssertionError|assert inv["Status"] == "Success", (
Issue-Key: ec2.nvme-instance-store-guest-device-path-rejected-as-an-ebs-attachment-point|_guest_view#15|AssertionError|assert disks and root.get("pk") and boot, (
Issue-Key: ec2.nvme-instance-store-serial-to-device-mapping-and-data-survive-a-reboot|_guest_view#20|AssertionError|assert disks and root.get("pk") and boot, (
Issue-Key: ec2.cpuopts-topology-survives-a-stop-start-cycle|_guest_topology#20|AssertionError|assert not missing, (
Issue-Key: ec2.arm64-t4g-micro-guest-reports-aarch64|run#23|AssertionError|assert _marker(out, "GUEST-UNAME-M") == "aarch64", (
Issue-Key: ec2.arm64-x86-64-binary-execution-in-the-guest-rejected|run#20|AssertionError|assert inv["Status"] == "Success", (
Issue-Key: ec2.arm64-x86-64-payload-runs-on-t3-micro-and-is-rejected-on-t4g-micro|run#23|AssertionError|assert inv["Status"] == "Success", (
Issue-Key: ec2.secip-hot-attached-second-eni-appears-in-the-guest-as-a-new-interface-with-its-own-address|run#28|AssertionError|assert before["sif"] == "none", (
Issue-Key: ec2.hibernate-guest-process-and-its-in-memory-value-survive-the-resume|_run_guest#29|AssertionError|assert inv["Status"] == "Success", (
Issue-Commit: a49cdab94fc41177458b6e53730040285f53d8d6

# EC2 guest data plane: no filesystem on a device, no ELF objects or loader, no guest interface inventory, no hibernated memory, and an agent that does not come back after a stop/start

> _These are the causes of `20261115T003554Z-ec2-guest-hardware-is-not-presented-instance-store.md`
> that are still open. What that report asked for and now works — the instance store's own devices,
> the root partition and its mount, the compatibility links of an NVMe-presented volume, the
> machine a guest reports and the lifetime of the bytes on a local device — is recorded in
> `issues/things-that-now-work/20261115T003554Z-ec2-guest-hardware-is-not-presented-instance-store.md`.
> Each cause below is what the probes of those checks reach NEXT, with the capability it needs._

## Operation
RunInstances

## Description

Cause 1 of 5: a guest cannot MAKE a filesystem on one of its devices or MOUNT it.
AWS: the documented way to use an instance-store device or an attached volume is `mkfs.ext4` on the
device and `mount` of it at a directory, after which a file written under that directory is on that
device — and a file written on an instance-store device is gone after a stop while one on an EBS
device is not.
Emulator: the guest has no `mkfs`, so the two-filesystem provisioning probe ends
`rc=127 'sh: mkfs.ext4: command not found'`, and nothing mounts a device into the guest's tree. The
devices themselves are now presented, and raw block I/O through them already lands on the volume or
on the instance ([`guest_disk_io`], `guest_instance_store`); what is missing is a FILESYSTEM on a
device and a mount of it.
Why: a client provisions storage before it uses it, so a device it cannot put a filesystem on is a
device it cannot use for the thing it was attached for.
Fix: a filesystem created on a device and mounted into the guest's own tree, whose files live with
that device's bytes.
Traces: ec2.ec2-instance-store-bytes-vanish-across-stop-start-while-ebs-bytes-persist;
ec2.nvme-instance-store-serial-to-device-mapping-and-data-survive-a-reboot.

Cause 2 of 5: the SSM agent of an instance does not come back Online after a stop/start.
AWS: an instance started again is a managed node again, so `DescribeInstanceInformation` reports it
`Online` and Run Command can send it a document.
Emulator: the check that reads the guest's CPU topology a second time waits for
`i-…` to come `Online` after the start and times out — the topology itself is published correctly
(the first of that check's two readings passes), so what fails is the node's registration after a
start.
Why: every probe of a machine after a stop/start goes through Run Command, so a node that never
comes back makes the whole second half of such a check unreachable.
Fix: the managed-node projection of an instance that was started again
(`services/service-com-amazonaws-ssm-amazonssm/src/state/node_registration.rs`).
Traces: ec2.cpuopts-topology-survives-a-stop-start-cycle.

Cause 3 of 5: a guest holds no ELF objects, so neither its own `/bin/sh` nor a payload a client
writes has an architecture, and no loader refuses a foreign one.
AWS: the kernel on a t4g.micro reports `aarch64` (which this emulator now answers), its own
`/bin/sh` is an `EM_AARCH64` object, an x86-64 ELF payload written into the guest keeps its size and
digest, and the loader refuses to execute it there while the same payload runs on a t3.micro.
Emulator: the guest reports its machine, and the next assertions fail: the ELF header of `/bin/sh`
is empty, and a payload decoded into a file reads back as zero bytes
(`GUEST-SHA e3b0c44…` is the digest of nothing), so the architecture boundary is never exercised.
Why: a build pipeline cannot tell whether what it shipped can run on the machine it ships to.
Fix: a guest whose files can hold BYTES rather than text, the ELF objects of its own image, and a
loader that refuses an object of another architecture.
Traces: ec2.arm64-t4g-micro-guest-reports-aarch64;
ec2.arm64-x86-64-binary-execution-in-the-guest-rejected;
ec2.arm64-x86-64-payload-runs-on-t3-micro-and-is-rejected-on-t4g-micro.

Cause 4 of 5: a guest reports no network interfaces, so a hot-attached ENI is not observable.
AWS: `AttachNetworkInterface` on a running instance makes the new interface visible in the guest as
an additional NIC with its own MAC and private address, distinguishable from the primary one.
Emulator: the guest publishes no `/sys/class/net` tree and has no `ip`/`ifconfig` program, so the
probe reports an empty interface set both before and after the attach; its own NIC-reading
assignment is also a form the shared shell session does not resolve
(`sh: this assignment is not performed`).
Why: multi-homed workloads cannot configure the interface they just attached.
Fix: the guest's interface inventory, read off the instance's own attached interfaces, beside the
expansion form the probe's script uses.
Traces: ec2.secip-hot-attached-second-eni-appears-in-the-guest-as-a-new-interface-with-its-own-address.

Cause 5 of 5: hibernation does not preserve guest memory, and a guest has no process that outlives
the script that started it.
AWS: `StopInstances` with `Hibernate=true` writes RAM to the encrypted root volume, and the resume
restores the running process and its in-memory value, whereas a plain stop does not.
Emulator: the probe's holder script can now be created (a guest holds the directories of its own
search path) and fails on the shell's `$$`; nothing keeps a process of a guest across runs, and the
hibernating stop writes no memory image the start restores.
Why: hibernation's entire value is that the process and its memory survive.
Fix: a process of a guest that outlives the run that started it, and the memory image a hibernating
stop writes and a start restores
(`services/service-com-amazonaws-ec2-amazonec2/src/state/instance_hibernation.rs`).
Traces: ec2.hibernate-guest-process-and-its-in-memory-value-survive-the-resume.

## Evidence

Cause 1 — Actual: `provisioning the two filesystems: the guest script was 'Failed'; rc=127
stdout='' stderr='sh: mkfs.ext4: command not found'`.

Cause 2 — Actual: `TimeoutError: the SSM agent on i-… coming Online: the run budget ended first`.

Cause 3 — Actual: `the guest's own /bin/sh must be an EM_AARCH64 (183) object for the kernel to have
executed it; its ELF header says e_machine=''`, and `GUEST-SIZE 0` for a payload written into the
guest.

Cause 4 — Actual: `the guest's NIC view BEFORE the attach: the guest script was 'Failed'; rc=1
stderr='sh: this assignment is not performed … sh: PADDR: parameter not set'`.

Cause 5 — Actual: `starting the in-memory holder process: the guest script was 'Failed'; rc=127
stderr='sh: $$: bad substitution'`.

## Steps to Reproduce

Cause 1: RunInstances an instance type with local NVMe instance store plus an EBS root; in the guest
`mkfs.ext4` both devices, mount them, write a file on each, stop/start, mount again and read both.

Cause 2: RunInstances with CpuOptions; read the topology through Run Command; stop and start the
instance, and wait for the node to be `Online` again.

Cause 3: RunInstances a t4g.micro from an arm64 AMI; in the guest read the ELF header of `/bin/sh`,
write an x86-64 ELF payload, check its size and digest, and execute it (expect the loader's
refusal); repeat the payload on a t3.micro (expect success).

Cause 4: RunInstances an instance, CreateNetworkInterface in the same subnet,
AttachNetworkInterface at DeviceIndex 1 on the running instance, and list interfaces, MACs and
addresses in the guest before and after.

Cause 5: RunInstances with HibernationOptions={'Configured': True}; start a process in the guest
holding a known value; StopInstances(Hibernate=True); start the instance and confirm the process and
its value are still there, and that a plain stop/start loses them.
