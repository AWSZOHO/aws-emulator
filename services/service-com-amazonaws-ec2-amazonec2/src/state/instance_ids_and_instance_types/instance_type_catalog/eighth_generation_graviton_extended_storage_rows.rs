// SPDX-License-Identifier: CC0-1.0

//! The published rows of the AWS Graviton storage optimized family whose local store is the
//! EXTENDED one its `e` names, read through [`super::published_instance_type_facts`] like every
//! other row of the catalog.
//!
//! The same AWS Graviton4 host as the storage optimized family without that letter — 192 vCPUs
//! at the sustained frequency every family of the generation reports — carrying local NVMe
//! devices twice as large: 7,500 GB apiece, sixteen of them on a whole host, so the share a size
//! holds is one device of a fraction of that size at the two narrowest sizes, two devices of
//! 2,500 GB at the `2xlarge`, one whole device at the `3xlarge` and whole devices from there up.
//!
//! What the family publishes that no function of the size yields:
//!
//! * its EBS figures: 312.5 Mbps and 1,250 IOPS per vCPU, which the sizes below the `12xlarge`
//!   publish as a baseline they burst above up to 10,000 Mbps and 40,000 IOPS, and which is
//!   dedicated from that size up — the whole host's own 60,000 Mbps and 240,000 IOPS on the sizes
//!   that hold it.
//! * how many EBS volumes a size holds attached, and whether that limit is the volumes' own: a
//!   virtualized size's volumes are attached to EBS hardware of the type's own, so it reports the
//!   `dedicated` kind — 32 volumes up to the `12xlarge`, then 48, 64 and 128 as the size grows —
//!   while a bare metal size shares its host's ONE pool between every device it has and reports
//!   that pool, 79 attachments on the whole host and 39 on the half of it the smaller bare metal
//!   size holds.
//! * its network bandwidth, which is 6.25 Gigabit per `xlarge` of width — the whole host's 300
//!   Gigabit over the 48 `xlarge`s it carries: a size narrower than the `6xlarge` bursts to a
//!   published ceiling of 25 Gigabit from the share it holds under it, so its published column is
//!   an `Up to` — and from that width the share is the size's own figure: 37.5, 75 and 112.5
//!   Gigabit, then the 150 of one network card on the sizes that hold half the host, and twice
//!   that on the sizes that hold the WHOLE host, which carry two cards
//!   ([`super::super::MULTI_NETWORK_CARD_TYPES`] names them) and report their own whole 300
//!   Gigabit as the instance's column and on each card, a card being the instance's network
//!   adapter rather than a share of it, while each card's own column names the ceiling that card's
//!   hardware reaches.
//! * the interfaces each size attaches and what its adapter does with their ENA queues: the
//!   interface counts of this hardware generation's published "IP addresses per network interface
//!   per instance type" table, well above the earlier ladder's from the `3xlarge` up — which takes
//!   the 30 private IPv4 addresses per interface that table publishes for its width rather than the
//!   count its step of the ladder gives it, while the three
//!   narrowest sizes publish the three and four interfaces the derivation above already counts for
//!   their step of the ladder, so their rows state no count of their own — and a configurable
//!   number of
//!   queues — the per-vCPU count its adapter hands a narrow interface and the 16 of the sizes
//!   that hold a quarter of the host or more, which a bare metal size publishes like the
//!   virtualized size of its own width; the queues one card holds, which is four for each of the
//!   size's vCPUs; and the ceiling one interface may be given. No virtualized size takes an
//!   interface beyond the ones it publishes, and a bare metal size publishes no such figure at
//!   all, its queues being nobody's to hand out again.
//! * the host features each size is offered: no reboot migration at any size, the local data of an
//!   instance store being what such a migration could not carry over, while the PTP hardware clock
//!   of this hardware generation is offered on every size; On-Demand hibernation up to the memory
//!   the hibernation prerequisites bound an instance at, so the sizes above the `3xlarge` are not
//!   offered it; ENA Express from the `6xlarge`, the first size whose share of the host is its
//!   own rather than a ceiling it bursts to — the shares the narrower sizes hold carry less of
//!   that host's network than its transport needs — and on both bare metal sizes, whose guest
//!   drives the adapter itself; the Elastic
//!   Fabric Adapter on the two sizes that hold a whole host; no
//!   interface attachment from a secondary network, so no private address at all is available on
//!   one; and no copying of a session's packets under its guest. Its connection tracking holds an
//!   established TCP connection for the 350 s of this hardware generation rather than the five
//!   days the earlier generations hold one. Each bare metal size boots in UEFI mode alone, which
//!   is the one mode an AWS Graviton instance of any form is offered. The widest virtualized size
//!   takes its cores a PAIR at a time, so the counts it publishes are the even ones from four up
//!   to its own.
//!
//! The figures come from the family's own instance-type specification page (vCPUs, memory, the
//! local devices, the network bandwidth), the "Amazon EBS optimized instance types" table (the
//! four EBS figures per size), "Instance volume limits" (how many volumes a size holds attached
//! and whether that limit is the volumes' own) and the "IP addresses per network interface per
//! instance type" table (the interface and address limits).

use super::*;

/// The size, in GB, of ONE local NVMe device of this family: the extended device its `e` names,
/// twice the one its sibling family carries.
const EXTENDED_DEVICE_GB: i64 = 7_500;

/// The size, in GB, of the device a size whose share of the host's storage is BELOW a whole one
/// holds instead: the `xlarge`'s share, which the `2xlarge` holds two of.
const EXTENDED_PART_DEVICE_GB: i64 = 2_500;

/// And half of that, which the narrowest size holds one of.
const EXTENDED_HALF_PART_DEVICE_GB: i64 = 1_250;

/// "The network performance" a size whose share of the host is below what it bursts to publishes:
/// that ceiling, as the published column writes it.
const BURST_NETWORK_PERFORMANCE: &str = "Up to 25 Gigabit";

/// The bandwidth, in Gbps, a size whose share of the host is below that ceiling can REACH: the
/// one figure the `Up to` of such a size's published column names.
const BURST_GBPS: f64 = 25.0;

/// The share of this host's network, in Gbps, one `xlarge` of the size ladder is given: the whole
/// host's 300 Gigabit over the 48 `xlarge`s of width it carries, which is the figure every size
/// of the ladder publishes a multiple of — the `6xlarge`'s own 37.5 Gigabit being the narrowest
/// share that is the size's own rather than a ceiling it bursts to.
const GBPS_PER_XLARGE: f64 = 6.25;

/// The share the narrowest size holds: half an `xlarge` of width.
const NARROWEST_SHARE_GBPS: f64 = GBPS_PER_XLARGE / 2.0;

/// The share of the `2xlarge`.
const TWO_XLARGE_SHARE_GBPS: f64 = 2.0 * GBPS_PER_XLARGE;

/// And of the `3xlarge`.
const THREE_XLARGE_SHARE_GBPS: f64 = 3.0 * GBPS_PER_XLARGE;

/// The network bandwidth, in Gbps, of the narrowest size whose share of the host is its own rather
/// than a ceiling it bursts to: the `6xlarge`'s. Every wider size publishes a multiple of the
/// per-`xlarge` share too.
const DEDICATED_SHARE_GBPS: f64 = 6.0 * GBPS_PER_XLARGE;

/// Twice that share: the `12xlarge`'s.
const TWO_SHARES_GBPS: f64 = 12.0 * GBPS_PER_XLARGE;

/// And three times it: the `18xlarge`'s.
const THREE_SHARES_GBPS: f64 = 18.0 * GBPS_PER_XLARGE;

/// The network bandwidth, in Gbps, of HALF the host — the figure the sizes that hold half of it
/// publish, one network card apiece.
const HALF_HOST_GBPS: f64 = 24.0 * GBPS_PER_XLARGE;

/// And of the WHOLE host: the figure the sizes that hold it publish, and the figure EACH of their
/// two network cards carries, a card being the instance's network adapter rather than a share of
/// it ([`super::super::MULTI_NETWORK_CARD_TYPES`] names those sizes).
const WHOLE_HOST_GBPS: f64 = 48.0 * GBPS_PER_XLARGE;

/// "The network performance" a size that holds the WHOLE host publishes, as the published column
/// writes it.
const WHOLE_HOST_NETWORK_PERFORMANCE: &str = "300 Gigabit";

/// The published column of ONE network card of the `12xlarge`: a card's column names the ceiling
/// that card's hardware reaches, which this family publishes as an `Up to` from this width up
/// while the instance's own column names the share it is given.
const TWO_SHARES_CARD_PERFORMANCE: &str = "Up to 75 Gigabit";

/// The same column for one card of the `18xlarge`.
const THREE_SHARES_CARD_PERFORMANCE: &str = "Up to 112.5 Gigabit";

/// And for one card of [`HALF_HOST_GBPS`] — the sizes that hold half the host.
const HALF_HOST_CARD_PERFORMANCE: &str = "Up to 150 Gigabit";

/// And for one card of a size that holds the WHOLE host, which carries the instance's whole
/// figure.
const WHOLE_HOST_CARD_PERFORMANCE: &str = "Up to 300 Gigabit";

/// The private IPv4 addresses each interface of the `3xlarge` takes, as this hardware generation's
/// published "IP addresses per network interface per instance type" table carries them for that
/// width — not the count its step of the size ladder gives it.
const THREE_XLARGE_IPV4_PER_INTERFACE: i32 = 30;

/// The published hardware facts of the extended-storage AWS Graviton family's instance types, one
/// row per type.
pub(super) static EIGHTH_GENERATION_GRAVITON_EXTENDED_STORAGE_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // I8ge — storage optimized on AWS Graviton4, carrying the extended local NVMe devices its `e`
    // names.
    PublishedInstanceTypeFacts::of("i8ge.large")
        .ebs(625, 2_500, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, EXTENDED_HALF_PART_DEVICE_GB)
        .network(BURST_NETWORK_PERFORMANCE)
        // The share of the host this size holds under that ceiling: half an `xlarge` of width.
        .network_bandwidth(NARROWEST_SHARE_GBPS, BURST_GBPS)
        // Three interfaces of the two queues this size's adapter hands each of them, and the two
        // vCPUs of the size as the most one interface may be given.
        .ena_queue_limits(6, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .hibernation(true)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i8ge.xlarge")
        .ebs(1_250, 5_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, EXTENDED_PART_DEVICE_GB)
        .network(BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(GBPS_PER_XLARGE, BURST_GBPS)
        // Four queues for each of the size's vCPUs on the whole card, and a ceiling of one
        // interface's own share of them.
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .hibernation(true)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i8ge.2xlarge")
        .ebs(2_500, 10_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(2, EXTENDED_PART_DEVICE_GB)
        .network(BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(TWO_XLARGE_SHARE_GBPS, BURST_GBPS)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .ena_srd(false)
        .hibernation(true)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i8ge.3xlarge")
        .ebs(3_750, 15_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(1, EXTENDED_DEVICE_GB)
        .network(BURST_NETWORK_PERFORMANCE)
        .network_bandwidth(THREE_XLARGE_SHARE_GBPS, BURST_GBPS)
        .interfaces(6)
        .ipv4_per_interface(THREE_XLARGE_IPV4_PER_INTERFACE)
        .ena_queue_limits(48, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        // The transport of ENA Express needs more of the host's network than the shares up to
        // this width carry, so the published list of the types offered it leaves them out; the
        // sizes from the `6xlarge` up, whose share of the host is their own, are offered it.
        .ena_srd(false)
        .hibernation(true)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i8ge.6xlarge")
        .ebs(7_500, 30_000, 10_000, 40_000)
        .dedicated_ebs_attachments(32)
        .instance_store(2, EXTENDED_DEVICE_GB)
        .network_bandwidth(DEDICATED_SHARE_GBPS, DEDICATED_SHARE_GBPS)
        .interfaces(10)
        .ena_queue_limits(96, 32)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i8ge.12xlarge")
        .ebs(15_000, 60_000, 15_000, 60_000)
        .dedicated_ebs_attachments(32)
        .instance_store(4, EXTENDED_DEVICE_GB)
        .network_bandwidth(TWO_SHARES_GBPS, TWO_SHARES_GBPS)
        .network_card(TWO_SHARES_CARD_PERFORMANCE)
        .interfaces(12)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .ena_queue_limits(192, 64)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i8ge.18xlarge")
        .ebs(22_500, 90_000, 22_500, 90_000)
        .dedicated_ebs_attachments(48)
        .instance_store(6, EXTENDED_DEVICE_GB)
        .network_bandwidth(THREE_SHARES_GBPS, THREE_SHARES_GBPS)
        .network_card(THREE_SHARES_CARD_PERFORMANCE)
        .interfaces(16)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .ena_queue_limits(288, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i8ge.24xlarge")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .dedicated_ebs_attachments(64)
        .instance_store(8, EXTENDED_DEVICE_GB)
        .network_bandwidth(HALF_HOST_GBPS, HALF_HOST_GBPS)
        .network_card(HALF_HOST_CARD_PERFORMANCE)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .ena_queue_limits(384, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i8ge.48xlarge")
        // The cores of this host are enabled a PAIR at a time on a size this wide, so the counts
        // it publishes are the even ones from four up to its own.
        .cores_in_steps_of(TWO_SOCKET_CORE_STEP)
        .cores_from(TWO_SOCKET_MINIMUM_CORES)
        .ebs(60_000, 240_000, 60_000, 240_000)
        .dedicated_ebs_attachments(128)
        .instance_store(16, EXTENDED_DEVICE_GB)
        // The instance's own column names the whole host's 300 Gigabit, and so does EACH of its
        // two cards: a card of a multi-card type carries the instance's network rather than a
        // share of it, and its own column names the ceiling that card reaches.
        .network(WHOLE_HOST_NETWORK_PERFORMANCE)
        .network_bandwidth(WHOLE_HOST_GBPS, WHOLE_HOST_GBPS)
        .network_card(WHOLE_HOST_CARD_PERFORMANCE)
        // Twenty-four interfaces on each of its two cards.
        .interfaces(2 * WHOLE_HOST_NETWORK_INTERFACES)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .ena_queue_limits(
            WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(1)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i8ge.metal-24xl")
        .ebs(30_000, 120_000, 30_000, 120_000)
        .shared_ebs_attachments(39)
        .instance_store(8, EXTENDED_DEVICE_GB)
        .network_bandwidth(HALF_HOST_GBPS, HALF_HOST_GBPS)
        .network_card(HALF_HOST_CARD_PERFORMANCE)
        .interfaces(WHOLE_HOST_NETWORK_INTERFACES)
        // A bare metal size publishes the queue counts of the virtualized size of its own width —
        // one host, one network card — and takes no interface beyond the ones it publishes, there
        // being no hypervisor to hand the card's queues out again.
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .ena_queue_limits(384, WHOLE_HOST_ENA_QUEUES_PER_INTERFACE)
        .ena_srd(true)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
    PublishedInstanceTypeFacts::of("i8ge.metal-48xl")
        .ebs(60_000, 240_000, 60_000, 240_000)
        .shared_ebs_attachments(79)
        .instance_store(16, EXTENDED_DEVICE_GB)
        .network(WHOLE_HOST_NETWORK_PERFORMANCE)
        .network_bandwidth(WHOLE_HOST_GBPS, WHOLE_HOST_GBPS)
        .network_card(WHOLE_HOST_CARD_PERFORMANCE)
        .interfaces(2 * WHOLE_HOST_NETWORK_INTERFACES)
        .ena_queues(WIDEST_VIRTUALIZED_ENA_QUEUES)
        .ena_queue_limits(
            WHOLE_HOST_ENA_QUEUES_PER_CARD,
            WHOLE_HOST_ENA_QUEUES_PER_INTERFACE,
        )
        .efa(1)
        .ena_srd(true)
        .tcp_established_timeout(SHORT_TCP_ESTABLISHED_TIMEOUT)
        .host_features(false, true)
        .secondary_network(false)
        .ipv4_per_secondary_interface(0)
        .traffic_mirroring(false),
];
