// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the fifth generation Intel families that share one
//! host — the memory optimized ladder and the general purpose ladder beside it.
//!
//! The rule under test: the EBS-optimized performance, the network column, the ENA queues an
//! interface is given, the core counts a caller may configure, the generation status and the
//! Dedicated Host offer of an instance type are FACTS AWS publishes for that type, so each is
//! read off the type's own catalog row rather than computed from the size multiplier in its
//! name. Two consequences the tables below hold the service to:
//!
//! 1. A ladder's published figures do not stand in the ratio of its sizes: the four narrowest
//!    sizes publish a baseline they burst above up to one shared ceiling, the slope of the
//!    sustained figure CHANGES at the size whose share of the host is dedicated, and the queue
//!    count one interface is given is the adapter's at every size whatever its vCPUs.
//! 2. Two families on ONE host publish ONE set of those figures: a memory optimized size and the
//!    general purpose size of the same width report the same EBS row, the same network column
//!    and the same queue count, differing only in the memory the ladder gives them.
//!
//! The figures asserted here are AWS's published ones for this host — the "Amazon EBS optimized
//! instance types" table, the families' specification pages (network bandwidth and ENA queues),
//! the "CPU cores and threads per CPU core per instance type" table, "Instance volume limits"
//! and "Boot modes" — held in `crate::state`'s per-type catalog, which is the one site of them.
//!
//! Every call goes over the wire the service speaks, through the shared `super::ec2_query`
//! harness. The rows differ along what the rule generalises over: the place of a size on its
//! ladder (the narrowest, the sizes under the shared ceiling, the first size with a dedicated
//! share, the largest virtualized one, the one that holds the whole host), the family (memory
//! optimized and the general purpose family sharing its host), and the generation status
//! (previous generation against a current generation control). The general purpose sizes and
//! the control type are entries the issue behind this suite did not name.

use super::ec2_query::{
    self, assert_published_ebs, described_instance_type, instance_type_member_number,
    reported_instance_type_list, required_instance_type_member,
};

/// The Region every call here is signed for. The published hardware of an instance type is the
/// same in every Region, so one Region covers the rule.
const REGION: &str = "us-west-2";

/// How close two published figures in Gbps have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.0001;

/// The member path of one figure of the first (and, for every type here, only) network card.
fn card(member: &str) -> [&str; 4] {
    ["networkInfo", "networkCards", "item", member]
}

/// One row of the EBS table: the four figures `(sustained Mbps, sustained IOPS, Mbps reached,
/// IOPS reached)` AWS publishes for the type.
struct EbsRow {
    case: &'static str,
    instance_type: &'static str,
    ebs: (f64, f64, f64, f64),
}

/// Rule 1 and 2, on the EBS-optimized rows: each size serves the four figures its own published
/// row carries, and the general purpose size of the same width on the same host serves the same
/// four.
#[tokio::test]
async fn the_fifth_generation_intel_host_serves_its_published_ebs_rows() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [EbsRow; 12] = [
        EbsRow {
            case: "the narrowest memory optimized size, which bursts above its baseline",
            instance_type: "r5.large",
            ebs: (650.0, 3_600.0, 4_750.0, 18_750.0),
        },
        EbsRow {
            case: "the step above it, whose baseline is not twice the narrowest one's",
            instance_type: "r5.xlarge",
            ebs: (1_150.0, 6_000.0, 4_750.0, 18_750.0),
        },
        EbsRow {
            case: "a size still held to the ladder's shared ceiling",
            instance_type: "r5.2xlarge",
            ebs: (2_300.0, 12_000.0, 4_750.0, 18_750.0),
        },
        EbsRow {
            case: "the first size whose share of the host is dedicated",
            instance_type: "r5.4xlarge",
            ebs: (4_750.0, 18_750.0, 4_750.0, 18_750.0),
        },
        EbsRow {
            case: "a dedicated size above it, where the slope of the ladder changes",
            instance_type: "r5.8xlarge",
            ebs: (6_800.0, 30_000.0, 6_800.0, 30_000.0),
        },
        EbsRow {
            case: "the width the ladder added later, between the eighth and the sixteenth",
            instance_type: "r5.12xlarge",
            ebs: (9_500.0, 40_000.0, 9_500.0, 40_000.0),
        },
        EbsRow {
            case: "a wider dedicated size",
            instance_type: "r5.16xlarge",
            ebs: (13_600.0, 60_000.0, 13_600.0, 60_000.0),
        },
        EbsRow {
            case: "the largest virtualized size, which takes the whole host's figures",
            instance_type: "r5.24xlarge",
            ebs: (19_000.0, 80_000.0, 19_000.0, 80_000.0),
        },
        EbsRow {
            case: "the size that IS the host",
            instance_type: "r5.metal",
            ebs: (19_000.0, 80_000.0, 19_000.0, 80_000.0),
        },
        EbsRow {
            case: "the general purpose size of the narrowest width on the same host",
            instance_type: "m5.large",
            ebs: (650.0, 3_600.0, 4_750.0, 18_750.0),
        },
        EbsRow {
            case: "the general purpose size of a dedicated width on the same host",
            instance_type: "m5.8xlarge",
            ebs: (6_800.0, 30_000.0, 6_800.0, 30_000.0),
        },
        EbsRow {
            case: "the general purpose size that IS the host",
            instance_type: "m5.metal",
            ebs: (19_000.0, 80_000.0, 19_000.0, 80_000.0),
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        assert_published_ebs(case, &body, row.ebs);
    }
}

/// One row of the network table: the published column of the type, the pair of Gbps figures
/// behind it, and the ENA queues one of its interfaces is given.
struct NetworkRow {
    case: &'static str,
    instance_type: &'static str,
    performance: &'static str,
    baseline_gbps: f64,
    peak_gbps: f64,
}

/// The ENA queues one interface of any size of this host is given by default: a figure of the
/// adapter rather than of the size, so every row of the table below expects it.
const HOST_ENA_QUEUES: &str = "8";

/// Rule 1 and 2, on the network column: the words of the column, the two Gbps figures the card
/// carries and the queue count one interface is given are the type's published ones, and the
/// general purpose size of the same width reports the same three.
#[tokio::test]
async fn the_fifth_generation_intel_host_serves_its_published_network_column() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [NetworkRow; 8] = [
        NetworkRow {
            case: "the narrowest memory optimized size, which bursts to the shared ceiling",
            instance_type: "r5.large",
            performance: "Up to 10 Gigabit",
            baseline_gbps: 0.75,
            peak_gbps: 10.0,
        },
        NetworkRow {
            case: "a size whose sustained share is still under that ceiling",
            instance_type: "r5.2xlarge",
            performance: "Up to 10 Gigabit",
            baseline_gbps: 2.5,
            peak_gbps: 10.0,
        },
        NetworkRow {
            case: "the size that sustains the ceiling it used to burst to",
            instance_type: "r5.8xlarge",
            performance: "10 Gigabit",
            baseline_gbps: 10.0,
            peak_gbps: 10.0,
        },
        NetworkRow {
            case: "the width above it, whose column is neither the one below nor twice it",
            instance_type: "r5.12xlarge",
            performance: "12 Gigabit",
            baseline_gbps: 12.0,
            peak_gbps: 12.0,
        },
        NetworkRow {
            case: "a wider size of the same ladder",
            instance_type: "r5.16xlarge",
            performance: "20 Gigabit",
            baseline_gbps: 20.0,
            peak_gbps: 20.0,
        },
        NetworkRow {
            case: "the size that IS the host",
            instance_type: "r5.metal",
            performance: "25 Gigabit",
            baseline_gbps: 25.0,
            peak_gbps: 25.0,
        },
        NetworkRow {
            case: "the general purpose size of the narrowest width on the same host",
            instance_type: "m5.large",
            performance: "Up to 10 Gigabit",
            baseline_gbps: 0.75,
            peak_gbps: 10.0,
        },
        NetworkRow {
            case: "the general purpose size of the added width on the same host",
            instance_type: "m5.12xlarge",
            performance: "12 Gigabit",
            baseline_gbps: 12.0,
            peak_gbps: 12.0,
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let reported =
            required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            reported, row.performance,
            "case {case:?}: expected {} to report networkPerformance {:?}, got {reported:?}",
            row.instance_type, row.performance
        );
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
        let queues =
            required_instance_type_member(case, &body, &card("defaultEnaQueueCountPerInterface"));
        assert_eq!(
            queues, HOST_ENA_QUEUES,
            "case {case:?}: expected the card of {} to report \
             defaultEnaQueueCountPerInterface {HOST_ENA_QUEUES:?}, got {queues:?}",
            row.instance_type
        );
    }
}

/// One row of the generation table: whether the type is the latest generation of its family,
/// whether a Dedicated Host runs it, and the core counts it publishes.
struct GenerationRow {
    case: &'static str,
    instance_type: &'static str,
    current_generation: &'static str,
    valid_cores: &'static [&'static str],
}

/// Rule 1, on the facts that are not figures: the generation status is AWS's published reading
/// of the family rather than the digit in the name, a Dedicated Host runs every size of this
/// host including the one that IS the host, and the core counts are the published list of the
/// size.
#[tokio::test]
async fn the_fifth_generation_intel_host_publishes_its_generation_and_core_counts() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [GenerationRow; 5] = [
        GenerationRow {
            case: "the narrowest memory optimized size, whose one core is its only count",
            instance_type: "r5.large",
            current_generation: "false",
            valid_cores: &["1"],
        },
        GenerationRow {
            case: "the step above it, whose counts go up in twos from two",
            instance_type: "r5.xlarge",
            current_generation: "false",
            valid_cores: &["2"],
        },
        GenerationRow {
            case: "a middle size of that ladder",
            instance_type: "r5.4xlarge",
            current_generation: "false",
            valid_cores: &["2", "4", "6", "8"],
        },
        GenerationRow {
            case: "the largest virtualized size, whose counts start at a quarter of its own",
            instance_type: "r5.24xlarge",
            current_generation: "false",
            valid_cores: &[
                "4", "6", "8", "10", "12", "14", "16", "18", "20", "22", "24", "26", "28", "30",
                "32", "34", "36", "38", "40", "42", "44", "46", "48",
            ],
        },
        GenerationRow {
            case: "the general purpose size of the same width on the same host",
            instance_type: "m5.4xlarge",
            current_generation: "false",
            valid_cores: &["2", "4", "6", "8"],
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let generation = required_instance_type_member(case, &body, &["currentGeneration"]);
        assert_eq!(
            generation, row.current_generation,
            "case {case:?}: expected {} to report currentGeneration {:?}, got {generation:?}",
            row.instance_type, row.current_generation
        );
        let hosts = required_instance_type_member(case, &body, &["dedicatedHostsSupported"]);
        assert_eq!(
            hosts, "true",
            "case {case:?}: expected {} to be offered on a Dedicated Host, got {hosts:?}",
            row.instance_type
        );
        let cores = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        assert_eq!(
            cores, row.valid_cores,
            "case {case:?}: expected {} to publish validCores {:?}, got {cores:?}",
            row.instance_type, row.valid_cores
        );
        // The published default is one of the counts the type can be configured with.
        let default = required_instance_type_member(case, &body, &["vCpuInfo", "defaultCores"]);
        assert!(
            cores.contains(&default),
            "case {case:?}: expected the published counts {cores:?} of {} to carry its default \
             {default:?}",
            row.instance_type
        );
    }

    // The control: the generation status is the published reading of the FAMILY, so the
    // generation that followed this host reports the other answer for the same widths.
    for (case, instance_type) in [(
        "the memory optimized family of the next generation",
        "r6i.4xlarge",
    )] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let generation = required_instance_type_member(case, &body, &["currentGeneration"]);
        assert_eq!(
            generation, "true",
            "case {case:?}: expected {instance_type} to report currentGeneration \"true\", got \
             {generation:?}"
        );
    }
}

/// Rule 1 on the size that holds the WHOLE host: its volumes come out of the larger attachment
/// pool a whole host carries, it boots the legacy BIOS alone — no hypervisor is there to present
/// UEFI — and CloudWatch action based recovery is offered on it, none of which the width of the
/// size says.
#[tokio::test]
async fn the_bare_metal_size_of_that_host_publishes_its_own_host_facts() {
    let (router, _engine) = ec2_query::emulator();
    for (case, instance_type) in [
        ("the memory optimized size that IS the host", "r5.metal"),
        ("the general purpose size that IS the host", "m5.metal"),
    ] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let attachments =
            required_instance_type_member(case, &body, &["ebsInfo", "maximumEbsAttachments"]);
        assert_eq!(
            attachments, "31",
            "case {case:?}: expected {instance_type} to report maximumEbsAttachments \"31\", got \
             {attachments:?}"
        );
        let modes = reported_instance_type_list(case, &body, &["supportedBootModes"]);
        assert_eq!(
            modes,
            ["legacy-bios"],
            "case {case:?}: expected {instance_type} to publish supportedBootModes \
             [\"legacy-bios\"], got {modes:?}"
        );
        let recovery = required_instance_type_member(case, &body, &["autoRecoverySupported"]);
        assert_eq!(
            recovery, "true",
            "case {case:?}: expected {instance_type} to report autoRecoverySupported \"true\", got \
             {recovery:?}"
        );
    }
}
