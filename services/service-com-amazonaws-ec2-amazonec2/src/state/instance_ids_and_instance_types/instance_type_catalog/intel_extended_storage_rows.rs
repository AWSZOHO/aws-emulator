// SPDX-License-Identifier: CC0-1.0

//! The published rows of the Intel storage optimized family whose local store is the EXTENDED
//! one its `e` names, read through [`super::published_instance_type_facts`] like every other
//! row of the catalog.
//!
//! The same seventh generation Intel part at a sustained 3.2 GHz as the family without that
//! letter, on a host of 192 vCPUs carrying local NVMe devices twice as large: 7,500 GB apiece,
//! sixteen of them on a whole host, so the share a size holds is one device of a fraction of
//! that size at the two narrowest sizes, two devices of 2,500 GB at the `2xlarge`, one whole
//! device at the `3xlarge` and whole devices from there up.
//!
//! What the family publishes that no function of the size yields:
//!
//! * its EBS figures: 312.5 Mbps and 1,250 IOPS per vCPU, which the sizes below the `12xlarge`
//!   publish as a baseline they burst above up to 10,000 Mbps and 40,000 IOPS, and which is
//!   dedicated from that size up — the whole host's own 60,000 Mbps and 240,000 IOPS on the
//!   sizes that hold it.
//! * how many EBS volumes a size holds attached, and whether that limit is the volumes' own:
//!   a virtualized size's volumes are attached to EBS hardware of the type's own, so it
//!   reports the `dedicated` kind — 32 volumes up to the `12xlarge`, then 48, 64 and 128 as
//!   the size grows — while a bare metal size shares its host's ONE pool between every device
//!   it has and reports that pool, 79 attachments on the whole host and 39 on the half of it
//!   the smaller bare metal size holds.
//! * its network bandwidth, which is 25 Gigabit per `6xlarge` of width: a size narrower than
//!   that bursts to those 25 Gigabit from a share below them, so its published column is an
//!   `Up to` and the share under it is the size's own, truncated to the three decimals the
//!   published Gbps columns carry — and from that width the share is the size's own figure: 25,
//!   50 and 75 Gigabit, then the 100 of one network card on the size that holds half the host,
//!   and twice that on the sizes that hold the WHOLE host, which carry two network cards and
//!   report their own whole 200 Gigabit on each of them, a card being the instance's
//!   network adapter rather than a share of it. The published column of ONE card names the
//!   ceiling that card's hardware reaches
//!   rather than the share its instance is given, which from the `12xlarge` up is an `Up to`
//!   where the instance's own column names the figure. The `12xlarge` takes 50 private IPv4
//!   addresses on each of its interfaces rather than the count its step of the size ladder
//!   publishes, and each interface of a size from that width up is given the ENA queues this
//!   generation's adapter hands one ([`super::SEVENTH_GENERATION_INTEL_ENA_QUEUES`]) rather than
//!   the per-vCPU count a narrower size publishes.
//! * the host features each size is offered: On-Demand hibernation up to the memory the
//!   hibernation prerequisites bound an instance at, so the sizes above it are not offered it;
//!   no reboot migration at any size, the local data of an instance store being what such a
//!   migration could not carry over, while a local PTP hardware clock is offered on every size;
//!   ENA Express from the `3xlarge` up, the two narrowest sizes carrying less of the host's
//!   network than its transport needs; the Elastic Fabric Adapter on the two sizes that hold a
//!   whole host; no interface attachment from a secondary network, so no private address at all
//!   is available on one; no change to the number of ENA queues on its adapter; and no copying
//!   of a session's packets under its guest. Its processor runs a hypervisor inside the guest and
//!   the same silicon is offered as a bare metal size, so every virtualized size publishes nested
//!   virtualization AND the compatibility of its guest with that bare metal size as its processor
//!   features, while the bare metal size — running the caller's software with no hypervisor under
//!   it — publishes the first alone;
//!   each bare metal size is offered the legacy BIOS boot mode alone and publishes NO trusted
//!   platform module, the published list of the instance types offered NitroTPM leaving every
//!   bare metal instance out of it. Its cores are taken one at a time at every size, the
//!   published counts of a size being every count up to its own.
//!
//! The figures come from the family's own instance-type specification page (vCPUs, memory, the
//! local devices, the network bandwidth), the "Amazon EBS optimized instance types" table
//! (the four EBS figures per size), "Instance volume limits" (how many volumes a size holds
//! attached and whether that limit is the volumes' own) and the "IP addresses per network
//! interface per instance type" table (the interface and address limits).

use super::*;

/// The size, in GB, of ONE local NVMe device of this family: the extended device its `e`
/// names, twice the one its sibling family carries.
const EXTENDED_LOCAL_DEVICE_GB: i64 = 7_500;

/// The size, in GB, of the device a size whose share of the host's storage is BELOW a whole
/// one holds instead: the `xlarge`'s share, which the `2xlarge` holds two of.
const EXTENDED_PART_DEVICE_GB: i64 = 2_500;

/// And half of that, which the narrowest size holds one of.
const EXTENDED_HALF_PART_DEVICE_GB: i64 = 1_250;

/// The private IPv4 addresses each interface of the `12xlarge` takes: the figure the published
/// "IP addresses per network interface per instance type" table carries for that one size,
/// which is not the count its step of the size ladder gives it.
const TWELVE_XLARGE_IPV4_PER_INTERFACE: i32 = 50;

/// "The network performance" a size whose share of the host is below what it bursts to
/// publishes: that ceiling, as the published column writes it.
const BURST_NETWORK_PERFORMANCE: &str = "Up to 25 Gigabit";

/// The network bandwidth, in Gbps, of the narrowest size whose share of the host is its own
/// rather than a ceiling it bursts to: the `6xlarge`, whose share is exactly what the narrower
/// sizes burst to. Every wider size publishes a multiple of it.
const DEDICATED_SHARE_GBPS: f64 = 25.0;

/// Twice that share: the `12xlarge`'s.
const TWO_SHARES_GBPS: f64 = 50.0;

/// And three times it: the `18xlarge`'s.
const THREE_SHARES_GBPS: f64 = 75.0;

/// The network bandwidth, in Gbps, of ONE network card of the host — the figure the size that
/// holds HALF the host publishes.
const HALF_HOST_GBPS: f64 = 100.0;

/// "The network performance" a size that holds the WHOLE host publishes, as the published column
/// writes it: the 200 Gigabit its two network cards carry together, each of them carrying the
/// [`HALF_HOST_GBPS`] above ([`super::super::MULTI_NETWORK_CARD_TYPES`] names the sizes that have
/// two cards).
const WHOLE_HOST_NETWORK_PERFORMANCE: &str = "200 Gigabit";

/// The published column of ONE network card of the `12xlarge`: a card's column names the ceiling
/// that card's hardware reaches, which this family publishes as an `Up to` from this width up
/// while the instance's own column names the share it is given.
const TWO_SHARES_CARD_PERFORMANCE: &str = "Up to 50 Gigabit";

/// The same column for one card of the `18xlarge`.
const THREE_SHARES_CARD_PERFORMANCE: &str = "Up to 75 Gigabit";

/// And for one card of [`HALF_HOST_GBPS`] — the two sizes that hold half the host, which carry
/// one such card.
const HALF_HOST_CARD_PERFORMANCE: &str = "Up to 100 Gigabit";

/// The network bandwidth, in Gbps, of the WHOLE host: the figure the sizes that hold it publish,
/// and the figure EACH of their two cards carries — a card of a multi-card type is the instance's
/// network adapter rather than a share of it.
const WHOLE_HOST_GBPS: f64 = 200.0;

/// The published column of ONE card of a size that holds the whole host: the ceiling that card
/// reaches, which is the whole instance's figure rather than one card of the host's share of it.
const WHOLE_HOST_CARD_PERFORMANCE: &str = "Up to 200 Gigabit";

/// The ENA queues each interface of a size that holds the WHOLE host is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): twice the count a size that holds half of
/// it publishes, this guest driving both of the host's network cards.
const WHOLE_HOST_ENA_QUEUES: i32 = 2 * SEVENTH_GENERATION_INTEL_ENA_QUEUES;

/// The published hardware facts of the extended-storage Intel family's instance types, one row
/// per type.
pub(super) static INTEL_EXTENDED_STORAGE_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // I7ie — storage optimized on the seventh generation Intel part at a sustained 3.2 GHz,
    // carrying the 7,500 GB local NVMe devices of a 192-vCPU host.
    PublishedInstanceTypeFacts::of("i7ie.large")
        .ebs(625, 2_500, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, EXTENDED_HALF_PART_DEVICE_GB)
        .network(BURST_NETWORK_PERFORMANCE)
        // The share of the host this size sustains under that ceiling, truncated to the three
        // decimals the published Gbps columns carry.
        .network_bandwidth(2.083, DEDICATED_SHARE_GBPS)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(false)
        .hibernation(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i7ie.xlarge")
        .ebs(1_250, 5_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, EXTENDED_PART_DEVICE_GB)
        .network(BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(4.166, DEDICATED_SHARE_GBPS)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(false)
        .hibernation(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i7ie.2xlarge")
        .ebs(2_500, 10_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(2, EXTENDED_PART_DEVICE_GB)
        .network(BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(8.333, DEDICATED_SHARE_GBPS)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .ena_srd(false)
        .hibernation(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i7ie.3xlarge")
        .ebs(3_750, 15_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, EXTENDED_LOCAL_DEVICE_GB)
        .network(BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(12.5, DEDICATED_SHARE_GBPS)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .hibernation(true)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i7ie.6xlarge")
        .ebs(7_500, 30_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(2, EXTENDED_LOCAL_DEVICE_GB)
        .network_bandwidth(DEDICATED_SHARE_GBPS, DEDICATED_SHARE_GBPS)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i7ie.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .instance_store(4, EXTENDED_LOCAL_DEVICE_GB)
        .network_bandwidth(TWO_SHARES_GBPS, TWO_SHARES_GBPS)
        .network_card(TWO_SHARES_CARD_PERFORMANCE)
        .ena_queues(SEVENTH_GENERATION_INTEL_ENA_QUEUES)
        .ipv4_per_interface(TWELVE_XLARGE_IPV4_PER_INTERFACE)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i7ie.18xlarge")
        .ebs(22_500, 90_000, 22_500, 90_000)
        .dedicated_ebs_attachments(48)
        .instance_store(6, EXTENDED_LOCAL_DEVICE_GB)
        .network_bandwidth(THREE_SHARES_GBPS, THREE_SHARES_GBPS)
        .network_card(THREE_SHARES_CARD_PERFORMANCE)
        .ena_queues(SEVENTH_GENERATION_INTEL_ENA_QUEUES)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i7ie.24xlarge")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .instance_store(8, EXTENDED_LOCAL_DEVICE_GB)
        .network_bandwidth(HALF_HOST_GBPS, HALF_HOST_GBPS)
        .network_card(HALF_HOST_CARD_PERFORMANCE)
        .ena_queues(SEVENTH_GENERATION_INTEL_ENA_QUEUES)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i7ie.48xlarge")
        .ebs(60_000, 240_000, 60_000, 240_000)
        .dedicated_ebs_attachments(128)
        .instance_store(16, EXTENDED_LOCAL_DEVICE_GB)
        // The instance's own column names the whole host's 200 Gigabit, and so does EACH of its
        // two cards: a card of a multi-card type carries the instance's network rather than a
        // share of it, and its own column names the ceiling that card reaches.
        .network(WHOLE_HOST_NETWORK_PERFORMANCE)
        .network_bandwidth(WHOLE_HOST_GBPS, WHOLE_HOST_GBPS)
        .network_card(WHOLE_HOST_CARD_PERFORMANCE)
        .ena_queues(WHOLE_HOST_ENA_QUEUES)
        .efa(1)
        .processor_features(NESTED_VIRTUALIZATION_AND_METAL_COMPATIBILITY)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i7ie.metal-24xl")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .shared_ebs_attachments(39)
        .instance_store(8, EXTENDED_LOCAL_DEVICE_GB)
        .network_bandwidth(HALF_HOST_GBPS, HALF_HOST_GBPS)
        .network_card(HALF_HOST_CARD_PERFORMANCE)
        .ena_queues(SEVENTH_GENERATION_INTEL_ENA_QUEUES)
        .ena_srd(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i7ie.metal-48xl")
        .ebs(60_000, 240_000, 60_000, 240_000)
        .shared_ebs_attachments(79)
        .instance_store(16, EXTENDED_LOCAL_DEVICE_GB)
        .network(WHOLE_HOST_NETWORK_PERFORMANCE)
        .network_bandwidth(WHOLE_HOST_GBPS, WHOLE_HOST_GBPS)
        .network_card(WHOLE_HOST_CARD_PERFORMANCE)
        .ena_queues(WHOLE_HOST_ENA_QUEUES)
        .efa(1)
        .ena_srd(true)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .flexible_ena_queues(false)
        .traffic_mirroring(false),
];
