// SPDX-License-Identifier: CC0-1.0

//! What one instance's GUEST sees of the INSTANCE STORE its instance type comes with — the local
//! devices of the host it is on, as the kernel inside it presents them.
//!
//! # Why a guest needs this
//!
//! "Some Amazon EC2 instance types come with local instance store volumes" and "the data on an
//! instance store volume persists only during the life of the associated instance" (EC2 User
//! Guide, "Amazon EC2 instance store"): the whole reason a client pays for a type with one is
//! the local device, and the whole reason it has to be told apart from an attached volume is that
//! its bytes do not survive the instance. A client that cannot find those devices inside the
//! machine cannot put a filesystem on them, cannot tell ephemeral storage from durable storage,
//! and cannot find one of them by the serial its own inventory recorded — however faithfully
//! `DescribeInstanceTypes` reports that the type has them.
//!
//! # One derivation, two readers
//!
//! The devices here are read off the ONE record of an instance type's local storage this crate
//! holds ([`super::InstanceStorageFacts`], which `DescribeInstanceTypes` reports from): how many
//! devices the type has, how large each one is, and whether they are presented as NVMe ones. So
//! the guest's own `lsblk` and `DescribeInstanceTypes` cannot disagree about one machine's local
//! store, and a type with none has no such device in its guest.
//!
//! What the kernel NAMES those devices is the same question an attached volume's name is
//! ([`super::guest_block_devices::guest_device_node`]): an NVMe instance store is a namespace of
//! the NVMe driver (`/dev/nvme<N>n1`), enumerated after the volumes the same driver presents on a
//! machine built on the Nitro System — while on a machine whose volumes the Xen front-end
//! presents, the EBS root keeps its `/dev/xvd*` name and the NVMe namespaces are the local
//! devices alone. A local store the NVMe driver does not present is the device AWS maps that
//! store at, which the Xen front-end renames the way it renames any `/dev/sd*`.
//!
//! # Where the bytes live
//!
//! The bytes a guest writes through one of these devices are the INSTANCE's, not a volume's
//! ([`super::InstanceRecord::instance_store_data`]): they outlive a reboot, which is the same
//! machine coming up again, and they are gone when the instance stops — "the data on an instance
//! store volume is lost when the instance is stopped, hibernated or terminated"
//! ([`super::ComAmazonawsEc2Amazonec2State::begin_instance_stop_for`] is where that happens, the
//! one writer of a stop). Nothing here opens a device or reaches a host path: the bytes are the
//! same sparse blocks a volume's are ([`super::volume_data`]).

use super::guest_block_devices::{GuestBlockDevice, GuestDeviceKind};
use super::InstanceStorageFacts;

/// The model an instance-store device presents when the NVMe driver presents it: the model string
/// of an Amazon EC2 NVMe Instance Storage device, which the EC2 User Guide's own
/// `lsblk`/`nvme id-ctrl` output shows ("SSD instance store volumes").
pub const INSTANCE_STORE_MODEL: &str = "Amazon EC2 NVMe Instance Storage";

/// What the stable link of such a device is named: the model above with the device's serial after
/// it, the way the link of an EBS NVMe device is named
/// ([`super::guest_disk_io::EBS_NVME_LINK_PREFIX`]) — with the model's blanks written as `_`, as
/// the kernel writes them.
pub const INSTANCE_STORE_NVME_LINK_PREFIX: &str = "nvme-Amazon_EC2_NVMe_Instance_Storage_";

/// What the VIRTUAL NAME of one of these devices begins with: "the virtual device name
/// (`ephemeralN`)" (`BlockDeviceMapping$VirtualName`), which is the name AWS knows an
/// instance-store device by and the name a block device mapping names one at.
pub const VIRTUAL_NAME_PREFIX: &str = "ephemeral";

/// What the SERIAL of one of these devices begins with: the serial an Amazon EC2 NVMe instance
/// store device presents, which begins with the vendor's own `AWS`.
const SERIAL_PREFIX: &str = "AWS";

/// How many digits follow that prefix, and how many of them are the device's own position among
/// the machine's local devices — written as the two hexadecimal digits the format below carries.
///
/// DERIVED: no EC2 API publishes the serial of an instance-store device, so it is computed from
/// the two facts that identify the device — the instance it is local to and its position among
/// that instance's local devices — which is what makes it stable across the instance's reboots,
/// unique per device and unique per instance. Nothing of a request reaches it.
const SERIAL_DIGITS: usize = 17;
const SERIAL_ORDINAL_DIGITS: usize = 2;

/// How many positions those two digits write, which is what a machine with more local devices
/// than that wraps at ([`MAX_LOCAL_DEVICES`] is far below it, so no machine of this emulator
/// does).
const SERIAL_ORDINAL_FORMS: usize = 256;

/// The unit a device's published size is stated in: `DiskInfo$SizeInGB` is a size in GB, the
/// decimal gigabyte the storage a device reports is stated in — which is why a device a client
/// was sold as 475 GB measures 442 GiB inside the guest.
const GB_BYTES: i64 = 1_000_000_000;

/// How many local devices one machine's guest is presented with.
///
/// A capacity bound rather than an AWS limit: each device is published with its own files in the
/// machine's tree ([`super::guest_block_devices::published_block_device_files`]), so the cost of
/// that seed is bounded here rather than by whatever count a record carries. It sits above the
/// devices of every instance type this emulator offers, so no machine a launch can mint is held
/// to it.
pub const MAX_LOCAL_DEVICES: i32 = 64;

/// How many of them a store the NVMe driver does NOT present can be: the devices AWS maps such a
/// store at are `/dev/sdb` onwards ([`mapped_device_name`]), so the names run out at `/dev/sdy`
/// — and a device with no name of its own is not a device the guest can address at all. No
/// instance type this emulator offers has a store that large.
const MAX_MAPPED_LOCAL_DEVICES: i32 = (LAST_MAPPED_LETTER - FIRST_MAPPED_LETTER + 1) as i32;

/// The letters those names run between: `b` — `/dev/sda` being the root device's own name — and
/// `y`, the last the EC2 User Guide's own device-name table carries.
const FIRST_MAPPED_LETTER: u8 = b'b';
const LAST_MAPPED_LETTER: u8 = b'y';

/// The VIRTUAL NAME the device at `ordinal` among a machine's local devices is known by:
/// `ephemeral0` for the first of them.
#[must_use]
pub fn virtual_name(ordinal: usize) -> String {
    format!("{VIRTUAL_NAME_PREFIX}{ordinal}")
}

/// Whether `named` is the virtual name of a local device rather than a volume id, which is what
/// tells the two kinds of device bytes apart wherever they are keyed together
/// ([`GuestBlockDevice::data_key`]).
#[must_use]
pub fn names_a_local_device(named: &str) -> bool {
    named
        .strip_prefix(VIRTUAL_NAME_PREFIX)
        .is_some_and(|ordinal| !ordinal.is_empty() && ordinal.chars().all(char::is_numeric))
}

/// The SERIAL the device at `ordinal` of the instance `instance_id` names presents.
///
/// The instance's own hexadecimal digits, with the device's position among the instance's local
/// devices after them, under the vendor prefix every such serial carries
/// ([`SERIAL_DIGITS`] states why it is derived and what that makes it).
#[must_use]
pub fn device_serial(instance_id: &str, ordinal: usize) -> String {
    let digits: String = instance_id
        .chars()
        .filter(char::is_ascii_hexdigit)
        .map(|digit| digit.to_ascii_uppercase())
        .collect();
    let kept = SERIAL_DIGITS.saturating_sub(SERIAL_ORDINAL_DIGITS);
    // The LAST digits of the id, which are the ones that differ between two instances of one
    // account, left-padded for an id shorter than that.
    let mut tail: String = digits
        .chars()
        .rev()
        .take(kept)
        .collect::<Vec<char>>()
        .into_iter()
        .rev()
        .collect();
    while tail.len() < kept {
        tail.insert(0, '0');
    }
    let ordinal = ordinal % SERIAL_ORDINAL_FORMS;
    format!("{SERIAL_PREFIX}{tail}{ordinal:02X}")
}

/// The name the KERNEL inside the guest gives the local device at `ordinal`, on a machine whose
/// guest already holds `volumes` devices presented by the NVMe driver.
///
/// An NVMe instance store is a namespace of that driver, so it is named in the same sequence the
/// volumes it presents are: after them on a machine built on the Nitro System, where the volumes
/// are NVMe devices too, and from the first namespace on a machine whose volumes the Xen
/// front-end presents instead. A store the NVMe driver does not present is the device AWS maps
/// the store at — `/dev/sdb` for the first of them — which the Xen front-end renames the way it
/// renames any `/dev/sd*` ([`super::guest_block_devices::guest_device_node`]).
#[must_use]
pub fn local_device_node(ordinal: usize, volumes: usize, nvme: bool) -> Option<String> {
    if nvme {
        return Some(format!("nvme{}n1", volumes.saturating_add(ordinal)));
    }
    Some(super::guest_block_devices::guest_device_node(
        &mapped_device_name(ordinal)?,
        0,
        false,
    ))
}

/// The device AWS maps the local device at `ordinal` at, for a store the NVMe driver does not
/// present: "`/dev/sdb`" onwards, the names the EC2 User Guide's own device-name table gives an
/// instance store ("Device names for volumes on Linux instances").
///
/// `None` past the last of those names ([`MAX_MAPPED_LOCAL_DEVICES`]): a device the table cannot
/// name is one the guest cannot address, so it is not presented at all rather than presented
/// under a name another device already holds.
fn mapped_device_name(ordinal: usize) -> Option<String> {
    let letter = u8::try_from(ordinal)
        .ok()
        .map(|ordinal| FIRST_MAPPED_LETTER.saturating_add(ordinal))
        .filter(|letter| *letter <= LAST_MAPPED_LETTER)?;
    Some(format!("/dev/sd{}", char::from(letter)))
}

/// The LOCAL devices the guest of the instance `instance_id` names has, as the kernel inside it
/// presents them — empty for an instance type with no instance store at all.
///
/// `volumes` is how many devices of that guest the NVMe driver already presents, which is what
/// the namespaces here are numbered after ([`local_device_node`]); `nitro` says whether the
/// machine's volumes are NVMe devices themselves.
#[must_use]
pub fn local_devices(
    instance_id: &str,
    storage: Option<&InstanceStorageFacts>,
    volumes: usize,
    nitro: bool,
) -> Vec<GuestBlockDevice> {
    let Some(storage) = storage else {
        return Vec::new();
    };
    // How many of the type's devices the guest is presented with: its own published count, and
    // never more than this emulator presents ([`MAX_LOCAL_DEVICES`]) or than the names of a
    // store the NVMe driver does not present can express ([`MAX_MAPPED_LOCAL_DEVICES`]).
    let presentable = if storage.nvme {
        MAX_LOCAL_DEVICES
    } else {
        MAX_MAPPED_LOCAL_DEVICES
    };
    let count = storage.disk_count.clamp(0, presentable);
    let bytes = storage.disk_size_gb.saturating_mul(GB_BYTES);
    // The volumes the NVMe driver presents are the ones a namespace here is numbered after: on a
    // machine whose volumes the Xen front-end presents, none of them is.
    let presented = if nitro { volumes } else { 0 };
    (0..usize::try_from(count).unwrap_or_default())
        .filter_map(|ordinal| {
            let node = local_device_node(ordinal, presented, storage.nvme)?;
            let major_minor = super::guest_block_devices::guest_device_numbers(
                &node,
                presented.saturating_add(ordinal),
                storage.nvme,
            );
            Some(GuestBlockDevice {
                node,
                device_name: virtual_name(ordinal),
                volume_id: String::new(),
                size_gib: 0,
                iops: None,
                root: false,
                major_minor,
                kind: GuestDeviceKind::InstanceStore {
                    nvme: storage.nvme,
                    serial: device_serial(instance_id, ordinal),
                    bytes,
                },
            })
        })
        .collect()
}

impl super::ComAmazonawsEc2Amazonec2State {
    /// The ATTACHMENT POINTS the local devices of the instance `instance_id` names occupy, as the
    /// names a request could ask for one of them by: the device node its guest holds, that node's
    /// own path, the `/dev/sd*` name AWS maps such a device at, and the virtual name the device is
    /// known by.
    ///
    /// What they are FOR: a local device is hardware of the machine, so its device is not an
    /// attachment point an EBS volume can be exposed at — "if you attach a volume at a device name
    /// that is already in use, the attachment fails" — and an instance store occupies its names
    /// for as long as the instance runs. Read off the ONE listing of a guest's devices
    /// ([`super::ComAmazonawsEc2Amazonec2State::guest_block_devices`]), so what the attach refuses
    /// and what the guest sees cannot disagree.
    #[must_use]
    pub fn instance_store_attachment_points(
        &self,
        instance_id: &str,
        now: ::std::time::Instant,
    ) -> Vec<String> {
        let Some(instance) = self.instances.get(instance_id) else {
            return Vec::new();
        };
        self.guest_block_devices(instance, now)
            .iter()
            .filter(|device| device.is_instance_store())
            .flat_map(|device| {
                let mut named = vec![
                    device.path(),
                    device.node.clone(),
                    device.device_name.clone(),
                ];
                // A device the Xen front-end presents is the renaming of a `/dev/sd*` name, which
                // is the name a request would ask for it by.
                if let Some(letters) = device.node.strip_prefix("xvd") {
                    named.push(format!("/dev/sd{letters}"));
                }
                named
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The local storage of a type with `count` devices of `gb` each, presented as `nvme` ones.
    fn storage(count: i32, gb: i64, nvme: bool) -> InstanceStorageFacts {
        InstanceStorageFacts {
            total_size_gb: gb.saturating_mul(i64::from(count)),
            disk_count: count,
            disk_size_gb: gb,
            disk_type: "ssd",
            nvme,
            encrypted: nvme,
        }
    }

    /// One row of the table below: the case, the instance type's own local storage, how many
    /// devices the NVMe driver already presents, whether the machine's volumes are NVMe devices,
    /// and the nodes its guest is then to see.
    type DeviceRow = (
        &'static str,
        Option<InstanceStorageFacts>,
        usize,
        bool,
        &'static [&'static str],
    );

    /// RULE: a guest is presented with one device per device of its instance type's own instance
    /// store, under the name the driver presenting it gives it, with that device's size and a
    /// serial of its own — and with none at all for a type that has no store.
    ///
    /// The rows differ along what the rule generalises over: how many devices the store has, how
    /// large they are, whether they are NVMe devices, whether the machine's volumes are NVMe
    /// devices too, and how many volumes the guest already holds.
    #[test]
    fn one_local_device_is_presented_per_device_of_the_types_store() {
        let instance_id = "i-0123456789abcdef0";
        // (case, the store, the volumes already presented, nitro, the nodes the guest sees)
        let rows: [DeviceRow; 6] = [
            (
                "one NVMe device after the machine's one NVMe volume",
                Some(storage(1, 475, true)),
                1,
                true,
                &["nvme1n1"],
            ),
            (
                "four NVMe devices after two NVMe volumes",
                Some(storage(4, 3_750, true)),
                2,
                true,
                &["nvme2n1", "nvme3n1", "nvme4n1", "nvme5n1"],
            ),
            (
                "an NVMe store on a machine whose volumes the Xen front-end presents",
                Some(storage(1, 475, true)),
                1,
                false,
                &["nvme0n1"],
            ),
            (
                "a store the NVMe driver does not present",
                Some(storage(2, 420, false)),
                1,
                false,
                &["xvdb", "xvdc"],
            ),
            (
                "a type whose store this emulator holds nothing about",
                None,
                1,
                true,
                &[],
            ),
            (
                "a store published with no device at all",
                Some(storage(0, 0, true)),
                1,
                true,
                &[],
            ),
        ];        for (case, store, volumes, nitro, nodes) in rows {
            let devices = local_devices(instance_id, store.as_ref(), volumes, nitro);
            let seen: Vec<String> = devices.iter().map(|device| device.node.clone()).collect();
            assert_eq!(
                seen,
                nodes.iter().map(|node| (*node).to_string()).collect::<Vec<String>>(),
                "case {case:?}: expected the nodes {nodes:?}, got {seen:?}"
            );
            for (ordinal, device) in devices.iter().enumerate() {
                let store = store.as_ref().expect("a device comes from a store");
                assert_eq!(
                    device.size_bytes(),
                    store.disk_size_gb * GB_BYTES,
                    "case {case:?}: device {ordinal}: expected the published size in GB, got {}",
                    device.size_bytes()
                );
                assert_eq!(
                    device.device_name,
                    virtual_name(ordinal),
                    "case {case:?}: device {ordinal}: expected the virtual name, got {:?}",
                    device.device_name
                );
                assert!(
                    device.is_instance_store() && !device.root,
                    "case {case:?}: device {ordinal}: expected a local device mounted nowhere"
                );
                assert_eq!(
                    device.model(),
                    if store.nvme { INSTANCE_STORE_MODEL } else { "" },
                    "case {case:?}: device {ordinal}: expected the model of its own driver, got \
                     {:?}",
                    device.model()
                );
                assert_eq!(
                    device.data_key(),
                    virtual_name(ordinal),
                    "case {case:?}: device {ordinal}: expected the bytes to be the instance's"
                );
            }
        }
        // A store the mapped names cannot all express is presented up to the last name the EC2
        // device-name table carries: a device with no name of its own is one the guest cannot
        // address, and no two devices may answer to one name.
        let many = local_devices(instance_id, Some(&storage(40, 420, false)), 1, false);
        let nodes: ::std::collections::BTreeSet<String> =
            many.iter().map(|device| device.node.clone()).collect();
        assert_eq!(
            (many.len(), nodes.len()),
            (
                usize::try_from(MAX_MAPPED_LOCAL_DEVICES).unwrap_or_default(),
                usize::try_from(MAX_MAPPED_LOCAL_DEVICES).unwrap_or_default()
            ),
            "case \"a store larger than the names can express\": expected one device per name the \
             table carries, got {nodes:?}"
        );
    }

    /// RULE: the serial a local device presents identifies that device — it carries the vendor
    /// prefix every such serial does, it is the same across two readings of one device, and no
    /// two devices of one instance or of two instances share one.
    #[test]
    fn each_local_device_presents_a_serial_that_identifies_it() {
        // The rows differ along what the rule generalises over: the id's length and digits, and
        // the device's position among the instance's own.
        let rows = [
            ("the first device of an instance", "i-0123456789abcdef0", 0),
            ("another device of it", "i-0123456789abcdef0", 1),
            ("the last device a machine may have", "i-0123456789abcdef0", 23),
            ("a device of another instance", "i-0fedcba987654321f", 0),
            ("an instance of the short id form", "i-1a2b3c4d", 0),
        ];
        let mut seen: Vec<String> = Vec::new();
        for (case, instance_id, ordinal) in rows {
            let serial = device_serial(instance_id, ordinal);
            assert_eq!(
                serial,
                device_serial(instance_id, ordinal),
                "case {case:?}: expected one serial across two readings, got {serial:?}"
            );
            assert!(
                serial.starts_with(SERIAL_PREFIX)
                    && serial.len() == SERIAL_PREFIX.len() + SERIAL_DIGITS,
                "case {case:?}: expected the form of an EC2 NVMe serial, got {serial:?}"
            );
            assert!(
                !seen.contains(&serial),
                "case {case:?}: expected a serial no other device presents, got {serial:?} \
                 beside {seen:?}"
            );
            seen.push(serial);
        }
    }

    /// RULE: the virtual name of a local device is told from a volume id wherever the bytes of
    /// the two are keyed together.
    #[test]
    fn a_local_devices_virtual_name_is_told_from_a_volume_id() {
        // (case, the key, whether it names a local device)
        let rows = [
            ("the first local device", "ephemeral0", true),
            ("a later one", "ephemeral11", true),
            ("a volume id", "vol-0123456789abcdef0", false),
            ("the prefix with no position after it", "ephemeral", false),
            ("a name only starting like one", "ephemeralx", false),
            ("nothing at all", "", false),
        ];
        for (case, key, expected) in rows {
            assert_eq!(
                names_a_local_device(key),
                expected,
                "case {case:?}: expected {expected} for {key:?}, got {}",
                names_a_local_device(key)
            );
        }
    }
}
