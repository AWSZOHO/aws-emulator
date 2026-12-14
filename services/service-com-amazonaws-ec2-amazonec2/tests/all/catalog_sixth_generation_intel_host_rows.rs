// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the ENA queue figures and the card bandwidth of the
//! families that share the 3rd generation Intel Xeon Scalable host.
//!
//! The rule under test: the figures of an instance type's network adapter — the queues one of its
//! interfaces is given, the queues one card holds, the most queues one interface may be given, the
//! interfaces a card takes once those queues are configured, and the two Gbps figures the card
//! carries — are FACTS AWS publishes per instance type, so each is read off the type's own catalog
//! row. Two consequences the tables below hold the service to:
//!
//! 1. They are figures of the HOST's adapter: the general purpose and the compute optimized
//!    family of one width on one host publish the same ones, whether or not the type carries local
//!    devices, and a member the catalog publishes is reported rather than left out.
//! 2. A size that holds the WHOLE host answers them differently: its guest drives the adapter
//!    itself, so the ceiling one interface may be given is published while the card's own queue
//!    total is not, the queue count cannot be reconfigured at all, and its volumes come out of the
//!    larger attachment pool a whole host carries.
//!
//! The figures asserted here are AWS's published ones for this host — its families' specification
//! pages, the published ENA queue counts of their adapter and "Instance volume limits" — held in
//! `crate::state`'s per-type catalog, which is the one site of them.
//!
//! Every call goes over the wire the service speaks, through the shared `super::ec2_query`
//! harness. The rows differ along what the rule generalises over: the place of a size on its
//! ladder (the narrowest, the widths whose queue total still grows, the ones held at the card's
//! total, the one that holds the whole host), the family (general purpose with and without local
//! devices, compute optimized with and without them), and whether a hypervisor is under the guest.
//! The compute optimized types are entries the issue behind this suite did not name.

use super::ec2_query::{
    self, described_instance_type, instance_type_member_number, reported_instance_type_member,
    required_instance_type_member,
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

/// One row of the queue table: what one width of this host publishes for its card.
struct QueueRow {
    case: &'static str,
    /// The general purpose and the compute optimized type of this width, which publish the same
    /// figures because they are the same hardware.
    instance_types: [&'static str; 2],
    /// `NetworkCardInfo$MaximumEnaQueueCount`.
    card_queues: &'static str,
    /// `NetworkCardInfo$MaximumEnaQueueCountPerInterface`.
    queues_per_interface: &'static str,
    /// `NetworkCardInfo$BaselineBandwidthInGbps` and `$PeakBandwidthInGbps`.
    baseline_gbps: f64,
    peak_gbps: f64,
}

/// Rule 1: each width of this host serves the queue figures and the bandwidth pair its published
/// row carries, and the two families of that width serve the same ones.
#[tokio::test]
async fn one_host_serves_one_published_queue_ladder_to_its_families() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [QueueRow; 7] = [
        QueueRow {
            case: "the narrowest width, whose ceiling is its own two vCPUs",
            instance_types: ["m6i.large", "c6i.large"],
            card_queues: "6",
            queues_per_interface: "2",
            baseline_gbps: 0.781,
            peak_gbps: 12.5,
        },
        QueueRow {
            case: "the width above it, whose ceiling is its four vCPUs",
            instance_types: ["m6i.xlarge", "c6i.xlarge"],
            card_queues: "16",
            queues_per_interface: "4",
            baseline_gbps: 1.562,
            peak_gbps: 12.5,
        },
        QueueRow {
            case: "the width whose interfaces are each given the adapter's full count",
            instance_types: ["m6i.2xlarge", "c6i.2xlarge"],
            card_queues: "32",
            queues_per_interface: "8",
            baseline_gbps: 3.125,
            peak_gbps: 12.5,
        },
        QueueRow {
            case: "the width that first holds the card's whole queue total",
            instance_types: ["m6i.4xlarge", "c6i.4xlarge"],
            card_queues: "64",
            queues_per_interface: "16",
            baseline_gbps: 6.25,
            peak_gbps: 12.5,
        },
        QueueRow {
            case: "the width whose share of the host is dedicated, at the adapter's ceiling",
            instance_types: ["m6i.8xlarge", "c6i.8xlarge"],
            card_queues: "64",
            queues_per_interface: "32",
            baseline_gbps: 12.5,
            peak_gbps: 12.5,
        },
        QueueRow {
            case: "a wider width, still holding the same queue total",
            instance_types: ["m6i.12xlarge", "c6i.12xlarge"],
            card_queues: "64",
            queues_per_interface: "32",
            baseline_gbps: 18.75,
            peak_gbps: 18.75,
        },
        QueueRow {
            case: "the width that takes fifteen interfaces, whose total grows with them",
            instance_types: ["m6i.16xlarge", "c6i.16xlarge"],
            card_queues: "120",
            queues_per_interface: "32",
            baseline_gbps: 25.0,
            peak_gbps: 25.0,
        },
    ];

    for row in rows {
        let case = row.case;
        for instance_type in row.instance_types {
            let body = described_instance_type(case, &router, REGION, instance_type).await;
            for (member, expected) in [
                ("maximumEnaQueueCount", row.card_queues),
                ("maximumEnaQueueCountPerInterface", row.queues_per_interface),
            ] {
                let reported = required_instance_type_member(case, &body, &card(member));
                assert_eq!(
                    reported, expected,
                    "case {case:?}: expected the card of {instance_type} to report {member} \
                     {expected:?}, got {reported:?}"
                );
            }
            // "In addition to the base number specified by maximumNetworkInterfaces": this host's
            // cards take no interfaces beyond the ones the type publishes, which is a figure
            // rather than an absence.
            let additional = required_instance_type_member(
                case,
                &body,
                &card("additionalFlexibleNetworkInterfaces"),
            );
            assert_eq!(
                additional, "0",
                "case {case:?}: expected the card of {instance_type} to report \
                 additionalFlexibleNetworkInterfaces \"0\", got {additional:?}"
            );
            for (member, expected) in [
                ("baselineBandwidthInGbps", row.baseline_gbps),
                ("peakBandwidthInGbps", row.peak_gbps),
            ] {
                let actual = instance_type_member_number(case, &body, &card(member));
                assert!(
                    (actual - expected).abs() < FIGURE_TOLERANCE,
                    "case {case:?}: expected the card of {instance_type} to report {member} \
                     {expected}, got {actual}"
                );
            }
        }
    }
}

/// Rule 1 on the local-device variants: a family that carries local NVMe devices sits on the same
/// host, so it publishes the same adapter figures as the family without them.
#[tokio::test]
async fn the_local_device_families_of_that_host_publish_its_queue_figures() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, &str, &str); 4] = [
        (
            "the general purpose NVMe family at the narrowest width",
            "m6id.large",
            "6",
            "2",
        ),
        (
            "the general purpose NVMe family at a dedicated width",
            "m6id.12xlarge",
            "64",
            "32",
        ),
        (
            "the compute optimized NVMe family at the narrowest width",
            "c6id.large",
            "6",
            "2",
        ),
        (
            "the compute optimized NVMe family at a dedicated width",
            "c6id.12xlarge",
            "64",
            "32",
        ),
    ];

    for (case, instance_type, card_queues, per_interface) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (member, expected) in [
            ("maximumEnaQueueCount", card_queues),
            ("maximumEnaQueueCountPerInterface", per_interface),
        ] {
            let reported = required_instance_type_member(case, &body, &card(member));
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the card of {instance_type} to report {member} \
                 {expected:?}, got {reported:?}"
            );
        }
        // The adapter takes a configurable number of queues wherever a hypervisor is there to
        // configure it.
        let flexible =
            required_instance_type_member(case, &body, &["networkInfo", "flexibleEnaQueuesSupport"]);
        assert_eq!(
            flexible, "supported",
            "case {case:?}: expected {instance_type} to report flexibleEnaQueuesSupport \
             \"supported\", got {flexible:?}"
        );
    }
}

/// Rule 2: the size that holds the whole host publishes the per-interface ceiling ALONE, reports
/// that its queue count cannot be reconfigured, and takes the attachments of a whole host.
#[tokio::test]
async fn a_whole_host_size_publishes_no_card_queue_total_and_no_flexible_queues() {
    let (router, _engine) = ec2_query::emulator();
    for (case, instance_type) in [
        ("the general purpose size that IS the host", "m6i.metal"),
        ("its local-device sibling", "m6id.metal"),
        ("the compute optimized size that IS the host", "c6i.metal"),
    ] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let ceiling =
            required_instance_type_member(case, &body, &card("maximumEnaQueueCountPerInterface"));
        assert_eq!(
            ceiling, "32",
            "case {case:?}: expected the card of {instance_type} to report \
             maximumEnaQueueCountPerInterface \"32\", got {ceiling:?}"
        );
        let total = reported_instance_type_member(case, &body, &card("maximumEnaQueueCount"));
        assert_eq!(
            total, None,
            "case {case:?}: expected the card of {instance_type} to report no \
             maximumEnaQueueCount, got {total:?}"
        );
        let flexible = required_instance_type_member(
            case,
            &body,
            &["networkInfo", "flexibleEnaQueuesSupport"],
        );
        assert_eq!(
            flexible, "unsupported",
            "case {case:?}: expected {instance_type} to report flexibleEnaQueuesSupport \
             \"unsupported\", got {flexible:?}"
        );
        let attachments =
            required_instance_type_member(case, &body, &["ebsInfo", "maximumEbsAttachments"]);
        assert_eq!(
            attachments, "31",
            "case {case:?}: expected {instance_type} to report maximumEbsAttachments \"31\", got \
             {attachments:?}"
        );
    }
}

/// Rule 1 where the published bandwidth of a width carries a FRACTION of an Mbps: the integer
/// `baselineBandwidthInMbps` member reports the whole Mbps below the published figure while
/// `baselineThroughputInMBps` carries the megabytes of the WHOLE figure, so the two readings of one
/// published row are not the integer member divided by eight — and the two families of that width
/// on one host report the same pair.
#[tokio::test]
async fn a_published_half_mbps_row_reports_both_of_its_readings() {
    let (router, _engine) = ec2_query::emulator();
    for (case, instance_type) in [
        (
            "the narrowest width of the general purpose family with local devices",
            "m6idn.large",
        ),
        ("the same width of its sibling without them", "m6in.large"),
    ] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        // 1,562.5 Mbps sustained: the integer member reports 1,562 and the MB/s column carries
        // the 195.3125 megabytes of the whole figure, which 1,562 / 8 is not.
        let bandwidth = required_instance_type_member(
            case,
            &body,
            &["ebsInfo", "ebsOptimizedInfo", "baselineBandwidthInMbps"],
        );
        assert_eq!(
            bandwidth, "1562",
            "case {case:?}: expected {instance_type} to report baselineBandwidthInMbps \"1562\", \
             got {bandwidth:?}"
        );
        let throughput = instance_type_member_number(
            case,
            &body,
            &["ebsInfo", "ebsOptimizedInfo", "baselineThroughputInMBps"],
        );
        assert!(
            (throughput - 195.3125).abs() < FIGURE_TOLERANCE,
            "case {case:?}: expected {instance_type} to report baselineThroughputInMBps \
             195.3125, got {throughput}"
        );
        let iops = required_instance_type_member(
            case,
            &body,
            &["ebsInfo", "ebsOptimizedInfo", "baselineIops"],
        );
        assert_eq!(
            iops, "6250",
            "case {case:?}: expected {instance_type} to report baselineIops \"6250\", got {iops:?}"
        );
    }
}
