// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the network of the families carved out of the AWS
//! Graviton2 compute optimized host — the plain one and the one with local NVMe devices.
//!
//! The rule under test: the network bandwidth of an instance type is the published pair of its
//! OWN row — the baseline that row's "Baseline bandwidth" column states and the ceiling its
//! "Network performance" column names — so it is not the share of the host's bandwidth the
//! size's vCPUs stand for, and every family carved out of one host publishes the one column
//! (a size with local NVMe devices reports what the size of the same width without them
//! reports). The members that read that pair — the instance's `networkPerformance`, and its
//! card's `networkPerformance`, `baselineBandwidthInGbps` and `peakBandwidthInGbps` — are one
//! published fact read four ways, so no two of them may disagree; the queues the card gives
//! each interface are that adapter's published count, reported for every size.
//!
//! The table spans what the rule generalises over: both families on the host, and within each
//! the narrowest size, every size that bursts above what it sustains, the first size whose
//! share is dedicated, two wider dedicated shares, the whole host and the bare metal size —
//! including sizes no report of this defect named (`c6g.2xlarge`, `c6gd.12xlarge`). The
//! figures are the published network specifications of this host, which the catalog holds per
//! type (`crate::state::published_instance_type_facts`), and every call goes over the wire the
//! service speaks through the shared `super::ec2_query` harness.

use super::ec2_query::{
    described_instance_type, instance_type_member_number, required_instance_type_member,
};

/// The Region every call here is signed for: the published hardware of an instance type is the
/// same in every Region, so one covers the rule.
const REGION: &str = "us-west-2";

/// How close two published Gigabit figures have to be to be the same figure: the published
/// column writes at most three decimals.
const TOLERANCE: f64 = 0.001;

/// The vCPUs of the whole host these families are carved out of, which the share a size would
/// be given by its name is counted against.
const HOST_VCPUS: f64 = 64.0;

/// The Gigabit of that whole host, the other half of that share.
const HOST_GBPS: f64 = 25.0;

/// The ENA queues the adapter of this host's network card gives each interface
/// (`NetworkCardInfo$DefaultEnaQueueCountPerInterface`), which every size publishes whatever
/// its vCPUs.
const ENA_QUEUES_PER_INTERFACE: &str = "8";

/// One published row of the host's network specifications.
#[derive(Debug, Clone, Copy)]
struct NetworkRow {
    /// The case the row stands for, named in every assertion it fails.
    case: &'static str,
    /// The size, as its name reads after the family — the one text both families share.
    size: &'static str,
    /// The vCPUs the size runs with, which the share of the host its name would give is read
    /// from.
    vcpus: f64,
    /// The Gbps the published row states the size SUSTAINS.
    baseline_gbps: f64,
    /// The Gbps it can reach.
    peak_gbps: f64,
    /// Those two figures as the published "Network performance" column writes them.
    performance: &'static str,
}

/// The published network rows of the AWS Graviton2 compute optimized host, one per size.
///
/// Source: the "Network specifications" table of the families on that host, the column both of
/// them publish — which is why the rows carry the size alone and each family's types are read
/// off them in turn.
const NETWORK_ROWS: &[NetworkRow] = &[
    NetworkRow {
        case: "the narrowest size, which sustains more than its one vCPU's share",
        size: "medium",
        vcpus: 1.0,
        baseline_gbps: 0.5,
        peak_gbps: 10.0,
        performance: "Up to 10 Gigabit",
    },
    NetworkRow {
        case: "the size above it, whose baseline is its own row's",
        size: "large",
        vcpus: 2.0,
        baseline_gbps: 0.75,
        peak_gbps: 10.0,
        performance: "Up to 10 Gigabit",
    },
    NetworkRow {
        case: "a burst size whose baseline sits below its share of the host",
        size: "xlarge",
        vcpus: 4.0,
        baseline_gbps: 1.25,
        peak_gbps: 10.0,
        performance: "Up to 10 Gigabit",
    },
    NetworkRow {
        case: "the burst size whose baseline is a quarter of the ceiling it reaches",
        size: "2xlarge",
        vcpus: 8.0,
        baseline_gbps: 2.5,
        peak_gbps: 10.0,
        performance: "Up to 10 Gigabit",
    },
    NetworkRow {
        case: "the widest burst size, whose baseline is half that ceiling",
        size: "4xlarge",
        vcpus: 16.0,
        baseline_gbps: 5.0,
        peak_gbps: 10.0,
        performance: "Up to 10 Gigabit",
    },
    NetworkRow {
        case: "the first size whose share is dedicated, past the ceiling below it",
        size: "8xlarge",
        vcpus: 32.0,
        baseline_gbps: 12.0,
        peak_gbps: 12.0,
        performance: "12 Gigabit",
    },
    NetworkRow {
        case: "a wider dedicated share",
        size: "12xlarge",
        vcpus: 48.0,
        baseline_gbps: 20.0,
        peak_gbps: 20.0,
        performance: "20 Gigabit",
    },
    NetworkRow {
        case: "the virtualized size that holds the whole host",
        size: "16xlarge",
        vcpus: 64.0,
        baseline_gbps: HOST_GBPS,
        peak_gbps: HOST_GBPS,
        performance: "25 Gigabit",
    },
    NetworkRow {
        case: "the bare metal size of that width",
        size: "metal",
        vcpus: 64.0,
        baseline_gbps: HOST_GBPS,
        peak_gbps: HOST_GBPS,
        performance: "25 Gigabit",
    },
];

/// The families carved out of that host, as the published column is read for each: the plain
/// compute optimized one and the one with local NVMe devices.
const FAMILIES: [(&str, &str); 2] = [
    ("the family without local devices", "c6g"),
    ("the family with local NVMe devices", "c6gd"),
];

/// Rule: each size of each family on the host serves the published pair of its own row, through
/// every member that reads it, beside the queue count the host's adapter publishes.
#[tokio::test]
async fn both_families_serve_the_published_network_row_of_each_size() {
    let (router, _engine) = super::ec2_query::emulator();
    for (family_case, family) in FAMILIES {
        for row in NETWORK_ROWS {
            let case = format!("{family_case}: {}", row.case);
            let case = case.as_str();
            let instance_type = format!("{family}.{}", row.size);
            let body = described_instance_type(case, &router, REGION, &instance_type).await;
            let reported =
                required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
            assert_eq!(
                reported, row.performance,
                "case {case:?}: expected {instance_type} to report networkPerformance {:?}, got \
                 {reported:?}",
                row.performance
            );
            let card_performance = required_instance_type_member(
                case,
                &body,
                &["networkInfo", "networkCards", "item", "networkPerformance"],
            );
            assert_eq!(
                card_performance, row.performance,
                "case {case:?}: expected the card of {instance_type} to report the same \
                 networkPerformance {:?} as the instance, got {card_performance:?}",
                row.performance
            );
            for (member, expected) in [
                ("baselineBandwidthInGbps", row.baseline_gbps),
                ("peakBandwidthInGbps", row.peak_gbps),
            ] {
                let path = ["networkInfo", "networkCards", "item", member];
                let actual = instance_type_member_number(case, &body, &path);
                assert!(
                    (actual - expected).abs() < TOLERANCE,
                    "case {case:?}: expected the card of {instance_type} to report {member} \
                     {expected}, got {actual}"
                );
            }
            let path = [
                "networkInfo",
                "networkCards",
                "item",
                "defaultEnaQueueCountPerInterface",
            ];
            let queues = required_instance_type_member(case, &body, &path);
            assert_eq!(
                queues, ENA_QUEUES_PER_INTERFACE,
                "case {case:?}: expected the card of {instance_type} to give each interface \
                 {ENA_QUEUES_PER_INTERFACE} ENA queues, got {queues:?}"
            );
        }
    }
}

/// The invariant behind the rule: a published baseline is the row's own figure, so the sizes
/// that burst above what they sustain SERVE a baseline that is NOT the share of the host their
/// vCPUs stand for — and the two families serve one figure for a size rather than two.
#[tokio::test]
async fn a_published_baseline_is_not_the_size_s_share_of_the_host() {
    let (router, _engine) = super::ec2_query::emulator();
    for row in NETWORK_ROWS {
        let case = row.case;
        let share = HOST_GBPS * row.vcpus / HOST_VCPUS;
        let mut served = Vec::new();
        for (_, family) in FAMILIES {
            let instance_type = format!("{family}.{}", row.size);
            let body = described_instance_type(case, &router, REGION, &instance_type).await;
            let path = [
                "networkInfo",
                "networkCards",
                "item",
                "baselineBandwidthInGbps",
            ];
            served.push(instance_type_member_number(case, &body, &path));
        }
        let [plain, with_devices] = served[..] else {
            panic!("case {case:?}: expected one figure per family, got {served:?}")
        };
        assert!(
            (plain - with_devices).abs() < TOLERANCE,
            "case {case:?}: expected both families at this size to serve one published baseline, \
             got {plain} and {with_devices}"
        );
        assert!(
            (plain - row.baseline_gbps).abs() < TOLERANCE,
            "case {case:?}: expected the published baseline {}, got {plain}",
            row.baseline_gbps
        );
        // A size that bursts above what it sustains publishes a baseline of its own row, which
        // this host's ladder states away from the share the size's vCPUs stand for — so a figure
        // served at that share is the size formula rather than the published column.
        if row.peak_gbps > row.baseline_gbps {
            for (family_case, served) in [
                ("without local devices", plain),
                ("with them", with_devices),
            ] {
                assert!(
                    (served - share).abs() >= TOLERANCE,
                    "case {case:?}: expected the family {family_case} to serve a baseline away \
                     from the {share} Gbps share this size's vCPUs stand for, got {served}"
                );
            }
        }
    }
}

/// The narrowest size of the host takes the interfaces and the private addresses its own row
/// publishes — a count below the one the ladder's step would give it — and its card reports the
/// interfaces of the instance it belongs to.
#[tokio::test]
async fn the_narrowest_size_publishes_the_interface_counts_of_its_own_row() {
    let (router, _engine) = super::ec2_query::emulator();
    for (family_case, family) in FAMILIES {
        let case = format!("{family_case}: the narrowest size");
        let case = case.as_str();
        let instance_type = format!("{family}.medium");
        let body = described_instance_type(case, &router, REGION, &instance_type).await;
        for (path, expected) in [
            (vec!["networkInfo", "maximumNetworkInterfaces"], "2"),
            (vec!["networkInfo", "ipv4AddressesPerInterface"], "4"),
            (vec!["networkInfo", "ipv6AddressesPerInterface"], "4"),
            (
                vec![
                    "networkInfo",
                    "networkCards",
                    "item",
                    "maximumNetworkInterfaces",
                ],
                "2",
            ),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {instance_type} to report {path:?} {expected:?}, got \
                 {reported:?}"
            );
        }
    }
}
