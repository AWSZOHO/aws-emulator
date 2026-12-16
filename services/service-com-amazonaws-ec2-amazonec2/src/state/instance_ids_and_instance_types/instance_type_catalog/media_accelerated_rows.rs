// SPDX-License-Identifier: CC0-1.0

//! The published rows of the media accelerated family, read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! The family's accelerators are media transcoding cards of 24 GiB each, one per 12 vCPUs of a
//! 2nd generation Intel Xeon Scalable host: one card on the narrowest size, two on the next and
//! the host's whole eight on the size that holds it, which is 192 GiB of accelerator memory
//! ([`VT1_ACCELERATOR`]). Nothing else about a size of it follows from its size multiplier
//! either, so each figure below is the one AWS states for that one type:
//!
//! * its EBS allocation is the size's share of the host's published 19,000 Mbps and 80,000 I/O
//!   operations per second — dedicated from the size that holds a quarter of the host up, while
//!   the narrowest size publishes a baseline it bursts above, up to the quarter-host row's
//!   figures;
//! * its network allocation is the dedicated share of the host's 25 Gigabit that the size's
//!   accelerators carry, which is the figure its published "Network performance" column names;
//! * an Elastic Fabric Adapter is offered on the size that holds the whole host alone, that
//!   size carrying the host's entire network share;
//! * its adapter encrypts the traffic between two instances, the published list of the types
//!   that do naming the family;
//! * its hardware generation offers neither Nitro Enclaves nor NitroTPM, and the guest boots
//!   the legacy BIOS alone; and
//! * its volumes, its interfaces AND the media devices its accelerator cards present draw on
//!   one shared pool of attachments, so the volume limit a size that SHARES the host publishes
//!   is what its own cards leave of that pool, while the size that holds the whole host
//!   publishes the pool less its primary interface alone, that host's cards being its own
//!   guest's hardware; and
//! * its cores are configured a whole accelerator's share at a time
//!   ([`VT1_CORES_PER_ACCELERATOR`]), so the counts a size publishes are the multiples of that
//!   share up to its own cores — which is the one count its own default is on the narrowest
//!   size.
//!
//! The figures come from the family's own instance-type specification page (accelerators,
//! vCPUs, memory, network performance), the "Amazon EBS optimized instance types" table (the
//! four EBS figures), "Instance volume limits" (how many volumes a size holds attached) and the
//! published list of the types that encrypt in-transit traffic.

use super::*;

/// The published hardware facts of the media accelerated family's instance types, one row per
/// type.
pub(super) static MEDIA_ACCELERATED_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // An eighth of the host: one accelerator, an eighth of its EBS figures — which this size
    // bursts above up to the quarter-host row's — and an eighth of its 25 Gigabit.
    PublishedInstanceTypeFacts::of("vt1.3xlarge")
        .cores_in_steps_of(VT1_CORES_PER_ACCELERATOR)
        .ebs(2_375, 10_000, 4_750, 20_000)
        .ebs_attachments(VT1_NARROW_EBS_ATTACHMENTS)
        .network_bandwidth(VT1_NARROW_GBPS, VT1_NARROW_GBPS)
        .processor(INTEL, VT1_SUSTAINED_GHZ)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .encryption_in_transit(true)
        .nitro_enclaves(false)
        .nitro_tpm(false)
        .media(1, VT1_ACCELERATOR.0, XILINX, VT1_ACCELERATOR.1),
    // A quarter of the host: two accelerators, and the EBS figures of that quarter, which the
    // size sustains rather than bursts to.
    PublishedInstanceTypeFacts::of("vt1.6xlarge")
        .cores_in_steps_of(VT1_CORES_PER_ACCELERATOR)
        .ebs(4_750, 20_000, 4_750, 20_000)
        .ebs_attachments(VT1_QUARTER_HOST_EBS_ATTACHMENTS)
        .network_bandwidth(VT1_QUARTER_HOST_GBPS, VT1_QUARTER_HOST_GBPS)
        .processor(INTEL, VT1_SUSTAINED_GHZ)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .encryption_in_transit(true)
        .nitro_enclaves(false)
        .nitro_tpm(false)
        .media(2, VT1_ACCELERATOR.0, XILINX, VT1_ACCELERATOR.1),
    // The size that holds the WHOLE host: its eight accelerators, the host's whole EBS figures
    // and its whole 25 Gigabit, with the Elastic Fabric Adapter of the host's network card.
    PublishedInstanceTypeFacts::of("vt1.24xlarge")
        // Its cores are configured a whole accelerator's share at a time like the sizes that
        // share the host, so the counts it publishes are the multiples of that share.
        .cores_in_steps_of(VT1_CORES_PER_ACCELERATOR)
        .ebs(19_000, 80_000, 19_000, 80_000)
        .network_bandwidth(VT1_HOST_GBPS, VT1_HOST_GBPS)
        .efa(1)
        .processor(INTEL, VT1_SUSTAINED_GHZ)
        .boot_modes(LEGACY_BIOS_BOOT_MODE)
        .placement_strategies(PARTITION_AND_SPREAD_STRATEGIES)
        .encryption_in_transit(true)
        .nitro_enclaves(false)
        .nitro_tpm(false)
        .media(8, VT1_ACCELERATOR.0, XILINX, VT1_ACCELERATOR.1),
];

/// The `MediaDeviceInfo$Name` of the accelerator this family carries, and its published memory
/// in MiB: a 24 GiB card, eight of which carry the 192 GiB of accelerator memory the host
/// publishes.
const VT1_ACCELERATOR: (&str, i32) = ("U30", 24_576);

/// The `MediaDeviceInfo$Manufacturer` of that accelerator.
const XILINX: &str = "Xilinx";

/// The `ProcessorInfo$Manufacturer` of the host's processor.
const INTEL: &str = "Intel";

/// The sustained all-core frequency, in GHz, of the 2nd generation Intel Xeon Scalable
/// processor this family runs on, as its own specification page publishes it.
const VT1_SUSTAINED_GHZ: f64 = 2.5;

/// The cores ONE accelerator's share of the host carries: a size holds 12 vCPUs — six cores of
/// the host's two threads each — per accelerator, and its cores are configured a whole share at
/// a time, so the counts it publishes are the multiples of this.
const VT1_CORES_PER_ACCELERATOR: i32 = 6;

/// The Amazon EBS volumes the narrowest size holds attached, as "Instance volume limits"
/// publishes it for the family: its volumes, its interfaces AND the media devices its one
/// accelerator card presents all draw on the host's one pool of 28 attachments, so what is left
/// for volumes is that pool less the primary network interface every instance is launched with
/// and those devices.
const VT1_NARROW_EBS_ATTACHMENTS: i32 = 25;

/// And the figure published for the size holding a QUARTER of the host, whose two accelerator
/// cards take twice as many of the same pool.
const VT1_QUARTER_HOST_EBS_ATTACHMENTS: i32 = 23;

/// The network bandwidth, in Gbps, of the whole host, as the published "Network performance"
/// column of the size that holds it names: the 25 Gigabit its network card carries.
const VT1_HOST_GBPS: f64 = 25.0;

/// And the share of that bandwidth the size holding a QUARTER of the host carries, as its own
/// published column names it.
const VT1_QUARTER_HOST_GBPS: f64 = 6.25;

/// And the share the narrowest size carries, as the published column of that size names it: an
/// eighth of the host's Gigabit, written to the hundredth of a Gigabit that column carries.
const VT1_NARROW_GBPS: f64 = 3.12;
