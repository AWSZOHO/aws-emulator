Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2.nvme-instance-store-namespace-is-nvme-while-the-xen-ebs-root-stays-xvd ec2.cpuopts-threads-per-core-one-observed-in-guest
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2.nvme-instance-store-namespace-is-nvme-while-the-xen-ebs-root-stays-xvd|_guest_view#18|AssertionError|assert disks and root.get("pk") and boot, (
Issue-Key: ec2.cpuopts-threads-per-core-one-observed-in-guest|_guest_topology#23|AssertionError|assert not missing, (
Issue-Commit: a49cdab94fc41177458b6e53730040285f53d8d6

# EC2 guest hardware: the instance store's own devices, the root partition and the guest's machine identity are presented

> _Note: this report was filed against the code base at commit `a49cdab94fc41177458b6e53730040285f53d8d6` and describes what now works. The causes of the original five-cause report that are still open were re-filed as
> `issues/things-that-do-not-work/20261115T003554Z-ec2-guest-hardware-data-plane-remaining-causes.md`, which carries their replay keys._

## Operation
RunInstances

## What now works

1. **The instance type's own INSTANCE STORE is a set of block devices of the guest.** A guest is
   presented with one device per device its type publishes (`DescribeInstanceTypes`'
   `InstanceStorageInfo`): under the name the driver presenting it gives it — an NVMe namespace,
   enumerated after the volumes the same driver presents on a machine built on the Nitro System,
   and the device AWS maps the store at on a machine whose volumes the Xen front-end presents —
   reporting the Amazon EC2 NVMe Instance Storage model, a serial of its own and the size the type
   publishes for each device. A type with no store has no such device.

2. **The guest's root filesystem is on a PARTITION of its root device.** `lsblk` reports that
   partition under the disk it is on (with the disk as its `PKNAME` and the partition as what is
   mounted at `/`), `findmnt /` reports the mount the kernel made from it, `df /` names it, and
   `--nodeps` still answers one row per whole disk.

3. **A model is reported only by a device the NVMe driver presents**, so a Xen-presented EBS root
   no longer identifies itself as an NVMe device.

4. **The name a block device mapping asked for leads to the device.** On a machine built on the
   Nitro System the kernel renamed the volume to an NVMe namespace, so `/dev/xvda` and `/dev/sda`
   are the compatibility links onto it that a published image's udev rules publish.

5. **The bytes a guest writes through a local device are the INSTANCE's**: a reboot keeps them, and
   a stop takes them, while the bytes on an attached volume are kept either way. The device a local
   store is presented at is not an attachment point an EBS volume can be exposed at.

6. **A guest reports the machine it runs on**: `uname` (every field), `arch` and
   `getconf LONG_BIT` answer out of the instance's own architecture, under the kernel's name for
   that instruction set (`arm64` is `aarch64` to a kernel).

7. **A guest holds the directories of its own search path**, so a program installed into
   `/usr/local/bin` is created there.

The shared POSIX shell session gained the two utilities a script reads a row of values back
through: `set [--] [argument…]` sets the positional parameters and `shift [n]` drops them.

## Where it lives

* `services/service-com-amazonaws-ec2-amazonec2/src/state/guest_instance_store.rs` — the local
  devices of a type, their virtual names, serials and the attachment points they occupy.
* `.../src/state/guest_block_devices.rs` — what a device IS (an EBS volume, a local device, a
  partition) and what each reports.
* `.../src/state/guest_uname.rs` — the machine, kernel and word size a guest reports.
* `.../src/state/guest_console.rs`, `guest_disk_io.rs`, `guest_mounts.rs`, `guest_filesystem.rs`,
  `instances_and_filters.rs`, `store.rs` — the one listing of a guest's devices, the links and
  bytes of one, the root filesystem's mount, and where a local device's bytes live.
* Tests: `.../tests/all/guest_instance_store_devices.rs`, beside the unit tests of each module
  above.
