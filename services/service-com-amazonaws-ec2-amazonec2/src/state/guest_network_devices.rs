// SPDX-License-Identifier: CC0-1.0

//! The NETWORK DEVICES one instance's guest presents, materialised from the network interfaces
//! the control plane holds attached to that instance.
//!
//! # Why a guest needs these
//!
//! A network interface has ONE identity that both views of it share: `NetworkInterface$MacAddress`
//! is "the MAC address" of the interface, and it is the address the guest's own kernel presents
//! for the device that interface IS. That is what lets a program inside the machine join the two
//! views — it reads the MAC off the API, scans the devices its kernel publishes for the one
//! carrying it, and so learns which of its devices is which interface of the account. Every
//! bootstrap script that binds a service to one interface, every multi-interface routing setup
//! and every agent that reads its addresses out of the metadata service does exactly that join.
//! A machine whose devices carry MAC addresses nothing of the control plane reports leaves that
//! join impossible: the API names a device the guest has not got.
//!
//! # What is real here
//!
//! Every value is read off the STORED interfaces attached to the instance
//! ([`ComAmazonawsEc2Amazonec2State::guest_network_devices`]): the MAC address the interface
//! record carries and `DescribeNetworkInterfaces` serialises, the private IPv4 addresses that
//! record holds, the device index the attachment names and the subnet and VPC the interface sits
//! in. Nothing is derived from a request and nothing is invented — an instance holding no attached
//! interface presents no device but its loopback, exactly as a machine with no interface would.
//!
//! The files below are what the KERNEL publishes about those devices, sealed into the guest's tree
//! beside the ones it publishes about the machine's processors and block devices
//! ([`super::guest_console::guest_volume`]): readable by a program of the guest, never writable
//! by it.

use super::guest_console::GuestMachine;

/// The directory the kernel publishes one entry per NETWORK device under, which is where a
/// program inside the guest reads a device's own facts from — `/sys/class/net/<device>/address`
/// being the MAC address it presents.
pub const GUEST_NETWORK_CLASS_DIRECTORY: &str = "/sys/class/net";

/// The name of the LOOPBACK device every Linux guest has, and the MAC address it presents: the
/// loopback carries no hardware address, which the kernel publishes as the all-zero one.
///
/// Published on every machine, so a program that scans the devices of its guest sees the same set
/// a real one has — and so the scan has an entry that is NOT one of the account's interfaces to
/// tell them apart from.
pub const GUEST_LOOPBACK_DEVICE: &str = "lo";
const GUEST_LOOPBACK_MAC_ADDRESS: &str = "00:00:00:00:00:00";

/// The MTU the loopback device of these guests carries, as the kernel configures it (65536), and
/// the one an Elastic Network Adapter interface carries inside a VPC: "the maximum transmission
/// unit (MTU) … supports 9001 bytes (jumbo frames)" for traffic within a VPC (Amazon EC2 User
/// Guide, "Network maximum transmission unit (MTU) for your EC2 instance").
pub const GUEST_LOOPBACK_MTU: u32 = 65_536;
pub const GUEST_INTERFACE_MTU: u32 = 9_001;

/// The `operstate` the kernel publishes for a device that is UP, and the one it publishes for the
/// loopback, whose state the driver does not report ("unknown", RFC 2863's `IF_OPER_UNKNOWN`,
/// which is what Linux publishes for a device with no carrier notion).
const GUEST_DEVICE_OPERSTATE_UP: &str = "up";
const GUEST_LOOPBACK_OPERSTATE: &str = "unknown";

/// What the kernel publishes as a MAC address's LENGTH in bytes, which is the width of an Ethernet
/// address.
const GUEST_MAC_ADDRESS_BYTES: u32 = 6;

/// The name the guest's kernel gives the device of the interface attached at `device_index`:
/// `eth<index>`, which is what the machine's own boot log names its first interface
/// ([`super::guest_console`]) and what a program of the guest finds under
/// [`GUEST_NETWORK_CLASS_DIRECTORY`].
#[must_use]
pub fn guest_network_device_name(device_index: i32) -> String {
    format!("eth{}", device_index.max(0))
}

/// One NETWORK DEVICE of one instance's guest: the interface attached to it, under the name the
/// kernel inside the guest gives that interface.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuestNetworkDevice {
    /// The name the kernel gives the device — `eth0`, `eth1` — which is what a program of the
    /// guest reads its facts under ([`guest_network_device_name`]).
    pub name: String,
    /// The MAC address it presents, which is `NetworkInterface$MacAddress` of the interface it
    /// IS: the one identity the control plane and the guest share for one interface.
    pub mac_address: String,
    /// The interface this device is (`NetworkInterface$NetworkInterfaceId`), which the metadata
    /// service publishes beside the device's own addresses.
    pub network_interface_id: String,
    /// The position the attachment holds it at (`NetworkInterfaceAttachment$DeviceIndex`), which
    /// is what the metadata service publishes as the device number.
    pub device_number: i32,
    /// The private IPv4 addresses the interface holds, its PRIMARY one first: what the metadata
    /// service publishes as the device's `local-ipv4s` and what a program inside the guest
    /// configures on it.
    pub addresses: Vec<String>,
    /// The subnet the interface sits in (`NetworkInterface$SubnetId`) and the VPC that subnet
    /// belongs to (`NetworkInterface$VpcId`), each published beside the device.
    pub subnet_id: Option<String>,
    pub vpc_id: Option<String>,
    /// That subnet's own IPv4 block (`Subnet$CidrBlock`), which is the range every address of the
    /// device comes out of — and what a program configuring one needs to know the prefix length
    /// of.
    pub subnet_ipv4_cidr_block: Option<String>,
}

impl GuestNetworkDevice {
    /// The LOOPBACK device of a guest, which every machine has and no interface of the account is.
    #[must_use]
    pub fn loopback() -> Self {
        Self {
            name: GUEST_LOOPBACK_DEVICE.to_string(),
            mac_address: GUEST_LOOPBACK_MAC_ADDRESS.to_string(),
            network_interface_id: String::new(),
            device_number: 0,
            addresses: vec![LOOPBACK_ADDRESS.to_string()],
            subnet_id: None,
            vpc_id: None,
            subnet_ipv4_cidr_block: None,
        }
    }

    /// Whether this device is one of the ACCOUNT's own network interfaces rather than the
    /// machine's loopback — which is what decides whether the metadata service publishes it,
    /// since the categories under `network/interfaces/macs/` are the interfaces of the instance.
    #[must_use]
    pub fn is_network_interface(&self) -> bool {
        !self.network_interface_id.is_empty()
    }
}

/// The address a guest's loopback device answers at, which is the host itself.
const LOOPBACK_ADDRESS: &str = "127.0.0.1";

/// Every file the kernel publishes about `devices`, as `(path, contents)`: per device its MAC
/// address, the width of that address, the state the device is in, its MTU and the index the
/// kernel enumerated it at.
///
/// `address` is the one a program inside the guest joins the two views of an interface on (this
/// module's own docs), and the rest are the facts beside it that a script scanning
/// [`GUEST_NETWORK_CLASS_DIRECTORY`] reads: a device the guest can see is one it can measure.
#[must_use]
pub fn published_network_device_files(devices: &[GuestNetworkDevice]) -> Vec<(String, String)> {
    let mut published = Vec::new();
    for (index, device) in devices.iter().enumerate() {
        let directory = format!("{GUEST_NETWORK_CLASS_DIRECTORY}/{}", device.name);
        let loopback = !device.is_network_interface();
        // The kernel enumerates the loopback FIRST, so a device's index is its position in the
        // listing counted from one.
        let ifindex = index.saturating_add(1);
        published.extend([
            (
                format!("{directory}/address"),
                format!("{}\n", device.mac_address),
            ),
            (
                format!("{directory}/addr_len"),
                format!("{GUEST_MAC_ADDRESS_BYTES}\n"),
            ),
            (
                format!("{directory}/operstate"),
                format!(
                    "{}\n",
                    if loopback {
                        GUEST_LOOPBACK_OPERSTATE
                    } else {
                        GUEST_DEVICE_OPERSTATE_UP
                    }
                ),
            ),
            (
                format!("{directory}/mtu"),
                format!(
                    "{}\n",
                    if loopback {
                        GUEST_LOOPBACK_MTU
                    } else {
                        GUEST_INTERFACE_MTU
                    }
                ),
            ),
            (format!("{directory}/ifindex"), format!("{ifindex}\n")),
        ]);
    }
    published
}

/// The MAC address the guest of `machine` presents for its PRIMARY network interface — the one
/// `DescribeNetworkInterfaces` reports for that interface, so the API and the guest name one
/// device.
///
/// The ONE reading of that question in this crate, so the address the machine's own boot log
/// writes, the one its metadata service publishes at `mac` and the one its kernel publishes under
/// [`GUEST_NETWORK_CLASS_DIRECTORY`] cannot disagree. A machine this store holds no attached
/// interface for presents the loopback's address, which is the only device such a machine has.
#[must_use]
pub fn guest_primary_mac_address(machine: &GuestMachine) -> String {
    machine
        .network_devices
        .iter()
        .find(|device| device.is_network_interface())
        .map_or_else(
            || GUEST_LOOPBACK_MAC_ADDRESS.to_string(),
            |device| device.mac_address.clone(),
        )
}

impl super::ComAmazonawsEc2Amazonec2State {
    /// The NETWORK DEVICES the guest of the instance `instance_id` names presents: its loopback
    /// first, then one device per network interface attached to it, in the order their
    /// attachments hold them (`NetworkInterfaceAttachment$DeviceIndex`), which is the order the
    /// guest's kernel enumerates them in.
    ///
    /// A READ ONLY, off the ONE reading of which interfaces an instance holds
    /// ([`super::ComAmazonawsEc2Amazonec2State::attached_network_interface_records`]), so what
    /// the guest presents and what `DescribeNetworkInterfaces` reports are one set of interfaces
    /// rather than two notions of it. An interface whose attachment has reached `detached` is
    /// not a device of the guest, exactly as it is no longer one of the instance's interfaces.
    #[must_use]
    pub fn guest_network_devices(&self, instance_id: &str) -> Vec<GuestNetworkDevice> {
        let mut attached: Vec<(i32, &crate::ops::types::NetworkInterface)> = self
            .attached_network_interface_records(instance_id)
            .into_iter()
            .map(|interface| {
                let device_index = interface
                    .attachment
                    .as_ref()
                    .and_then(|attachment| attachment.device_index)
                    .unwrap_or_default();
                (device_index, interface)
            })
            .collect();
        attached.sort_by_key(|(device_index, _)| *device_index);
        let mut devices = vec![GuestNetworkDevice::loopback()];
        for (device_index, interface) in attached {
            let Some(mac_address) = interface.mac_address.clone() else {
                // An interface record carrying no MAC address names no device: a guest cannot
                // present a hardware address nothing of the control plane reports.
                continue;
            };
            let network_interface_id = interface
                .network_interface_id
                .clone()
                .unwrap_or_default();
            let subnet_id = interface.subnet_id.clone();
            devices.push(GuestNetworkDevice {
                name: guest_network_device_name(device_index),
                mac_address,
                network_interface_id: network_interface_id.clone(),
                device_number: device_index,
                // The addresses the interface record holds, the primary one FIRST: read through
                // the ONE reading of that question this crate has
                // ([`super::ComAmazonawsEc2Amazonec2State::private_ip_addresses_of_interface`]),
                // so the guest's own listing and the control plane's cannot disagree about which
                // addresses an interface holds or which of them is its primary one.
                addresses: self.private_ip_addresses_of_interface(&network_interface_id),
                subnet_ipv4_cidr_block: subnet_id
                    .as_ref()
                    .and_then(|subnet_id| self.subnets.get(subnet_id))
                    .and_then(|subnet| subnet.cidr_block.clone()),
                subnet_id,
                vpc_id: interface.vpc_id.clone(),
            });
        }
        devices
    }
}
