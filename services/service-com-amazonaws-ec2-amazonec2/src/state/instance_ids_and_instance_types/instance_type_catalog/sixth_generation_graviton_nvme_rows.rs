// SPDX-License-Identifier: CC0-1.0

//! The published rows of the sixth generation AWS Graviton GENERAL PURPOSE family with local
//! NVMe devices, read through [`super::published_instance_type_facts`] like every other row of
//! the catalog.
//!
//! The family is carved out of the same 64-vCPU Graviton2 host the plain general purpose family
//! sits on, and what the size multiplier in its name does not yield is exactly what these rows
//! carry: the local devices a size holds and how big they are (the host's two 1,900 GB devices
//! are carved with the size, so a narrow size holds ONE device of the share its vCPUs carry and
//! a wide one holds both), the four EBS figures of the size's own row of the published table,
//! the network column of that host, and the ENA queues its adapter gives one interface.
//!
//! The `d` also changes what the host can do for the instance: the data on those local devices
//! cannot be carried over to another host, so no size of the family is migrated on a
//! user-initiated reboot — the plain family on the same hardware IS, which is why the answer is
//! the type's own rather than its generation's.
//!
//! The figures come from the family's own instance-type specification page (local devices,
//! network performance, the processor's sustained frequency), the "Amazon EBS optimized instance
//! types" table (the four EBS figures per size), the "IP addresses per network interface per
//! instance type" table (the narrowest size's interfaces and addresses, which its step of the
//! size ladder does not give), "Instance volume limits" (the volumes a bare metal instance holds
//! attached) and the published lists of the types offered ENA Express, Nitro Enclaves, reboot
//! migration and Traffic Mirroring.

use super::sixth_generation_graviton_compute_rows::GRAVITON2_HOST_GBPS;
use super::*;

/// The published hardware facts of that family's instance types, one row per type.
pub(super) static SIXTH_GENERATION_GRAVITON_NVME_INSTANCE_TYPE_FACTS: &[PublishedInstanceTypeFacts] = &[
    // M6gd — general purpose on AWS Graviton2 with local NVMe devices, at a sustained 2.5 GHz.
    // Its EBS figures are the Graviton2 ladder's rows of "Amazon EBS optimized instance types":
    // the sizes below the `4xlarge` publish a baseline they burst above, up to 4,750 Mbps and
    // 20,000 IOPS, and the bandwidth is dedicated from that size up to the host's 19,000 Mbps and
    // 80,000 IOPS. Its network column is that host's — up to 10 Gigabit below the `8xlarge`, then
    // 12, 20 and the host's 25 — and what each burst size SUSTAINS under its ceiling is the
    // baseline of its own row ([`GRAVITON2_COMPUTE_MEDIUM_BASELINE_GBPS`] and the sizes after
    // it), which every family on the host publishes alike. The narrowest size takes two
    // interfaces of four private addresses each rather than the count its step of the size ladder
    // publishes.
    //
    // The volumes come out of the pool the type shares with its interfaces and those local
    // devices, so each virtualized size leaves the limit that pool's arithmetic counts, while the
    // bare metal size's volumes come out of the larger pool the whole host carries — the same 31
    // the family without local devices publishes, this one's devices being attached to the host
    // itself rather than out of that pool — and the packets of a session are copied under it by
    // the host's own card. ENA Express is not offered on this hardware generation; an enclave is
    // offered from two vCPUs up on this architecture rather than from the four an x86 type needs,
    // so the `large` size carries one.
    PublishedInstanceTypeFacts::of("m6gd.medium")
        .ebs(315, 2_500, 4_750, 20_000)
        .instance_store(1, 59)
        .network_bandwidth(
            GRAVITON2_COMPUTE_MEDIUM_BASELINE_GBPS,
            GRAVITON2_COMPUTE_BURST_GBPS,
        )
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .interfaces(2)
        .ipv4_per_interface(4)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6gd.large")
        .ebs(630, 3_600, 4_750, 20_000)
        .instance_store(1, 118)
        .network_bandwidth(
            GRAVITON2_COMPUTE_LARGE_BASELINE_GBPS,
            GRAVITON2_COMPUTE_BURST_GBPS,
        )
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false)
        .nitro_enclaves(true)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6gd.xlarge")
        .ebs(1_188, 6_000, 4_750, 20_000)
        .instance_store(1, 237)
        .network_bandwidth(
            GRAVITON2_COMPUTE_XLARGE_BASELINE_GBPS,
            GRAVITON2_COMPUTE_BURST_GBPS,
        )
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6gd.2xlarge")
        .ebs(2_375, 12_000, 4_750, 20_000)
        .instance_store(1, 474)
        .network_bandwidth(
            GRAVITON2_COMPUTE_2XLARGE_BASELINE_GBPS,
            GRAVITON2_COMPUTE_BURST_GBPS,
        )
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6gd.4xlarge")
        .ebs(4_750, 20_000, 4_750, 20_000)
        .instance_store(1, 950)
        .network_bandwidth(
            GRAVITON2_COMPUTE_4XLARGE_BASELINE_GBPS,
            GRAVITON2_COMPUTE_BURST_GBPS,
        )
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6gd.8xlarge")
        .ebs(9_500, 40_000, 9_500, 40_000)
        .instance_store(1, 1_900)
        .network_bandwidth(12.0, 12.0)
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6gd.12xlarge")
        .ebs(14_250, 50_000, 14_250, 50_000)
        .instance_store(2, 1_425)
        .network_bandwidth(20.0, 20.0)
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6gd.16xlarge")
        .ebs(19_000, 80_000, 19_000, 80_000)
        .instance_store(2, 1_900)
        .network_bandwidth(GRAVITON2_HOST_GBPS, GRAVITON2_HOST_GBPS)
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false)
        .host_features(false, false),
    PublishedInstanceTypeFacts::of("m6gd.metal")
        .ebs(19_000, 80_000, 19_000, 80_000)
        .ebs_attachments(31)
        .instance_store(2, 1_900)
        .network_bandwidth(GRAVITON2_HOST_GBPS, GRAVITON2_HOST_GBPS)
        .ena_queues(GRAVITON2_COMPUTE_ENA_QUEUES_PER_INTERFACE)
        .processor("AWS", GRAVITON2_SUSTAINED_GHZ)
        .ena_srd(false)
        .traffic_mirroring(true)
        .host_features(false, false),
];
