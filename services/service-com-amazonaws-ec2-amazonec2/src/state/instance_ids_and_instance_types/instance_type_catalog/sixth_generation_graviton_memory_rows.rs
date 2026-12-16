// SPDX-License-Identifier: CC0-1.0

//! The published rows of the sixth generation AWS Graviton MEMORY optimized family, read
//! through [`super::published_instance_type_facts`] like every other row of the catalog.
//!
//! The family is carved out of the same 64-vCPU Graviton2 host the general purpose and compute
//! optimized families sit on, so its hardware figures are that host's and none of them follows
//! the size multiplier in the name: the sustained EBS bandwidth of the four narrowest sizes is
//! above the share of the largest size's figure their vCPUs stand for, the IOPS beside each
//! bandwidth is the figure the published table carries at THAT bandwidth, the bandwidth is
//! dedicated from the `4xlarge` up while the network still bursts two sizes further, and the
//! `12xlarge`'s IOPS stops below the share its bandwidth would give it. What a size whose
//! published column names a CEILING sustains under it is the baseline of its own row, which is
//! the figure the compute optimized family on the same host publishes at that width
//! ([`GRAVITON2_COMPUTE_MEDIUM_BASELINE_GBPS`] and the sizes after it), read from the one place
//! it is written rather than from the share of the host's 25 Gigabit the size's vCPUs stand for.
//!
//! Each interface is given the ENA queues that host's adapter carries
//! ([`GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE`]) whatever the size, the bare metal one
//! included, and ENA Express is not offered on this hardware generation at all.
//!
//! The figures come from the family's own instance-type specification page (network performance,
//! the processor's sustained frequency), the "Amazon EBS optimized instance types" table (the
//! four EBS figures per size), the "IP addresses per network interface per instance type" table
//! (the narrowest size's interfaces and addresses, which its step of the size ladder does not
//! give), "Instance volume limits" (the volumes a bare metal instance holds attached) and the
//! published lists of the types offered ENA Express, Nitro Enclaves, CloudWatch action based
//! recovery, reboot migration and Traffic Mirroring.

use super::sixth_generation_graviton_compute_rows::GRAVITON2_HOST_GBPS;
use super::*;

/// The published hardware facts of that family's instance types, one row per type.
pub(super) static SIXTH_GENERATION_GRAVITON_MEMORY_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // R6g — memory optimized on AWS Graviton2, at a sustained 2.5 GHz, with no local instance
    // store. Its EBS figures are the Graviton2 ladder's rows of "Amazon EBS optimized instance
    // types", the same rungs every family on that host publishes: the sizes below the `4xlarge`
    // publish a baseline they burst above, up to 4,750 Mbps and 20,000 IOPS, and the bandwidth is
    // dedicated from that size up to the host's 19,000 Mbps and 80,000 IOPS. The network figures
    // are that host's too — up to 10 Gigabit below the `8xlarge`, then 12, 20 and the host's 25 —
    // and the narrowest size takes two interfaces of four private addresses each rather than the
    // count its step of the size ladder publishes.
    //
    // The volumes come out of the pool the type shares with its interfaces, so the virtualized
    // sizes leave the limit that pool's arithmetic counts, while the bare metal size takes the 31
    // EBS volumes published for a bare metal instance, IS offered CloudWatch action based
    // recovery, is migrated on a user-initiated reboot and copies the packets of a session for
    // Traffic Mirroring — none of which the hypervisor over a virtualized size does for it. An
    // enclave is offered from two vCPUs up on this architecture rather than from the four an x86
    // type needs, so the `large` size carries one.
    PublishedInstanceTypeFacts::of("r6g.medium")
        .ebs(315, 2_500, 4_750, 20_000)
        .network_bandwidth(
            GRAVITON2_COMPUTE_MEDIUM_BASELINE_GBPS,
            GRAVITON2_COMPUTE_BURST_GBPS,
        )
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .interfaces(2)
        .ipv4_per_interface(4)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("r6g.large")
        .ebs(630, 3_600, 4_750, 20_000)
        .network_bandwidth(
            GRAVITON2_COMPUTE_LARGE_BASELINE_GBPS,
            GRAVITON2_COMPUTE_BURST_GBPS,
        )
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false)
        .nitro_enclaves(true),
    PublishedInstanceTypeFacts::of("r6g.xlarge")
        .ebs(1_188, 6_000, 4_750, 20_000)
        .network_bandwidth(
            GRAVITON2_COMPUTE_XLARGE_BASELINE_GBPS,
            GRAVITON2_COMPUTE_BURST_GBPS,
        )
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("r6g.2xlarge")
        .ebs(2_375, 12_000, 4_750, 20_000)
        .network_bandwidth(
            GRAVITON2_COMPUTE_2XLARGE_BASELINE_GBPS,
            GRAVITON2_COMPUTE_BURST_GBPS,
        )
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("r6g.4xlarge")
        .ebs(4_750, 20_000, 4_750, 20_000)
        .network_bandwidth(
            GRAVITON2_COMPUTE_4XLARGE_BASELINE_GBPS,
            GRAVITON2_COMPUTE_BURST_GBPS,
        )
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("r6g.8xlarge")
        .ebs(9_500, 40_000, 9_500, 40_000)
        .network_bandwidth(12.0, 12.0)
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("r6g.12xlarge")
        .ebs(14_250, 50_000, 14_250, 50_000)
        .network_bandwidth(20.0, 20.0)
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("r6g.16xlarge")
        .ebs(19_000, 80_000, 19_000, 80_000)
        .network_bandwidth(GRAVITON2_HOST_GBPS, GRAVITON2_HOST_GBPS)
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false),
    PublishedInstanceTypeFacts::of("r6g.metal")
        .ebs(19_000, 80_000, 19_000, 80_000)
        .ebs_attachments(31)
        .network_bandwidth(GRAVITON2_HOST_GBPS, GRAVITON2_HOST_GBPS)
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false)
        .auto_recovery(true)
        .host_features(true, false)
        .traffic_mirroring(true),
];
