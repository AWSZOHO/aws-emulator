// SPDX-License-Identifier: CC0-1.0

//! The published rows of the memory optimized family built for the NETWORK on the 3rd generation
//! Intel Xeon Scalable (Ice Lake) host — R6in — read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! The family carries the `n` capability letter, "network and EBS optimized" (the instance type
//! naming conventions), on the same host as the general purpose family with that letter
//! ([`super::network_optimized_rows`]): 200 Gigabit of network and 100 Gbps of EBS bandwidth over
//! 128 vCPUs, with no local instance store. What the two families share is that HOST, so the
//! figures below are the host's rather than the ladder's; what makes them two families is the
//! memory each vCPU is given, which follows from the name and is derived.
//!
//! What the family publishes that no function of the size yields:
//!
//! * its EBS figures, the `n` ladder's rows of "Amazon EBS optimized instance types": 3,125 Mbps
//!   and 12,500 IOPS per `xlarge` of width, which the sizes below the `8xlarge` publish as a
//!   baseline they burst above up to 25,000 Mbps and 100,000 IOPS, and which is dedicated from
//!   that size up to the whole host's 100,000 Mbps and 400,000 IOPS. The narrowest size's share is
//!   a FRACTION of an Mbps, which the integer bandwidth member reports the whole Mbps of while the
//!   throughput member carries the megabytes of the whole figure.
//! * how many EBS volumes a size holds attached: its volumes come out of the pool shared with its
//!   interfaces, so every virtualized size publishes 27 attachments and the bare metal size the 31
//!   its host's own pool leaves.
//! * its network bandwidth, the share of that host each size is given — 6.25 Gigabit per `xlarge`
//!   of width — which the four narrowest sizes publish as a baseline under a ceiling their column
//!   names as an `Up to`, and which is the size's own figure from the `8xlarge` up. The two sizes
//!   that hold the whole host carry TWO network cards
//!   ([`super::super::MULTI_NETWORK_CARD_TYPES`] names them), so each carries the instance's whole
//!   200 Gigabit — a card is the instance's network adapter rather than a share of it — while a
//!   card's own column names the ceiling that card's hardware reaches, and the instance's interface
//!   limit is what its two cards take together.
//! * what its adapter does with the ENA queues of those interfaces: a configurable number of them
//!   on every virtualized size — changing them being the hypervisor's to do, which a bare metal
//!   instance has none of — with the queues one interface is given by default, the queues one card
//!   holds, the ceiling one interface may be given and the interfaces a card takes beyond the
//!   published ones once those queues are redistributed. The bare metal size's guest drives the
//!   adapter itself, so an interface is given the adapter's whole count and no card total is
//!   published at all.
//! * the host features each size is offered: the Elastic Fabric Adapter on the two sizes that hold
//!   the whole host and on no size below them, one adapter per card; ENA Express from the
//!   `8xlarge`, the size that carries the family's whole dedicated share, the narrower sizes
//!   carrying less of the host's network than its transport needs; no interface attachment from a
//!   secondary network, so no private address at all is available on one; and no local PTP
//!   hardware clock, which arrives on a later hardware generation. The bare metal size is offered
//!   the legacy BIOS boot mode alone, CloudWatch action based recovery and reboot migration — the
//!   move to another host being the HOST's to make and not the hypervisor's it has none of. Its two
//!   widest sizes publish core counts that go up in twos from four rather than every count up to
//!   their default, the sizes below them and the bare metal one publishing every count.
//!
//! The figures come from the family's own instance-type specification page (vCPUs, memory, network
//! performance), the "Amazon EBS optimized instance types" table (the four EBS figures per size),
//! "Instance volume limits" (how many volumes a size holds attached) and the "IP addresses per
//! network interface per instance type" table (the interface and address limits).

use super::*;

/// The sustained all-core frequency, in GHz, of the 3rd generation Intel Xeon Scalable (Ice Lake)
/// processor this host runs, as its specification page publishes it: the same figure the general
/// purpose family on the same host publishes ([`super::network_optimized_rows`]).
const NETWORK_OPTIMIZED_ICE_LAKE_SUSTAINED_GHZ: f64 = 3.5;

/// The published hardware facts of the network optimized memory family's instance types, one row
/// per type.
pub(super) static MEMORY_OPTIMIZED_NETWORK_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    PublishedInstanceTypeFacts::of("r6in.large")
        // The smallest size's published share of its host is 1,562.5 Mbps — 15,625 tenths of an
        // Mbps — which the integer bandwidth member reports as 1,562 while the throughput member
        // carries the megabytes of the whole figure.
        .ebs_in_tenth_mbps(15_625, 6_250, 250_000, 100_000)
        .ebs_attachments(27)
        .network_bandwidth(3.125, 25.0)
        .flexible_ena_queues(true)
        // Three interfaces of the two queues this size's adapter hands each of them, and the two
        // vCPUs of the size as the most one interface may be given.
        .ena_queues(2)
        .ena_queue_limits(6, 2)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", NETWORK_OPTIMIZED_ICE_LAKE_SUSTAINED_GHZ)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r6in.xlarge")
        .ebs(3_125, 12_500, 25_000, 100_000)
        .ebs_attachments(27)
        .network_bandwidth(6.25, 30.0)
        .flexible_ena_queues(true)
        // Four interfaces of four queues each, and four vCPUs to give them to.
        .ena_queues(4)
        .ena_queue_limits(16, 4)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", NETWORK_OPTIMIZED_ICE_LAKE_SUSTAINED_GHZ)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r6in.2xlarge")
        .ebs(6_250, 25_000, 25_000, 100_000)
        .ebs_attachments(27)
        .network_bandwidth(12.5, 40.0)
        .flexible_ena_queues(true)
        .ena_queues(8)
        .ena_queue_limits(32, 8)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", NETWORK_OPTIMIZED_ICE_LAKE_SUSTAINED_GHZ)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r6in.4xlarge")
        .ebs(12_500, 50_000, 25_000, 100_000)
        .ebs_attachments(27)
        .network_bandwidth(25.0, 50.0)
        .flexible_ena_queues(true)
        // Eight interfaces of the eight queues this size's adapter hands each of them, and the
        // sixteen vCPUs of the size as the most one interface may be given.
        .ena_queues(8)
        .ena_queue_limits(64, 16)
        .additional_flexible_interfaces(NO_ADDITIONAL_FLEXIBLE_INTERFACES)
        .efa(0)
        .ena_srd(false)
        .processor("Intel", NETWORK_OPTIMIZED_ICE_LAKE_SUSTAINED_GHZ)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r6in.8xlarge")
        .ebs(25_000, 100_000, 25_000, 100_000)
        .ebs_attachments(27)
        .network_bandwidth(50.0, 50.0)
        .flexible_ena_queues(true)
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES)
        .ena_queue_limits(128, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        // The eight-interface card of this adapter takes two interfaces beyond the ones the size
        // publishes once its queues are redistributed.
        .additional_flexible_interfaces(2)
        .efa(0)
        .ena_srd(true)
        .processor("Intel", NETWORK_OPTIMIZED_ICE_LAKE_SUSTAINED_GHZ)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r6in.12xlarge")
        .ebs(37_500, 150_000, 37_500, 150_000)
        .ebs_attachments(27)
        .network_bandwidth(75.0, 75.0)
        .flexible_ena_queues(true)
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES)
        .ena_queue_limits(128, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        // The queues this size's card holds leave room for four interfaces beyond the eight it
        // publishes once they are redistributed.
        .additional_flexible_interfaces(4)
        .efa(0)
        .ena_srd(true)
        .processor("Intel", NETWORK_OPTIMIZED_ICE_LAKE_SUSTAINED_GHZ)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r6in.16xlarge")
        .ebs(50_000, 200_000, 50_000, 200_000)
        .ebs_attachments(27)
        .network_bandwidth(100.0, 100.0)
        .flexible_ena_queues(true)
        // Fifteen interfaces of sixteen queues each, and one interface beyond them.
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES)
        .ena_queue_limits(240, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(1)
        .efa(0)
        .ena_srd(true)
        .processor("Intel", NETWORK_OPTIMIZED_ICE_LAKE_SUSTAINED_GHZ)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r6in.24xlarge")
        .cores_in_steps_of(TWO_SOCKET_CORE_STEP)
        .cores_from(TWO_SOCKET_MINIMUM_CORES)
        .ebs(75_000, 300_000, 75_000, 300_000)
        .ebs_attachments(27)
        .network_bandwidth(150.0, 150.0)
        .flexible_ena_queues(true)
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(480, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        // Fifteen interfaces, and nine beyond them: the queues this size's card holds leave room
        // for the whole host's interface count once they are redistributed.
        .additional_flexible_interfaces(9)
        .efa(0)
        .ena_srd(true)
        .processor("Intel", NETWORK_OPTIMIZED_ICE_LAKE_SUSTAINED_GHZ)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r6in.32xlarge")
        .cores_in_steps_of(TWO_SOCKET_CORE_STEP)
        .cores_from(TWO_SOCKET_MINIMUM_CORES)
        .ebs(100_000, 400_000, 100_000, 400_000)
        .ebs_attachments(27)
        // The whole host's 200 Gigabit, which EACH of its two cards carries — a card of a
        // multi-card type is the instance's network adapter rather than a share of it — while each
        // card's own column names the ceiling that card reaches.
        .network_bandwidth(200.0, 200.0)
        .network_card(NETWORK_OPTIMIZED_ICE_LAKE_CARD_PERFORMANCE)
        .flexible_ena_queues(true)
        .interfaces(16)
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_WHOLE_HOST_ENA_QUEUES)
        .ena_queue_limits(256, NETWORK_OPTIMIZED_ICE_LAKE_ENA_QUEUES_PER_INTERFACE)
        .additional_flexible_interfaces(4)
        .efa(2)
        .ena_srd(true)
        .processor("Intel", NETWORK_OPTIMIZED_ICE_LAKE_SUSTAINED_GHZ)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("r6in.metal")
        .ebs(100_000, 400_000, 100_000, 400_000)
        .ebs_attachments(31)
        .network_bandwidth(200.0, 200.0)
        .network_card(NETWORK_OPTIMIZED_ICE_LAKE_CARD_PERFORMANCE)
        .interfaces(16)
        // The guest drives the adapter directly, so an interface is given the adapter's full count
        // of queues by default; the queues of the card as a whole cannot be redistributed with no
        // hypervisor to redistribute them, so no total is published.
        .ena_queues(NETWORK_OPTIMIZED_ICE_LAKE_WHOLE_HOST_ENA_QUEUES)
        .efa(2)
        .ena_srd(true)
        .processor("Intel", NETWORK_OPTIMIZED_ICE_LAKE_SUSTAINED_GHZ)
        .auto_recovery(true)
        .host_features(true, false)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .ipv4_per_secondary_interface(0),
];
