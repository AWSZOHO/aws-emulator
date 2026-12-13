// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for two published facts no reading of an instance type's
//! NAME produces: the network figures a family with local NVMe devices publishes, and the EBS
//! and ENA queue figures of a network optimized family's rows.
//!
//! The rule under test: every member `DescribeInstanceTypes` reports about an instance type is
//! the figure AWS publishes for THAT type, held per type in the catalog
//! (`crate::state::published_instance_type_facts`) rather than computed from the size multiplier
//! in its name. Two consequences of it, each driven over the wire the service speaks:
//!
//! 1. Two families on ONE host publish that host's network figures alike at every size: a family
//!    whose hardware is its sibling's with local NVMe devices added differs from it in its local
//!    store, not in the bandwidth, the interfaces, the addresses or the ENA queues of the host
//!    they share. So a size of one and the size of the same width of the other report the same
//!    network members — which no arithmetic over one of the two names yields, the figures being
//!    the host's published rows.
//! 2. A row's EBS-optimized figures and the ENA queues its interfaces are given are its own
//!    published ones: the MB/s column of a row is the figure the published table writes rather
//!    than a division of the Mbps one, and the queue count climbs with the size up to the count
//!    the host's adapter carries.
//!
//! The core counts a size whose cores span several memory domains publishes
//! (`VCpuInfo$ValidCores`), the third consequence of the same rule, are the
//! `published_fourth_generation_amd_compute_rows` suite's own table and are not re-asserted
//! here.
//!
//! The rows of each table differ along what its rule generalises over: the size's place on the
//! ladder (the narrowest size, the burst sizes, the first dedicated share, a third of the host,
//! half of it, the whole of it and the bare metal size of that width), and where a published
//! figure stops following the share (the queue count's ceiling, a rounded MB/s column).

use super::ec2_query::{
    self, described_instance_type, instance_type_member_number, reported_instance_type_member,
};

/// The Region every call here is signed for: the published hardware of an instance type is the
/// same in every Region, so one Region covers the rules.
const REGION: &str = "us-west-2";

/// How close two published figures have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.0001;

/// The members of `NetworkInfo` two families on one host must report alike.
const INSTANCE_NETWORK_MEMBERS: &[&str] = &[
    "networkPerformance",
    "maximumNetworkInterfaces",
    "ipv4AddressesPerInterface",
    "ipv6AddressesPerInterface",
];

/// And the members of ONE `NetworkCardInfo` of those families' sizes.
const CARD_MEMBERS: &[&str] = &[
    "networkPerformance",
    "maximumNetworkInterfaces",
    "baselineBandwidthInGbps",
    "peakBandwidthInGbps",
    "defaultEnaQueueCountPerInterface",
    "maximumEnaQueueCount",
    "maximumEnaQueueCountPerInterface",
    "additionalFlexibleNetworkInterfaces",
];

/// Rule 1: the family with local NVMe devices publishes its sibling's network figures at every
/// size, the two being one host — and still differs from it in the store that makes it the `d`
/// family, so the two rows are not one row read twice.
#[tokio::test]
async fn the_storage_family_publishes_its_siblings_network_figures() {
    let (router, _engine) = ec2_query::emulator();
    // Every size of the ladder, from the narrowest to the bare metal size of a whole host.
    let sizes = [
        "medium",
        "large",
        "xlarge",
        "2xlarge",
        "4xlarge",
        "8xlarge",
        "12xlarge",
        "16xlarge",
        "24xlarge",
        "48xlarge",
        "metal-48xl",
    ];
    for size in sizes {
        let case = size;
        let (plain, storage) = (format!("c9g.{size}"), format!("c9gd.{size}"));
        let left = described_instance_type(case, &router, REGION, &plain).await;
        let right = described_instance_type(case, &router, REGION, &storage).await;

        for member in INSTANCE_NETWORK_MEMBERS {
            let path = ["networkInfo", member];
            let (reported, sibling) = (
                reported_instance_type_member(case, &left, &path),
                reported_instance_type_member(case, &right, &path),
            );
            // Both report the member at all: an absent pair is no parity.
            assert!(
                reported.is_some(),
                "case {case:?}: expected {plain} to report networkInfo {member}, got nothing"
            );
            assert_eq!(
                sibling, reported,
                "case {case:?}: {storage} and {plain} are one host, so both must report \
                 networkInfo {member} {reported:?}, got {sibling:?}"
            );
        }
        for member in CARD_MEMBERS {
            let path = ["networkInfo", "networkCards", "item", member];
            let (reported, sibling) = (
                reported_instance_type_member(case, &left, &path),
                reported_instance_type_member(case, &right, &path),
            );
            assert!(
                reported.is_some(),
                "case {case:?}: expected the card of {plain} to report {member}, got nothing"
            );
            assert_eq!(
                sibling, reported,
                "case {case:?}: the card of {storage} and the card of {plain} are one adapter, \
                 so both must report {member} {reported:?}, got {sibling:?}"
            );
        }

        // The `d` is the local store, which is what the two families DO differ in: a row that
        // reported its sibling's every member would not be the type's own row.
        let store = ["instanceStorageInfo", "totalSizeInGB"];
        assert_eq!(
            reported_instance_type_member(case, &left, &store),
            None,
            "case {case:?}: {plain} carries no local store"
        );
        let reported = instance_type_member_number(case, &right, &store);
        assert!(
            reported > 0.0,
            "case {case:?}: expected {storage} to publish the local store its `d` names, got \
             {reported}"
        );
    }
}

/// One row of the network optimized Graviton2 table: a size, its vCPUs, the two published
/// readings of the bandwidth its EBS volumes sustain, the ENA queues each of its interfaces is
/// given and the Gigabit its card sustains.
struct NetworkOptimizedRow {
    case: &'static str,
    instance_type: &'static str,
    /// The vCPUs the size runs with, which its queue count climbs with up to the adapter's own.
    vcpus: i64,
    /// `EbsOptimizedInfo$BaselineBandwidthInMbps` and `$BaselineThroughputInMBps`, the two
    /// columns of one published row.
    ebs_baseline: (f64, f64),
    /// `NetworkCardInfo$DefaultEnaQueueCountPerInterface`.
    queues: f64,
    /// `NetworkCardInfo$BaselineBandwidthInGbps`.
    card_baseline_gbps: f64,
}

/// The ENA queues the adapter of that host's network card carries: the count the sizes whose
/// vCPUs reach it publish, each narrower size publishing its own vCPUs instead.
const NETWORK_OPTIMIZED_QUEUE_CEILING: i64 = 32;

/// The published rows of the network optimized Graviton2 compute family, whose "Amazon EBS
/// optimized instance types" and "Network performance" rows are the family's own: the MB/s column
/// of the `xlarge` is the published 296.88 rather than the 296.875 its Mbps column divides into,
/// and the Gigabit a size sustains is the published figure rather than its share of the host.
const NETWORK_OPTIMIZED_ROWS: &[NetworkOptimizedRow] = &[
    NetworkOptimizedRow {
        case: "the narrowest size, given one queue per vCPU",
        instance_type: "c6gn.medium",
        vcpus: 1,
        ebs_baseline: (760.0, 95.0),
        queues: 1.0,
        card_baseline_gbps: 1.6,
    },
    NetworkOptimizedRow {
        case: "the size above it",
        instance_type: "c6gn.large",
        vcpus: 2,
        ebs_baseline: (1_235.0, 154.375),
        queues: 2.0,
        card_baseline_gbps: 3.0,
    },
    NetworkOptimizedRow {
        case: "the size whose published MB/s column is rounded, not divided",
        instance_type: "c6gn.xlarge",
        vcpus: 4,
        ebs_baseline: (2_375.0, 296.88),
        queues: 4.0,
        card_baseline_gbps: 6.3,
    },
    NetworkOptimizedRow {
        case: "a burst size",
        instance_type: "c6gn.2xlarge",
        vcpus: 8,
        ebs_baseline: (4_750.0, 593.75),
        queues: 8.0,
        card_baseline_gbps: 12.5,
    },
    NetworkOptimizedRow {
        case: "the first size whose share of the network is dedicated",
        instance_type: "c6gn.4xlarge",
        vcpus: 16,
        ebs_baseline: (9_500.0, 1_187.5),
        queues: 16.0,
        card_baseline_gbps: 25.0,
    },
    NetworkOptimizedRow {
        case: "the first size whose vCPUs reach the adapter's queue count",
        instance_type: "c6gn.8xlarge",
        vcpus: 32,
        ebs_baseline: (19_000.0, 2_375.0),
        queues: 32.0,
        card_baseline_gbps: 50.0,
    },
    NetworkOptimizedRow {
        case: "a size above that count, which publishes the adapter's own",
        instance_type: "c6gn.12xlarge",
        vcpus: 48,
        ebs_baseline: (28_500.0, 3_562.5),
        queues: 32.0,
        card_baseline_gbps: 75.0,
    },
    NetworkOptimizedRow {
        case: "the size that holds the whole network optimized host",
        instance_type: "c6gn.16xlarge",
        vcpus: 64,
        ebs_baseline: (38_000.0, 4_750.0),
        queues: 32.0,
        card_baseline_gbps: 100.0,
    },
];

/// Rule 2: each of those rows is served as published — and the queue count a size REPORTS is its
/// own vCPUs up to the count its adapter carries, which is the invariant the ladder stands on.
#[tokio::test]
async fn the_network_optimized_rows_are_served_as_published() {
    let (router, _engine) = ec2_query::emulator();
    for row in NETWORK_OPTIMIZED_ROWS {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let (baseline_mbps, baseline_m_bps) = row.ebs_baseline;
        let queue_path = [
            "networkInfo",
            "networkCards",
            "item",
            "defaultEnaQueueCountPerInterface",
        ];
        for (path, expected) in [
            (
                vec!["ebsInfo", "ebsOptimizedInfo", "baselineBandwidthInMbps"],
                baseline_mbps,
            ),
            (
                vec!["ebsInfo", "ebsOptimizedInfo", "baselineThroughputInMBps"],
                baseline_m_bps,
            ),
            (queue_path.to_vec(), row.queues),
            (
                vec![
                    "networkInfo",
                    "networkCards",
                    "item",
                    "baselineBandwidthInGbps",
                ],
                row.card_baseline_gbps,
            ),
        ] {
            let actual = instance_type_member_number(case, &body, &path);
            assert!(
                (actual - expected).abs() < FIGURE_TOLERANCE,
                "case {case:?}: expected {} to report {path:?} {expected}, got {actual}",
                row.instance_type
            );
        }
        // The invariant behind the queue ladder, asserted against what the type REPORTED: an
        // interface is given one queue per vCPU of its instance, up to the adapter's own count.
        let reported = instance_type_member_number(case, &body, &queue_path);
        let expected = row.vcpus.min(NETWORK_OPTIMIZED_QUEUE_CEILING) as f64;
        assert!(
            (reported - expected).abs() < FIGURE_TOLERANCE,
            "case {case:?}: expected the {} vCPU size to be given {expected} queues per \
             interface, the fewer of its vCPUs and its adapter's \
             {NETWORK_OPTIMIZED_QUEUE_CEILING}, got {reported}",
            row.vcpus
        );
    }
}
