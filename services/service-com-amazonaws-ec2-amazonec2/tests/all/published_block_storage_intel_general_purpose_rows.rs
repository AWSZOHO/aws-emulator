// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the general purpose family on the eighth generation
//! Intel block storage optimized hardware, driven over the wire this service speaks (`ec2Query`,
//! an `application/x-www-form-urlencoded` POST answered with XML; README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! The rule under test: the hardware facts `DescribeInstanceTypes` reports for an instance type
//! — its EBS performance and attachment limit, its network performance, interface and address
//! limits, its network card's bandwidth and ENA queue figures, its connection tracking timeout,
//! its processor's sustained frequency, whether a local PTP hardware clock is offered and the
//! core counts it is offered with — are facts AWS publishes PER TYPE, read off that type's own
//! catalog row rather than computed from the family letter and the size multiplier in its name.
//!
//! The consequence the tables below hold the service to: the families carved out of ONE host
//! publish one such column at each width. The capability letter of a family changes the memory a
//! size holds, which does follow from the name; it changes nothing of the hardware, so the
//! general purpose and the compute optimized family of one width report the same EBS, network,
//! card, queue, clock and core figures. Every row below is therefore asserted on both of them,
//! and the compute optimized type of each row is an entry the issue behind this suite did not
//! name.
//!
//! The figures are AWS's published ones for this host: its families' instance-type specification
//! pages (the network column and the ENA queue counts of their adapter), the "Amazon EBS
//! optimized instance types" table, "Instance volume limits", the "IP addresses per network
//! interface per instance type" table, the "CPU cores and threads per CPU core per instance type"
//! one and "Connection tracking timeouts" — held in `crate::state`'s per-type catalog, the one
//! site of them.

use super::ec2_query::{
    assert_published_ebs, described_instance_type, instance_type_member_number,
    reported_instance_type_list, required, required_instance_type_member,
};

/// The Region every call here is signed for. The published hardware of an instance type is the
/// same in every Region it is offered in, so one Region covers the rule.
const REGION: &str = "eu-west-1";

/// How close two published figures in Gbps or MB/s have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.001;

/// The sustained all-core frequency, in GHz, this host's processor publishes.
const SUSTAINED_GHZ: f64 = 3.9;

/// One width of the host: the column both of its families publish at that width.
#[derive(Debug, Clone, Copy)]
struct Width {
    /// The size the two family names carry, `8xlarge` and the like.
    size: &'static str,
    /// `EbsOptimizedInfo` as `(sustained Mbps, sustained IOPS, Mbps it reaches, IOPS it reaches)`.
    ebs: (f64, f64, f64, f64),
    /// `EbsInfo$MaximumEbsAttachments`, a limit of the type's own EBS hardware.
    attachments: i64,
    /// `NetworkInfo$NetworkPerformance`, as the published table writes it.
    performance: &'static str,
    /// And the column one `NetworkCardInfo` of it publishes, written to the hundredth of a
    /// Gigabit its own hardware reaches.
    card_performance: &'static str,
    /// `NetworkInfo$MaximumNetworkInterfaces` and `$Ipv4AddressesPerInterface`.
    interfaces: (i64, i64),
    /// The Gbps one network card sustains and the Gbps it can reach.
    bandwidth: (f64, f64),
    /// `NetworkCardInfo$DefaultEnaQueueCountPerInterface`, `$MaximumEnaQueueCount` and
    /// `$MaximumEnaQueueCountPerInterface`.
    queues: (i64, i64, i64),
    /// Whether ENA Express (`NetworkInfo$EnaSrdSupported`) is offered at this width.
    ena_srd: &'static str,
}

/// The published column of this host, width by width, up to the size that holds half of it: the
/// four narrowest sizes sustain the share their vCPUs come to and burst to the ceiling their own
/// row names, the `8xlarge` holds that ceiling as its dedicated share, and each width above it
/// holds 3,125 Mbps and 15,000 IOPS of EBS performance per `xlarge` of size on an attachment
/// limit that grows with the share of the host it holds.
const WIDTHS: [Width; 10] = [
    Width {
        size: "large",
        ebs: (1_563.0, 7_500.0, 25_000.0, 120_000.0),
        attachments: 32,
        performance: "Up to 16.66 Gigabit",
        card_performance: "Up to 16.67 Gigabit",
        interfaces: (4, 20),
        bandwidth: (2.083, 16.667),
        queues: (2, 8, 2),
        ena_srd: "false",
    },
    Width {
        size: "xlarge",
        ebs: (3_125.0, 15_000.0, 25_000.0, 120_000.0),
        attachments: 32,
        performance: "Up to 20 Gigabit",
        card_performance: "Up to 20 Gigabit",
        interfaces: (4, 30),
        bandwidth: (4.166, 20.0),
        queues: (4, 16, 4),
        ena_srd: "false",
    },
    Width {
        size: "2xlarge",
        ebs: (6_250.0, 30_000.0, 25_000.0, 120_000.0),
        attachments: 32,
        performance: "Up to 26.66 Gigabit",
        card_performance: "Up to 26.67 Gigabit",
        interfaces: (4, 30),
        bandwidth: (8.333, 26.667),
        queues: (8, 32, 8),
        ena_srd: "false",
    },
    Width {
        size: "4xlarge",
        ebs: (12_500.0, 60_000.0, 25_000.0, 120_000.0),
        attachments: 32,
        performance: "Up to 33.33 Gigabit",
        card_performance: "Up to 33.33 Gigabit",
        interfaces: (8, 50),
        bandwidth: (16.666, 33.333),
        queues: (8, 64, 16),
        ena_srd: "false",
    },
    // The first width whose share of the host is dedicated rather than a ceiling it bursts to,
    // which is the ceiling the width below it names, and the first offered ENA Express.
    Width {
        size: "8xlarge",
        ebs: (25_000.0, 120_000.0, 25_000.0, 120_000.0),
        attachments: 32,
        performance: "33.33 Gigabit",
        card_performance: "33.33 Gigabit",
        interfaces: (8, 50),
        bandwidth: (33.333, 33.333),
        queues: (16, 128, 32),
        ena_srd: "true",
    },
    Width {
        size: "12xlarge",
        ebs: (37_500.0, 180_000.0, 37_500.0, 180_000.0),
        attachments: 32,
        performance: "50 Gigabit",
        card_performance: "50 Gigabit",
        interfaces: (12, 50),
        bandwidth: (50.0, 50.0),
        queues: (16, 192, 64),
        ena_srd: "true",
    },
    Width {
        size: "16xlarge",
        ebs: (50_000.0, 240_000.0, 50_000.0, 240_000.0),
        attachments: 48,
        performance: "66.66 Gigabit",
        card_performance: "66.67 Gigabit",
        interfaces: (16, 64),
        bandwidth: (66.666, 66.666),
        queues: (16, 256, 64),
        ena_srd: "true",
    },
    Width {
        size: "24xlarge",
        ebs: (75_000.0, 360_000.0, 75_000.0, 360_000.0),
        attachments: 64,
        performance: "100 Gigabit",
        card_performance: "100 Gigabit",
        interfaces: (16, 64),
        bandwidth: (100.0, 100.0),
        queues: (16, 256, 128),
        ena_srd: "true",
    },
    Width {
        size: "32xlarge",
        ebs: (100_000.0, 480_000.0, 100_000.0, 480_000.0),
        attachments: 88,
        performance: "133.33 Gigabit",
        card_performance: "133.33 Gigabit",
        interfaces: (16, 64),
        bandwidth: (133.333, 133.333),
        queues: (32, 512, 128),
        ena_srd: "true",
    },
    // Half the host, on the single network card that socket carries.
    Width {
        size: "48xlarge",
        ebs: (150_000.0, 720_000.0, 150_000.0, 720_000.0),
        attachments: 128,
        performance: "200 Gigabit",
        card_performance: "200 Gigabit",
        interfaces: (24, 64),
        bandwidth: (200.0, 200.0),
        queues: (32, 768, 128),
        ena_srd: "true",
    },
];

/// The families carved out of this host: the general purpose one the issue behind this suite is
/// about, and the compute optimized one beside it.
const FAMILIES: [&str; 2] = ["m8ib", "c8ib"];

/// The member path of one figure of the first network card a type reports.
fn card(member: &str) -> [&str; 4] {
    ["networkInfo", "networkCards", "item", member]
}

/// Rule: each width of this host serves its published EBS column — the four figures of its row,
/// read both in Mbps and in MB/s — and the attachment limit of its own EBS hardware, to both of
/// the families carved out of it.
#[tokio::test]
async fn one_host_serves_one_published_ebs_column_to_both_of_its_families() {
    let (router, _engine) = super::ec2_query::emulator();

    for width in WIDTHS {
        for family in FAMILIES {
            let instance_type = format!("{family}.{}", width.size);
            let case = instance_type.as_str();
            let body = described_instance_type(case, &router, REGION, case).await;
            assert_published_ebs(case, &body, width.ebs);
            let attachments =
                instance_type_member_number(case, &body, &["ebsInfo", "maximumEbsAttachments"])
                    as i64;
            assert_eq!(
                attachments, width.attachments,
                "case {case:?}: expected maximumEbsAttachments {}, got {attachments}",
                width.attachments
            );
            // Volumes attached to EBS hardware of the type's own have a limit of their own, which
            // is what the KIND of the limit says.
            let kind = required_instance_type_member(case, &body, &["ebsInfo", "attachmentLimitType"]);
            assert_eq!(
                kind, "dedicated",
                "case {case:?}: expected attachmentLimitType \"dedicated\", got {kind:?}"
            );
        }
    }
}

/// Rule: each width serves its published network column — the instance's own performance string,
/// its interface and address limits, and the bandwidth and ENA queue figures of its card — to
/// both families alike.
#[tokio::test]
async fn one_host_serves_one_published_network_column_to_both_of_its_families() {
    let (router, _engine) = super::ec2_query::emulator();

    for width in WIDTHS {
        for family in FAMILIES {
            let instance_type = format!("{family}.{}", width.size);
            let case = instance_type.as_str();
            let body = described_instance_type(case, &router, REGION, case).await;

            let reported = required(case, &required(case, &body, "networkInfo"), "networkPerformance");
            assert_eq!(
                reported, width.performance,
                "case {case:?}: expected networkPerformance {:?}, got {reported:?}",
                width.performance
            );

            let (interfaces, addresses) = width.interfaces;
            for (member, expected) in [
                ("maximumNetworkInterfaces", interfaces),
                ("ipv4AddressesPerInterface", addresses),
                // An interface of a type that supports IPv6 takes as many of them as it takes
                // private IPv4 addresses, so the two readings cannot disagree.
                ("ipv6AddressesPerInterface", addresses),
                // The family takes no interface attachment from a secondary network, so no
                // private address at all is available on one.
                ("ipv4AddressesPerSecondaryInterface", 0),
            ] {
                let reported =
                    instance_type_member_number(case, &body, &["networkInfo", member]) as i64;
                assert_eq!(
                    reported, expected,
                    "case {case:?}: expected {member} {expected}, got {reported}"
                );
            }

            let reported =
                required_instance_type_member(case, &body, &card("networkPerformance"));
            assert_eq!(
                reported, width.card_performance,
                "case {case:?}: expected the card's networkPerformance {:?}, got {reported:?}",
                width.card_performance
            );
            let (baseline, peak) = width.bandwidth;
            for (member, expected) in [
                ("baselineBandwidthInGbps", baseline),
                ("peakBandwidthInGbps", peak),
            ] {
                let reported = instance_type_member_number(case, &body, &card(member));
                assert!(
                    (reported - expected).abs() < FIGURE_TOLERANCE,
                    "case {case:?}: expected the card's {member} {expected}, got {reported}"
                );
            }
            let (default_queues, card_queues, interface_queues) = width.queues;
            for (member, expected) in [
                ("defaultEnaQueueCountPerInterface", default_queues),
                ("maximumEnaQueueCount", card_queues),
                ("maximumEnaQueueCountPerInterface", interface_queues),
                ("maximumNetworkInterfaces", interfaces),
                // No width takes an interface beyond the ones it publishes once those queues are
                // configured, which is a figure of zero rather than an absence.
                ("additionalFlexibleNetworkInterfaces", 0),
            ] {
                let reported = instance_type_member_number(case, &body, &card(member)) as i64;
                assert_eq!(
                    reported, expected,
                    "case {case:?}: expected the card's {member} {expected}, got {reported}"
                );
            }
        }
    }
}

/// Rule: the host features of a width — its connection tracking timeout, its processor's
/// sustained frequency, whether ENA Express and a secondary network attachment are offered,
/// whether a local PTP hardware clock is and whether an instance is migrated on a user-initiated
/// reboot — are published per type, and one host answers them the same way to both families.
#[tokio::test]
async fn one_host_serves_one_set_of_published_features_to_both_of_its_families() {
    let (router, _engine) = super::ec2_query::emulator();

    for width in WIDTHS {
        for family in FAMILIES {
            let instance_type = format!("{family}.{}", width.size);
            let case = instance_type.as_str();
            let body = described_instance_type(case, &router, REGION, case).await;

            let timeout = instance_type_member_number(
                case,
                &body,
                &[
                    "networkInfo",
                    "connectionTrackingConfiguration",
                    "defaultTcpEstablishedTimeout",
                ],
            ) as i64;
            assert_eq!(
                timeout, 350,
                "case {case:?}: expected defaultTcpEstablishedTimeout 350, got {timeout}"
            );
            let ghz = instance_type_member_number(
                case,
                &body,
                &["processorInfo", "sustainedClockSpeedInGhz"],
            );
            assert!(
                (ghz - SUSTAINED_GHZ).abs() < FIGURE_TOLERANCE,
                "case {case:?}: expected sustainedClockSpeedInGhz {SUSTAINED_GHZ}, got {ghz}"
            );
            for (path, expected) in [
                (vec!["networkInfo", "enaSrdSupported"], width.ena_srd),
                (vec!["networkInfo", "secondaryNetworkSupported"], "false"),
                (vec!["phcSupport"], "unsupported"),
                (vec!["rebootMigrationSupport"], "supported"),
                (vec!["networkInfo", "trafficMirroringSupport"], "unsupported"),
            ] {
                let reported = required_instance_type_member(case, &body, &path);
                assert_eq!(
                    reported, expected,
                    "case {case:?}: expected {path:?} {expected:?}, got {reported:?}"
                );
            }
        }
    }
}

/// Rule: the size that holds the WHOLE host carries the host's cards — its network on one card
/// per processor socket, an Elastic Fabric Adapter on each of them and its volumes spread over
/// one EBS card per socket — so the instance's column names the host's bandwidth while each card
/// names the share it carries, and the count of cards it publishes is that of its sockets.
///
/// Rows: the whole-host size of both families of this host, and — the same rule on another
/// two-socket host, a size the issue behind this suite did not name — the one of the block
/// storage optimized general purpose family on AWS Graviton4, which publishes the same split.
#[tokio::test]
async fn the_whole_host_width_reports_one_card_per_processor_socket() {
    let (router, _engine) = super::ec2_query::emulator();

    for instance_type in ["m8ib.96xlarge", "c8ib.96xlarge", "m8gb.48xlarge"] {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, case).await;

        assert_published_ebs(
            case,
            &body,
            (300_000.0, 1_440_000.0, 300_000.0, 1_440_000.0),
        );
        let reported = required(case, &required(case, &body, "networkInfo"), "networkPerformance");
        assert_eq!(
            reported, "400 Gigabit",
            "case {case:?}: expected the host's own networkPerformance, got {reported:?}"
        );
        for (path, expected) in [
            (vec!["networkInfo", "maximumNetworkCards"], 2),
            (vec!["networkInfo", "efaInfo", "maximumEfaInterfaces"], 2),
            (vec!["ebsInfo", "maximumEbsCards"], 2),
            // The instance's interfaces are spread over its cards, so one card takes the share of
            // them its own hardware holds.
            (vec!["networkInfo", "networkCards", "item", "maximumNetworkInterfaces"], 12),
        ] {
            let reported = instance_type_member_number(case, &body, &path) as i64;
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {path:?} {expected}, got {reported}"
            );
        }
        for (path, expected) in [
            (vec!["networkInfo", "networkCards"], 2),
            (vec!["ebsInfo", "ebsCardSet"], 2),
        ] {
            let entries = reported_instance_type_list(case, &body, &path);
            assert_eq!(
                entries.len(),
                expected,
                "case {case:?}: expected {expected} entries in {path:?}, got {}",
                entries.len()
            );
        }
        let reported = required_instance_type_member(case, &body, &card("networkPerformance"));
        assert_eq!(
            reported, "200 Gigabit",
            "case {case:?}: expected the card's own column, got {reported:?}"
        );
    }
}

/// Rule: the Elastic Fabric Adapter is a published fact of the WIDTH — the two widest sizes of
/// this host are offered one, the sizes below them none — and a card of a type offered one takes
/// both forms of it beside an ordinary interface.
///
/// Rows: the width that holds half the host, which is offered one adapter on its single card, the
/// one that holds all of it, which is offered one per card, and the width below them, offered
/// none; each on both families of the host.
#[tokio::test]
async fn the_adapter_is_published_from_the_width_that_holds_half_the_host() {
    let (router, _engine) = super::ec2_query::emulator();

    for (size, adapters) in [("48xlarge", 1), ("96xlarge", 2)] {
        for family in FAMILIES {
            let instance_type = format!("{family}.{size}");
            let case = instance_type.as_str();
            let body = described_instance_type(case, &router, REGION, case).await;
            let reported = required_instance_type_member(case, &body, &["networkInfo", "efaSupported"]);
            assert_eq!(
                reported, "true",
                "case {case:?}: expected efaSupported \"true\", got {reported:?}"
            );
            let reported = instance_type_member_number(
                case,
                &body,
                &["networkInfo", "efaInfo", "maximumEfaInterfaces"],
            ) as i64;
            assert_eq!(
                reported, adapters,
                "case {case:?}: expected maximumEfaInterfaces {adapters}, got {reported}"
            );
            let reported = reported_instance_type_list(case, &body, &card("interfaceTypeSet"));
            assert_eq!(
                reported,
                vec!["interface", "efa", "efa-only"],
                "case {case:?}: expected both forms of the adapter beside the interface, got \
                 {reported:?}"
            );
        }
    }

    for family in FAMILIES {
        let instance_type = format!("{family}.32xlarge");
        let case = instance_type.as_str();
        let body = described_instance_type(case, &router, REGION, case).await;
        let reported = required_instance_type_member(case, &body, &["networkInfo", "efaSupported"]);
        assert_eq!(
            reported, "false",
            "case {case:?}: expected efaSupported \"false\", got {reported:?}"
        );
        let reported = reported_instance_type_list(case, &body, &card("interfaceTypeSet"));
        assert_eq!(
            reported,
            vec!["interface"],
            "case {case:?}: a card of a width offered no adapter takes an interface alone, got \
             {reported:?}"
        );
    }
}

/// Rule: `VCpuInfo$ValidCores` is the LIST of core counts AWS publishes for the type — the
/// multiples of the group its cores are enabled in, from twice that group up, where its hardware
/// enables them in groups, and every count up to its own below that.
#[tokio::test]
async fn valid_cores_are_the_published_core_groups_of_each_width() {
    let (router, _engine) = super::ec2_query::emulator();

    // Rows: a width below the first group, then the widths whose cores come two, three and six
    // at a time — the last of them holding both processor sockets.
    let rows: [(&str, Vec<i64>); 5] = [
        ("12xlarge", (1..=24).collect()),
        ("24xlarge", (2..=24).map(|group| group * 2).collect()),
        ("32xlarge", (2..=32).map(|group| group * 2).collect()),
        ("48xlarge", (2..=32).map(|group| group * 3).collect()),
        ("96xlarge", (2..=32).map(|group| group * 6).collect()),
    ];

    for (size, expected) in rows {
        for family in FAMILIES {
            let instance_type = format!("{family}.{size}");
            let case = instance_type.as_str();
            let body = described_instance_type(case, &router, REGION, case).await;
            let reported: Vec<i64> = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"])
                .iter()
                .map(|cores| {
                    cores
                        .parse()
                        .unwrap_or_else(|_| panic!("case {case:?}: a core count, got {cores:?}"))
                })
                .collect();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected validCores {expected:?}, got {reported:?}"
            );
        }
    }
}
