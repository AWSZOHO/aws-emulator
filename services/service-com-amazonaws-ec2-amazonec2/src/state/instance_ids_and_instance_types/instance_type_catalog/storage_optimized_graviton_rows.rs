// SPDX-License-Identifier: CC0-1.0

//! The published rows of the storage optimized AWS Graviton families, read through
//! [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! A family whose name reads as a storage family does not thereby publish the DEVICES it
//! carries: the local store of these types is one AWS Nitro SSD per size up to the width at
//! which the host's devices are handed over whole, and both the count and the size of a device
//! are figures of the published specification rather than of the size multiplier. Neither are
//! the EBS figures the store's bandwidth is paired with, the frequency its processor sustains,
//! or the host features it is offered with — hibernation, an enclave, a trusted platform
//! module, a Dedicated Host, reboot migration and a local PTP hardware clock — each of which
//! AWS answers per instance type.
//!
//! Each family's comment says where its figures come from: the family's own instance-type
//! specification page (vCPUs, memory, local devices, network performance), the "Amazon EBS
//! optimized instance types" table (the four EBS figures), "Instance volume limits" (how many
//! volumes a type holds attached) and the "IP addresses per network interface per instance
//! type" table (the interface and address limits).

use super::*;

/// The published hardware facts of the storage optimized Graviton families' instance types,
/// one row per type.
pub(super) static STORAGE_OPTIMIZED_GRAVITON_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // Is4gen — storage optimized on AWS Graviton2 at a sustained 2.5 GHz, carrying the AWS
    // Nitro SSD devices of a 32-vCPU host: one device per size, of a size of its own up to the
    // `2xlarge`, then the host's whole 7,500 GB devices, two of them at the `4xlarge` and four
    // at the size that holds the whole host. Its EBS figures are that store's rows of "Amazon
    // EBS optimized instance types" — the sizes below the `4xlarge` publish a baseline they
    // burst above, up to 10,000 Mbps and 40,000 IOPS, and the bandwidth is dedicated from that
    // size up, reaching 20,000 Mbps and 80,000 IOPS on the size that holds the whole host — and
    // its network figures are the family's published ones: up to 25 Gigabit below the
    // `4xlarge`, then that size's dedicated 25 and the whole host's 50. The EBS volumes share
    // the Nitro attachment pool with the local devices and the interfaces, so the limit each
    // size reports is what that pool leaves once its published devices are counted, which the
    // derivation above already does. Hibernation IS offered on the family, up to the memory the
    // hibernation prerequisites bound an instance at, so the size that holds the whole host —
    // which carries more — is not offered it, which its own row states rather than leaving to
    // the derivation. Nitro Enclaves is offered at NO size, the
    // published list of the types that take one leaving the family out, and neither is NitroTPM;
    // the family is not offered on a Dedicated Host either, and its hardware generation carries
    // no local PTP hardware clock and does not migrate an instance on a user-initiated reboot,
    // the local devices being what a reboot migration could not carry over. ENA Express is
    // offered at NO size of the family, the published list of the types whose adapter carries
    // that transport leaving it out, and no private address at all is available on an
    // interface attached from a secondary network, which the family takes none of. Its smallest
    // size takes two interfaces of four private addresses rather than the three of six its step
    // of the size ladder publishes.
    //
    // The two Gbps figures behind each row's column are the family's published ones: a size
    // below the dedicated share sustains its share of the host's whole 50 Gigabit and bursts to
    // the [`STORAGE_GRAVITON2_BURST_GBPS`] its
    // column names, while the `4xlarge` and the size that holds the whole host carry the figure
    // their own columns name both ways. The queues one interface is given by default are the
    // adapter's published count per size: one for each of the size's vCPUs up to the
    // [`STORAGE_GRAVITON2_FULL_ENA_QUEUES`] of the whole adapter.
    PublishedInstanceTypeFacts::of("is4gen.medium")
        .ebs(625, 2_500, 10_000, 40_000)
        .instance_store(1, 937)
        .network("Up to 25 Gigabit")
        .network_bandwidth(1.562, STORAGE_GRAVITON2_BURST_GBPS)
        .ena_queues(1)
        .interfaces(2)
        .ipv4_per_interface(4)
        .processor("AWS", 2.5)
        .hibernation(true)
        .nitro_enclaves(false)
        .nitro_tpm(false)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("is4gen.large")
        .ebs(1_250, 5_000, 10_000, 40_000)
        .instance_store(1, 1_875)
        .network("Up to 25 Gigabit")
        .network_bandwidth(3.125, STORAGE_GRAVITON2_BURST_GBPS)
        .ena_queues(2)
        .processor("AWS", 2.5)
        .hibernation(true)
        .nitro_enclaves(false)
        .nitro_tpm(false)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("is4gen.xlarge")
        .ebs(2_500, 10_000, 10_000, 40_000)
        .instance_store(1, 3_750)
        .network("Up to 25 Gigabit")
        .network_bandwidth(6.25, STORAGE_GRAVITON2_BURST_GBPS)
        .ena_queues(4)
        .processor("AWS", 2.5)
        .hibernation(true)
        .nitro_enclaves(false)
        .nitro_tpm(false)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("is4gen.2xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .instance_store(1, 7_500)
        .network("Up to 25 Gigabit")
        .network_bandwidth(12.5, STORAGE_GRAVITON2_BURST_GBPS)
        .ena_queues(8)
        .processor("AWS", 2.5)
        .hibernation(true)
        .nitro_enclaves(false)
        .nitro_tpm(false)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("is4gen.4xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .instance_store(2, 7_500)
        .network("25 Gigabit")
        .ena_queues(16)
        .processor("AWS", 2.5)
        .hibernation(true)
        .nitro_enclaves(false)
        .nitro_tpm(false)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    PublishedInstanceTypeFacts::of("is4gen.8xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .instance_store(4, 7_500)
        .network("50 Gigabit")
        .ena_queues(STORAGE_GRAVITON2_FULL_ENA_QUEUES)
        .processor("AWS", 2.5)
        .hibernation(false)
        .nitro_enclaves(false)
        .nitro_tpm(false)
        .dedicated_hosts(false)
        .ena_srd(false)
        .host_features(false, false)
        .ipv4_per_secondary_interface(0),
    // Im4gn — storage optimized on AWS Graviton2 too, but built for the NETWORK its `n` names: a
    // 64-vCPU host carrying 100 Gigabit of it, so a size's share is 1.5625 Gigabit per vCPU — the
    // three narrowest sizes publishing that share as a baseline under the
    // [`STORAGE_GRAVITON2_BURST_GBPS`] their column names as a ceiling, and the sizes from the
    // `4xlarge` up publishing the share itself, 25, 50 and the host's whole 100 Gigabit. The
    // local store is this host's AWS Nitro SSD: one device of a share of its size up to the
    // `4xlarge`, which holds a whole 7,500 GB one, then two and four of them. Its EBS figures are
    // that store's rows of "Amazon EBS optimized instance types" — 625 Mbps and 2,500 IOPS per
    // vCPU, a baseline the sizes below the `4xlarge` burst above up to 10,000 Mbps and 40,000
    // IOPS, dedicated from that size up — and its volumes share the Nitro attachment pool with
    // the local devices and the interfaces, so the limit each size reports is what that pool
    // leaves once the devices of its row are counted. On-Demand hibernation IS offered on the
    // family, up to the memory the hibernation prerequisites bound an instance at, so the size
    // that holds the whole host — which carries more — is not offered it. The queues one
    // interface is given by default are this host's adapter's published count per size: one for
    // each of the size's vCPUs up to the [`GRAVITON2_NETWORK_ENA_QUEUES_PER_INTERFACE`] of the
    // whole adapter, which every size from the `8xlarge` up publishes.
    //
    // Its processor is the AWS Graviton2 part at the sustained frequency every family of that
    // generation publishes. The host features the family is offered are its own rather than the
    // ones its hypervisor and generation give: a Nitro Enclave is offered at no size, and neither
    // is a reboot migration — the local data of an instance store being what such a migration
    // could not carry over — while ENA Express is offered from the size whose dedicated share of
    // the host carries its transport, the two widest, and the PTP hardware clock arrives on a
    // later hardware generation.
    PublishedInstanceTypeFacts::of("im4gn.large")
        .ebs(1_250, 5_000, 10_000, 40_000)
        .instance_store(1, 937)
        .network("Up to 25 Gigabit")
        // The share of the host this size holds under that ceiling: its two vCPUs' worth of it.
        .network_bandwidth(2.0 * GRAVITON2_NETWORK_GBPS_PER_VCPU, STORAGE_GRAVITON2_BURST_GBPS)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .nitro_enclaves(false)
        .host_features(false, false)
        .hibernation(true),
    PublishedInstanceTypeFacts::of("im4gn.xlarge")
        .ebs(2_500, 10_000, 10_000, 40_000)
        .instance_store(1, 1_875)
        .network("Up to 25 Gigabit")
        .network_bandwidth(4.0 * GRAVITON2_NETWORK_GBPS_PER_VCPU, STORAGE_GRAVITON2_BURST_GBPS)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .nitro_enclaves(false)
        .host_features(false, false)
        .hibernation(true),
    PublishedInstanceTypeFacts::of("im4gn.2xlarge")
        .ebs(5_000, 20_000, 10_000, 40_000)
        .instance_store(1, 3_750)
        .network("Up to 25 Gigabit")
        .network_bandwidth(8.0 * GRAVITON2_NETWORK_GBPS_PER_VCPU, STORAGE_GRAVITON2_BURST_GBPS)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .nitro_enclaves(false)
        .host_features(false, false)
        .hibernation(true),
    PublishedInstanceTypeFacts::of("im4gn.4xlarge")
        .ebs(10_000, 40_000, 10_000, 40_000)
        .instance_store(1, 7_500)
        .network("25 Gigabit")
        .network_bandwidth(25.0, 25.0)
        .ena_queues(16)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .nitro_enclaves(false)
        .host_features(false, false)
        .hibernation(true),
    PublishedInstanceTypeFacts::of("im4gn.8xlarge")
        .ebs(20_000, 80_000, 20_000, 80_000)
        .instance_store(2, 7_500)
        .network("50 Gigabit")
        .network_bandwidth(50.0, 50.0)
        .ena_queues(GRAVITON2_NETWORK_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .nitro_enclaves(false)
        .ena_srd(true)
        .host_features(false, false)
        .hibernation(true),
    PublishedInstanceTypeFacts::of("im4gn.16xlarge")
        .ebs(40_000, 160_000, 40_000, 160_000)
        .instance_store(4, 7_500)
        .network("100 Gigabit")
        .network_bandwidth(100.0, 100.0)
        .ena_queues(GRAVITON2_NETWORK_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .nitro_enclaves(false)
        .ena_srd(true)
        .host_features(false, false)
        .hibernation(false),
];

/// The share of the AWS Graviton2 network optimized host's 100 Gigabit, in Gbps, ONE vCPU of it is
/// given: that whole figure over the host's 64 vCPUs, which is the figure every size of the family
/// publishes its own width's worth of.
const GRAVITON2_NETWORK_GBPS_PER_VCPU: f64 = 1.5625;

/// The ENA queues each interface of a size on the 100 Gigabit AWS Graviton2 network optimized
/// host is given by default once its vCPUs pass that count: the queues that host's adapter holds,
/// which every size of the family from the `8xlarge` up publishes.
const GRAVITON2_NETWORK_ENA_QUEUES_PER_INTERFACE: i32 = 32;

/// The bandwidth, in Gbps, a size of that family below the host's dedicated share can REACH: the
/// one ceiling the `Up to` of such a size's published column names, whatever share of the host it
/// sustains under it.
const STORAGE_GRAVITON2_BURST_GBPS: f64 = 25.0;

/// The ENA queues one interface of the size that holds the WHOLE host is given by default
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`): the queues of the whole adapter, which
/// the published count per size climbs to one queue per vCPU at a time.
const STORAGE_GRAVITON2_FULL_ENA_QUEUES: i32 = 32;
