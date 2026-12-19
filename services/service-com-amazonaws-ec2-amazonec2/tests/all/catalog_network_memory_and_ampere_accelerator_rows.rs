// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the memory optimized family built for the network on the
//! Ice Lake host, for the Ampere accelerated family, and for the sizes of the storage optimized
//! ladders that hold a whole host.
//!
//! The rule under test: every member AWS publishes for an instance type is served from that type's
//! own catalog row — its accelerators, its EBS-optimized performance and attachment limit, its
//! local devices, the figures of each of its network cards, what its adapter is offered and the
//! host features it is offered with — rather than computed from the family letters and the size
//! multiplier in its name. A member AWS publishes for a type is PRESENT (a secondary interface that
//! takes no private address publishes none, which is a figure rather than an absence), and a member
//! published as a list is served as one entry per value.
//!
//! Every call goes over the wire the service speaks, through the shared `super::ec2_query` harness.
//! The rows of each table differ along what the rule generalises over: the place of a size on its
//! family's ladder (the narrowest, a size that bursts above its share, the first size whose share is
//! dedicated, the size that holds half the host, the one that holds it whole and its bare metal
//! form), the hardware generation and designer (Ice Lake, Ampere accelerators, AWS Graviton2 and
//! Graviton4, seventh generation Intel), how many network cards the size carries, and whether the
//! answer is a figure, an enum member or a list.

use super::ec2_query::{
    self, assert_published_ebs, described_instance_type, instance_type_member_number,
    reported_instance_type_list, reported_instance_type_member, required_instance_type_member,
};

/// The Region every call here is signed for: an instance type's published hardware is the same in
/// every Region, so one Region covers the rule.
const REGION: &str = "us-west-2";

/// How close two published figures in Gbps have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.0001;

/// The member path of one figure of the first network card a type reports.
fn card(member: &str) -> [&str; 4] {
    ["networkInfo", "networkCards", "item", member]
}

/// One row of the network table: what one size of the network optimized memory family publishes
/// about its network and its adapter.
struct NetworkRow {
    /// The case the row stands for, named in every assertion it fails.
    case: &'static str,
    instance_type: &'static str,
    /// `NetworkInfo$NetworkPerformance`, the words of the published column.
    performance: &'static str,
    /// `NetworkCardInfo$BaselineBandwidthInGbps` and `$PeakBandwidthInGbps` of one card.
    baseline_gbps: f64,
    peak_gbps: f64,
    /// `NetworkCardInfo$DefaultEnaQueueCountPerInterface`.
    queues: &'static str,
    /// `NetworkCardInfo$AdditionalFlexibleNetworkInterfaces`, where the row publishes it.
    additional_interfaces: Option<&'static str>,
    /// `NetworkInfo$FlexibleEnaQueuesSupport`, as the enum member it is for every type.
    flexible_queues: &'static str,
    /// `NetworkInfo$EfaSupported` — a size below the ones that hold a whole host is offered no
    /// Elastic Fabric Adapter at all.
    efa_supported: &'static str,
    /// `NetworkInfo$MaximumNetworkCards`.
    cards: usize,
}

/// Rule: each size of the network optimized memory family serves the network facts published for
/// that size, including the members a derivation from its name never emits.
#[tokio::test]
async fn a_published_row_serves_the_network_facts_of_its_memory_optimized_type() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [NetworkRow; 6] = [
        NetworkRow {
            case: "the narrowest size of the network optimized memory ladder",
            instance_type: "r6in.large",
            performance: "Up to 25 Gigabit",
            baseline_gbps: 3.125,
            peak_gbps: 25.0,
            queues: "2",
            additional_interfaces: Some("0"),
            flexible_queues: "supported",
            efa_supported: "false",
            cards: 1,
        },
        NetworkRow {
            case: "a size of that ladder that bursts above the share it holds",
            instance_type: "r6in.4xlarge",
            performance: "Up to 50 Gigabit",
            baseline_gbps: 25.0,
            peak_gbps: 50.0,
            queues: "8",
            additional_interfaces: Some("0"),
            flexible_queues: "supported",
            efa_supported: "false",
            cards: 1,
        },
        NetworkRow {
            case: "the first size of that ladder whose share of the host is dedicated",
            instance_type: "r6in.8xlarge",
            performance: "50 Gigabit",
            baseline_gbps: 50.0,
            peak_gbps: 50.0,
            queues: "16",
            additional_interfaces: Some("2"),
            flexible_queues: "supported",
            efa_supported: "false",
            cards: 1,
        },
        NetworkRow {
            case: "the size whose card takes one interface beyond its published fifteen",
            instance_type: "r6in.16xlarge",
            performance: "100 Gigabit",
            baseline_gbps: 100.0,
            peak_gbps: 100.0,
            queues: "16",
            additional_interfaces: Some("1"),
            flexible_queues: "supported",
            efa_supported: "false",
            cards: 1,
        },
        NetworkRow {
            case: "the virtualized size that holds the whole host, across two cards",
            instance_type: "r6in.32xlarge",
            performance: "200 Gigabit",
            baseline_gbps: 200.0,
            peak_gbps: 200.0,
            queues: "32",
            additional_interfaces: Some("4"),
            flexible_queues: "supported",
            efa_supported: "true",
            cards: 2,
        },
        NetworkRow {
            case: "the bare metal size of that host, whose guest drives the adapter itself",
            instance_type: "r6in.metal",
            performance: "200 Gigabit",
            baseline_gbps: 200.0,
            peak_gbps: 200.0,
            queues: "32",
            additional_interfaces: None,
            flexible_queues: "unsupported",
            efa_supported: "true",
            cards: 2,
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        for (member, expected) in [
            ("baselineBandwidthInGbps", row.baseline_gbps),
            ("peakBandwidthInGbps", row.peak_gbps),
        ] {
            let actual = instance_type_member_number(case, &body, &card(member));
            assert!(
                (actual - expected).abs() < FIGURE_TOLERANCE,
                "case {case:?}: expected the card of {} to report {member} {expected}, got \
                 {actual}",
                row.instance_type
            );
        }
        for (path, expected) in [
            (
                vec!["networkInfo", "networkPerformance"],
                Some(row.performance),
            ),
            (
                vec!["networkInfo", "flexibleEnaQueuesSupport"],
                Some(row.flexible_queues),
            ),
            (vec!["networkInfo", "efaSupported"], Some(row.efa_supported)),
            // An interface attached from a secondary network takes no private address on this
            // family, which it publishes as none at all rather than leaving the member out.
            (
                vec!["networkInfo", "ipv4AddressesPerSecondaryInterface"],
                Some("0"),
            ),
            (card("defaultEnaQueueCountPerInterface").to_vec(), Some(row.queues)),
            (
                card("additionalFlexibleNetworkInterfaces").to_vec(),
                row.additional_interfaces,
            ),
        ] {
            let reported = reported_instance_type_member(case, &body, &path);
            assert_eq!(
                reported.as_deref(),
                expected,
                "case {case:?}: expected {} to report {path:?} {expected:?}, got {reported:?}",
                row.instance_type
            );
        }
        let reported_cards =
            reported_instance_type_list(case, &body, &["networkInfo", "networkCards"]).len();
        let published_cards =
            required_instance_type_member(case, &body, &["networkInfo", "maximumNetworkCards"]);
        assert_eq!(
            (reported_cards, published_cards.as_str()),
            (row.cards, row.cards.to_string().as_str()),
            "case {case:?}: expected {} to report {} network card(s)",
            row.instance_type,
            row.cards
        );
    }
}

/// Rule: the EBS-optimized performance and the attachment limit of a size are the published figures
/// of that size's own row, so they do not scale with the size multiplier in its name.
#[tokio::test]
async fn a_published_row_serves_the_ebs_performance_of_its_memory_optimized_type() {
    let (router, _engine) = ec2_query::emulator();
    for (case, instance_type, ebs, attachments) in [
        (
            "a size of that ladder below the width its bandwidth is dedicated at",
            "r6in.4xlarge",
            (12_500.0, 50_000.0, 25_000.0, 100_000.0),
            "27",
        ),
        (
            "the size whose published row carries four times the derived figures",
            "r6in.16xlarge",
            (50_000.0, 200_000.0, 50_000.0, 200_000.0),
            "27",
        ),
        (
            "the bare metal size, which reports what its host's own pool leaves",
            "r6in.metal",
            (100_000.0, 400_000.0, 100_000.0, 400_000.0),
            "31",
        ),
    ] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        assert_published_ebs(case, &body, ebs);
        let reported =
            required_instance_type_member(case, &body, &["ebsInfo", "maximumEbsAttachments"]);
        assert_eq!(
            reported, attachments,
            "case {case:?}: expected {instance_type} to hold {attachments} EBS volumes attached, \
             got {reported:?}"
        );
    }

    // The narrowest size's published share is 1,562.5 Mbps, which the integer bandwidth member
    // cannot hold: it reports the whole Mbps below it while the throughput member carries the
    // megabytes of the WHOLE figure, which is how the published table's two columns relate.
    let case = "the narrowest size, whose sustained share carries a fraction of an Mbps";
    let body = described_instance_type(case, &router, REGION, "r6in.large").await;
    for (member, expected) in [
        ("baselineBandwidthInMbps", 1_562.0),
        ("baselineIops", 6_250.0),
        ("baselineThroughputInMBps", 195.3125),
        ("maximumBandwidthInMbps", 25_000.0),
        ("maximumIops", 100_000.0),
    ] {
        let actual = instance_type_member_number(
            case,
            &body,
            &["ebsInfo", "ebsOptimizedInfo", member],
        );
        assert!(
            (actual - expected).abs() < FIGURE_TOLERANCE,
            "case {case:?}: expected r6in.large to report {member} {expected}, got {actual}"
        );
    }
}

/// One row of the accelerator table: what one size of the Ampere accelerated family publishes.
struct AcceleratorRow {
    case: &'static str,
    instance_type: &'static str,
    /// `GpuDeviceInfo$Count` and the memory of ONE device in MiB.
    gpus: (&'static str, i64),
    /// `InstanceTypeInfo$DedicatedHostsSupported`.
    dedicated_hosts: &'static str,
}

/// Rule: an accelerated type serves the accelerators AWS publishes for it, and the rest of its
/// published hardware beside them — the EBS performance of its own row, the limit its own EBS
/// hardware holds, the local devices the host carries and the Elastic Fabric Adapters of its cards
/// — none of which follows from the size multiplier in its name.
#[tokio::test]
async fn an_accelerated_row_serves_its_published_accelerators_and_hardware() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [AcceleratorRow; 2] = [
        AcceleratorRow {
            case: "the size that holds the whole Ampere host",
            instance_type: "p4d.24xlarge",
            gpus: ("8", 40_960),
            dedicated_hosts: "true",
        },
        AcceleratorRow {
            case: "the variant of it whose accelerators carry twice the memory",
            instance_type: "p4de.24xlarge",
            gpus: ("8", 81_920),
            dedicated_hosts: "false",
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let (count, memory_mib) = row.gpus;
        for (path, expected) in [
            (vec!["gpuInfo", "gpus", "item", "count"], count.to_string()),
            (
                vec!["gpuInfo", "gpus", "item", "name"],
                "A100".to_string(),
            ),
            (
                vec!["gpuInfo", "gpus", "item", "manufacturer"],
                "NVIDIA".to_string(),
            ),
            (
                vec!["gpuInfo", "gpus", "item", "logicalGpuCount"],
                count.to_string(),
            ),
            (
                vec!["gpuInfo", "gpus", "item", "memoryInfo", "sizeInMiB"],
                memory_mib.to_string(),
            ),
            // The total is the memory of one device times the devices the instance holds.
            (
                vec!["gpuInfo", "totalGpuMemoryInMiB"],
                (memory_mib * 8).to_string(),
            ),
            (
                vec!["ebsInfo", "attachmentLimitType"],
                "dedicated".to_string(),
            ),
            (
                vec!["ebsInfo", "maximumEbsAttachments"],
                "28".to_string(),
            ),
            (
                vec!["instanceStorageInfo", "disks", "item", "count"],
                "8".to_string(),
            ),
            (
                vec!["instanceStorageInfo", "disks", "item", "sizeInGB"],
                "1000".to_string(),
            ),
            (
                vec!["instanceStorageInfo", "totalSizeInGB"],
                "8000".to_string(),
            ),
            (
                vec!["networkInfo", "efaInfo", "maximumEfaInterfaces"],
                "4".to_string(),
            ),
            (
                vec!["networkInfo", "encryptionInTransitSupported"],
                "true".to_string(),
            ),
            (
                vec!["dedicatedHostsSupported"],
                row.dedicated_hosts.to_string(),
            ),
            // The virtual trusted platform module and the reboot migration are published per
            // hardware: this generation has neither.
            (vec!["nitroTpmSupport"], "unsupported".to_string()),
            (
                vec!["rebootMigrationSupport"],
                "unsupported".to_string(),
            ),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {} to report {path:?} {expected:?}, got {reported:?}",
                row.instance_type
            );
        }
        assert_published_ebs(case, &body, (19_000.0, 80_000.0, 19_000.0, 80_000.0));
        // Read as a number, so the claim is about the figure rather than about how many digits it
        // is written with: each instance holds WHOLE accelerators, one per partition.
        let partition = instance_type_member_number(
            case,
            &body,
            &["gpuInfo", "gpus", "item", "gpuPartitionSize"],
        );
        assert!(
            (partition - 1.0).abs() < FIGURE_TOLERANCE,
            "case {case:?}: expected {} to report gpuPartitionSize 1.0, got {partition}",
            row.instance_type
        );
        let workloads =
            reported_instance_type_list(case, &body, &["gpuInfo", "gpus", "item", "workloadSet"]);
        assert_eq!(
            workloads,
            vec!["ml-ai".to_string()],
            "case {case:?}: expected the accelerator of {} to publish the workloads it is offered \
             for, got {workloads:?}",
            row.instance_type
        );
        let boot_modes = reported_instance_type_list(case, &body, &["supportedBootModes"]);
        assert_eq!(
            boot_modes,
            vec!["legacy-bios".to_string()],
            "case {case:?}: expected {} to publish the boot modes of its own hardware, got \
             {boot_modes:?}",
            row.instance_type
        );
    }
}

/// The invariant behind a multi-card type's figures: a card of such a type is the instance's whole
/// network adapter rather than a share of it, so each card carries the figure the instance
/// publishes — on every family that has such a size, and on its bare metal form too.
#[tokio::test]
async fn every_card_of_a_multi_card_type_carries_the_instances_whole_figure() {
    let (router, _engine) = ec2_query::emulator();
    for (case, instance_type) in [
        ("the whole host of the extended-storage Intel ladder", "i7ie.48xlarge"),
        ("its bare metal form", "i7ie.metal-48xl"),
        ("the whole host of the extended-storage Graviton ladder", "i8ge.48xlarge"),
        ("its bare metal form", "i8ge.metal-48xl"),
        ("the whole host of the network optimized memory ladder", "r6in.32xlarge"),
        ("its bare metal form", "r6in.metal"),
        ("the whole host of the network optimized general purpose ladder", "m6in.32xlarge"),
    ] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let performance =
            required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        let published: f64 = performance
            .strip_suffix(" Gigabit")
            .unwrap_or_else(|| {
                panic!("case {case:?}: {instance_type} must publish a Gigabit figure, got {performance:?}")
            })
            .parse()
            .unwrap_or_else(|_| {
                panic!("case {case:?}: {instance_type} published {performance:?}, which is no figure")
            });
        let parsed = super::wire::document(case, &body);
        let network = parsed
            .descendants()
            .find(|node| node.is_element() && node.tag_name().name() == "networkInfo")
            .unwrap_or_else(|| panic!("case {case:?}: {instance_type} reports no networkInfo"));
        let cards = super::wire::set_items(network, "networkCards");
        assert!(
            cards.len() > 1,
            "case {case:?}: expected {instance_type} to carry several network cards, got \
             {} of them",
            cards.len()
        );
        for (index, entry) in cards.iter().enumerate() {
            for member in ["baselineBandwidthInGbps", "peakBandwidthInGbps"] {
                let text = super::wire::child_text(*entry, member).unwrap_or_else(|| {
                    panic!("case {case:?}: card {index} of {instance_type} reports no {member}")
                });
                let actual: f64 = text.parse().unwrap_or_else(|_| {
                    panic!("case {case:?}: {member} must be a number, got {text:?}")
                });
                assert!(
                    (actual - published).abs() < FIGURE_TOLERANCE,
                    "case {case:?}: expected card {index} of {instance_type} to carry the \
                     published {published} Gbps, got {actual}"
                );
            }
        }
    }
}

/// Rule: `VCpuInfo$ValidCores` is the list of core counts AWS publishes for the type, served as one
/// entry per count — the even counts on a size whose cores sit on two processor sockets, which take
/// them a pair at a time, and every count on a size whose cores are enabled one by one.
#[tokio::test]
async fn published_core_counts_are_served_as_the_list_of_the_type() {
    let (router, _engine) = ec2_query::emulator();
    let evens_from = |first: i64, cores: i64| -> Vec<i64> {
        (first..=cores).filter(|count| count % 2 == 0).collect()
    };
    for (case, instance_type, expected) in [
        (
            "the widest virtualized size of the frequency-optimized family",
            "m5zn.12xlarge",
            evens_from(2, 24),
        ),
        (
            "a narrower size of it, whose cores sit on the same two sockets",
            "m5zn.3xlarge",
            evens_from(2, 6),
        ),
        (
            "the bare metal size of that host, which takes any count",
            "m5zn.metal",
            (1..=24).collect(),
        ),
        (
            "a size of the network optimized memory ladder whose list starts above its step",
            "r6in.24xlarge",
            evens_from(4, 48),
        ),
        (
            "the size of that ladder that holds the whole host",
            "r6in.32xlarge",
            evens_from(4, 64),
        ),
        (
            "a narrower size of that ladder, whose cores are enabled one by one",
            "r6in.4xlarge",
            (1..=8).collect(),
        ),
    ] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported: Vec<i64> = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"])
            .iter()
            .map(|count| {
                count.parse().unwrap_or_else(|_| {
                    panic!("case {case:?}: a core count must be a number, got {count:?}")
                })
            })
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish validCores {expected:?}, got \
             {reported:?}"
        );
        // The widest count a type can be configured with is the cores it has.
        let default_cores =
            required_instance_type_member(case, &body, &["vCpuInfo", "defaultCores"]);
        assert_eq!(
            reported.last().map(i64::to_string),
            Some(default_cores.clone()),
            "case {case:?}: expected the last published count of {instance_type} to be its \
             {default_cores} cores, got {reported:?}"
        );
    }
}

/// Rule: the host features a type is offered are the published answers for that type's own
/// hardware — the boot modes its firmware is offered, how long its connection tracking holds an
/// established TCP connection, whether an enclave or a reboot migration is offered, the frequency
/// its processor sustains and whether its adapter carries ENA Express — rather than answers derived
/// from the hypervisor and the generation its name carries.
#[tokio::test]
async fn published_rows_serve_the_host_features_of_their_own_hardware() {
    let (router, _engine) = ec2_query::emulator();
    for (case, instance_type, path, expected) in [
        (
            "the established-TCP idle timeout of the newest hardware",
            "i8ge.6xlarge",
            vec![
                "networkInfo",
                "connectionTrackingConfiguration",
                "defaultTcpEstablishedTimeout",
            ],
            "350",
        ),
        (
            "the same timeout on the bare metal size of that host",
            "i8ge.metal-48xl",
            vec![
                "networkInfo",
                "connectionTrackingConfiguration",
                "defaultTcpEstablishedTimeout",
            ],
            "350",
        ),
        (
            "an enclave on the Graviton2 network optimized storage family",
            "im4gn.xlarge",
            vec!["nitroEnclavesSupport"],
            "unsupported",
        ),
        (
            "a reboot migration on that family, whose local data it cannot carry over",
            "im4gn.xlarge",
            vec!["rebootMigrationSupport"],
            "unsupported",
        ),
        (
            "the frequency its AWS Graviton2 processor sustains",
            "im4gn.xlarge",
            vec!["processorInfo", "sustainedClockSpeedInGhz"],
            "2.5",
        ),
        (
            "ENA Express on the size of it that holds the whole host",
            "im4gn.16xlarge",
            vec!["networkInfo", "enaSrdSupported"],
            "true",
        ),
        (
            "and on a size that carries too little of that host for its transport",
            "im4gn.large",
            vec!["networkInfo", "enaSrdSupported"],
            "false",
        ),
        (
            "ENA Express on the narrow Graviton4 share, below the first dedicated one",
            "i8ge.3xlarge",
            vec!["networkInfo", "enaSrdSupported"],
            "false",
        ),
        (
            "and on a wide share of that host, whose own figure carries the transport",
            "i8ge.12xlarge",
            vec!["networkInfo", "enaSrdSupported"],
            "true",
        ),
        (
            "the private addresses one interface of the Graviton4 3xlarge takes",
            "i8ge.3xlarge",
            vec!["networkInfo", "ipv4AddressesPerInterface"],
            "30",
        ),
    ] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = required_instance_type_member(case, &body, &path);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to report {path:?} {expected:?}, got \
             {reported:?}"
        );
    }
}

/// Rule: the boot modes a type publishes are its own hardware's — an AWS Graviton instance boots in
/// UEFI mode in every form, bare metal included, while the legacy BIOS mode is an x86 one.
#[tokio::test]
async fn published_boot_modes_are_the_modes_the_types_firmware_is_offered() {
    let (router, _engine) = ec2_query::emulator();
    for (case, instance_type, expected) in [
        (
            "the bare metal half-host size of the Graviton4 storage ladder",
            "i8ge.metal-24xl",
            vec!["uefi"],
        ),
        (
            "the bare metal whole-host size of it",
            "i8ge.metal-48xl",
            vec!["uefi"],
        ),
        (
            "a virtualized size of that ladder",
            "i8ge.6xlarge",
            vec!["uefi"],
        ),
        (
            "the bare metal size of the x86 ladder on the same width",
            "i7ie.metal-48xl",
            vec!["legacy-bios"],
        ),
        (
            "a virtualized x86 size, which is offered both modes",
            "i7ie.6xlarge",
            vec!["legacy-bios", "uefi"],
        ),
    ] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["supportedBootModes"]);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish supportedBootModes {expected:?}, \
             got {reported:?}"
        );
    }
}
