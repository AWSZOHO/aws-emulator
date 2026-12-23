// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for instance types whose hardware facts are the HOST's
//! rather than their family's, and for the widths whose cores are handed out in pairs.
//!
//! The rules under test:
//!
//! 1. Every hardware member of an instance type is the figure published for THAT type, read off
//!    its own catalog row (`crate::state::published_instance_type_facts`) rather than computed
//!    from the size token in its name — so two families carved out of ONE host report one set of
//!    figures at the same width, while the members that follow from the name (the memory a family
//!    offers per vCPU) differ between them.
//! 2. `VCpuInfo$ValidCores` carries the core counts the type is offered, the whole list of them,
//!    one entry per count: a width whose cores are handed out in pairs inside one memory domain
//!    publishes the even counts of a domain and then whole domains, while a width whose cores are
//!    handed out one at a time inside a domain publishes every count of one.
//! 3. A published row OVERRIDES what the type's architecture, hypervisor or generation would
//!    otherwise give: the vCPU split of a host whose vCPUs are published as fewer cores running
//!    two threads, the processor frequency of the part the host runs, and the capability flags
//!    (CloudWatch action based recovery, NitroTPM, reboot migration, Traffic Mirroring, a local
//!    PTP hardware clock) whose published prerequisites leave the type out.
//! 4. The members `NetworkCardInfo` declares for the ENA queues of a card — the queues one
//!    interface is given by default, the queues the whole card holds, the most one interface may
//!    be given, and the interfaces the card takes beyond the ones the type publishes — are served
//!    for every type whose row publishes them, and are that HOST's queue ladder.
//!
//! Every call goes over the wire the service speaks, through the shared `super::ec2_query`
//! harness. The rows of each table differ along what its rule generalises over: the width of the
//! size (the narrowest, the burst sizes, the first dedicated share, a third of the host, half of
//! it, the whole of it and the bare metal size of that width), whether the host carries one
//! network card or two, whether the type has local instance store devices, and whether its cores
//! are handed out singly or in pairs.

use super::ec2_query::{
    self, core_counts_in_domains_of, described_instance_type, instance_type_member_number,
    reported_instance_type_list, reported_instance_type_member, reported_network_cards,
    required_instance_type_member,
};

/// The Region every call here is signed for. The published hardware of an instance type is the
/// same in every Region, so one Region covers the rules.
const REGION: &str = "us-west-2";

/// How close two published figures have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.0001;

/// The sizes of the newest AWS Graviton host's ladder, as a size reads after the family: the two
/// families carved out of that host with no local devices are offered at exactly these widths.
const NEWEST_GRAVITON_SIZES: &[&str] = &[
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

/// The members of one instance type that are facts of its HOST: two families carved out of one
/// host report the same value for each of them at the same width.
///
/// The paths are the modelled members (`EbsInfo`, `NetworkInfo`, `NetworkCardInfo`,
/// `ProcessorInfo`), read through the reported tree so a member is never read out of a shape
/// that merely shares its name.
const HOST_MEMBER_PATHS: &[&[&str]] = &[
    &["ebsInfo", "ebsOptimizedInfo", "baselineBandwidthInMbps"],
    &["ebsInfo", "ebsOptimizedInfo", "baselineIops"],
    &["ebsInfo", "ebsOptimizedInfo", "baselineThroughputInMBps"],
    &["ebsInfo", "ebsOptimizedInfo", "maximumBandwidthInMbps"],
    &["ebsInfo", "ebsOptimizedInfo", "maximumIops"],
    &["ebsInfo", "ebsOptimizedInfo", "maximumThroughputInMBps"],
    &["ebsInfo", "maximumEbsAttachments"],
    &["ebsInfo", "attachmentLimitType"],
    &["networkInfo", "networkPerformance"],
    &["networkInfo", "maximumNetworkInterfaces"],
    &["networkInfo", "ipv4AddressesPerInterface"],
    &["networkInfo", "ipv6AddressesPerInterface"],
    &["networkInfo", "ipv4AddressesPerSecondaryInterface"],
    &["networkInfo", "secondaryNetworkSupported"],
    &["networkInfo", "trafficMirroringSupport"],
    &["networkInfo", "enaSrdSupported"],
    &[
        "networkInfo",
        "connectionTrackingConfiguration",
        "defaultTcpEstablishedTimeout",
    ],
    &["networkInfo", "networkCards", "item", "networkPerformance"],
    &[
        "networkInfo",
        "networkCards",
        "item",
        "baselineBandwidthInGbps",
    ],
    &["networkInfo", "networkCards", "item", "peakBandwidthInGbps"],
    &[
        "networkInfo",
        "networkCards",
        "item",
        "defaultEnaQueueCountPerInterface",
    ],
    &["networkInfo", "networkCards", "item", "maximumEnaQueueCount"],
    &[
        "networkInfo",
        "networkCards",
        "item",
        "maximumEnaQueueCountPerInterface",
    ],
    &[
        "networkInfo",
        "networkCards",
        "item",
        "additionalFlexibleNetworkInterfaces",
    ],
    &["processorInfo", "sustainedClockSpeedInGhz"],
];

/// Rule 1: the general purpose and the memory optimized family carved out of the newest AWS
/// Graviton host report the SAME hardware members at the same width — the figures being the
/// host's — while the memory each offers per vCPU, which follows from the family letter, differs.
#[tokio::test]
async fn two_families_on_one_host_publish_one_set_of_hardware_figures() {
    let (router, _engine) = ec2_query::emulator();
    for size in NEWEST_GRAVITON_SIZES {
        let case = format!("the {size} of the newest AWS Graviton host");
        let case = case.as_str();
        let general_purpose = format!("m9g.{size}");
        let memory_optimized = format!("r9g.{size}");
        let served = described_instance_type(case, &router, REGION, &general_purpose).await;
        let sibling = described_instance_type(case, &router, REGION, &memory_optimized).await;
        for path in HOST_MEMBER_PATHS {
            let reported = reported_instance_type_member(case, &served, path);
            let published = reported_instance_type_member(case, &sibling, path);
            assert_eq!(
                reported, published,
                "case {case:?}: expected {general_purpose} to report {path:?} as \
                 {memory_optimized} does ({published:?}), got {reported:?}"
            );
        }
        for member in ["validCores", "validThreadsPerCore"] {
            let reported = reported_instance_type_list(case, &served, &["vCpuInfo", member]);
            let published = reported_instance_type_list(case, &sibling, &["vCpuInfo", member]);
            assert_eq!(
                reported, published,
                "case {case:?}: expected {general_purpose} to publish {member} \
                 {published:?}, got {reported:?}"
            );
        }
        let reported = reported_instance_type_list(case, &served, &["networkInfo", "bandwidthWeightings"]);
        assert_eq!(
            reported,
            vec!["default".to_string(), "ebs-1".to_string(), "vpc-1".to_string()],
            "case {case:?}: expected {general_purpose} to publish the weightings its host \
             accepts, got {reported:?}"
        );
        // The half of the row that is NOT the host's: a general purpose size offers half the
        // memory per vCPU of the memory optimized size of the same width.
        let offered = instance_type_member_number(case, &served, &["memoryInfo", "sizeInMiB"]);
        let sibling_memory =
            instance_type_member_number(case, &sibling, &["memoryInfo", "sizeInMiB"]);
        assert!(
            (offered * 2.0 - sibling_memory).abs() < FIGURE_TOLERANCE,
            "case {case:?}: expected {general_purpose} to offer half the memory of \
             {memory_optimized} ({sibling_memory} MiB), got {offered}"
        );
    }
}

/// One size of the newest AWS Graviton host, as the general purpose family carved out of it
/// publishes that width.
struct PublishedSize {
    /// The size as it reads after the family, the one text both families on the host share.
    size: &'static str,
    /// `(sustained Mbps, sustained IOPS, the Mbps it reaches, the IOPS it reaches)`.
    ebs: (f64, f64, f64, f64),
    /// `EbsInfo$MaximumEbsAttachments`, and whether that limit is the volumes' own.
    volumes: &'static str,
    limit: &'static str,
    /// `(the queues one interface is given by default, the queues one card holds, the most one
    /// interface may be given)`.
    queues: (&'static str, &'static str, &'static str),
}

/// Rule 1, read as figures rather than as a comparison: the published EBS ladder, the volumes
/// each size holds and the queue counts of its card, so the pair above cannot agree on a wrong
/// figure.
#[tokio::test]
async fn the_general_purpose_rows_serve_the_published_figures_of_their_host() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [PublishedSize; 6] = [
        PublishedSize {
            size: "medium",
            ebs: (380.0, 2_500.0, 12_000.0, 48_000.0),
            volumes: "32",
            limit: "dedicated",
            queues: ("1", "2", "1"),
        },
        PublishedSize {
            size: "large",
            ebs: (760.0, 3_600.0, 12_000.0, 48_000.0),
            volumes: "32",
            limit: "dedicated",
            queues: ("2", "6", "2"),
        },
        PublishedSize {
            size: "4xlarge",
            ebs: (6_000.0, 24_000.0, 12_000.0, 48_000.0),
            volumes: "32",
            limit: "dedicated",
            queues: ("8", "64", "16"),
        },
        PublishedSize {
            size: "8xlarge",
            ebs: (12_000.0, 48_000.0, 12_000.0, 48_000.0),
            volumes: "32",
            limit: "dedicated",
            queues: ("8", "128", "32"),
        },
        PublishedSize {
            size: "16xlarge",
            ebs: (24_000.0, 96_000.0, 24_000.0, 96_000.0),
            volumes: "48",
            limit: "dedicated",
            queues: ("16", "256", "64"),
        },
        PublishedSize {
            size: "48xlarge",
            ebs: (72_000.0, 288_000.0, 72_000.0, 288_000.0),
            volumes: "128",
            limit: "dedicated",
            queues: ("32", "768", "128"),
        },
    ];
    for row in rows {
        let PublishedSize {
            size,
            ebs,
            volumes,
            limit,
            queues: (queues, per_card, per_interface),
        } = row;
        let case = format!("the {size} of the general purpose family on that host");
        let case = case.as_str();
        let instance_type = format!("m9g.{size}");
        let body = described_instance_type(case, &router, REGION, &instance_type).await;
        ec2_query::assert_published_ebs(case, &body, ebs);
        for (path, expected) in [
            (vec!["ebsInfo", "maximumEbsAttachments"], volumes),
            (vec!["ebsInfo", "attachmentLimitType"], limit),
            (
                vec![
                    "networkInfo",
                    "networkCards",
                    "item",
                    "defaultEnaQueueCountPerInterface",
                ],
                queues,
            ),
            (
                vec!["networkInfo", "networkCards", "item", "maximumEnaQueueCount"],
                per_card,
            ),
            (
                vec![
                    "networkInfo",
                    "networkCards",
                    "item",
                    "maximumEnaQueueCountPerInterface",
                ],
                per_interface,
            ),
            (
                vec![
                    "networkInfo",
                    "networkCards",
                    "item",
                    "additionalFlexibleNetworkInterfaces",
                ],
                "0",
            ),
            (
                vec![
                    "networkInfo",
                    "connectionTrackingConfiguration",
                    "defaultTcpEstablishedTimeout",
                ],
                "350",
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

/// Rule 2: the core counts a width publishes — the even counts of one memory domain and then
/// whole domains where its cores are handed out in pairs, every count of one domain where they
/// are handed out singly, and the even counts up to its own where its host enables cores in pairs
/// at every width.
#[tokio::test]
async fn valid_cores_are_the_counts_the_width_is_offered() {
    let (router, _engine) = ec2_query::emulator();
    // The published "CPU cores and threads per CPU core per instance type" rows of the widths
    // under test: the two widest sizes of the seventh generation AMD EPYC compute family, whose
    // 128 and 192 cores sit in eight memory domains apiece.
    let paired_domains: [(&str, &str, &[i32]); 2] = [
        (
            "the width whose 128 cores sit in eight domains of sixteen",
            "c7a.32xlarge",
            &[4, 6, 8, 10, 12, 14, 16, 32, 48, 64, 80, 96, 112, 128],
        ),
        (
            "the width whose 192 cores sit in eight domains of twenty-four",
            "c7a.48xlarge",
            &[
                4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 48, 72, 96, 120, 144, 168, 192,
            ],
        ),
    ];
    for (case, instance_type, counts) in paired_domains {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        let expected: Vec<String> = counts.iter().map(i32::to_string).collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish validCores {expected:?}, got \
             {reported:?}"
        );
    }

    // A narrower size of the SAME host, whose domain's cores are handed out one at a time: every
    // count of one domain, and then whole domains.
    let case = "a narrower size of that host, whose cores are enabled one at a time in a domain";
    let body = described_instance_type(case, &router, REGION, "c7a.16xlarge").await;
    let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
    let expected: Vec<String> = core_counts_in_domains_of(64, 8)
        .into_iter()
        .map(|count| count.to_string())
        .collect();
    assert_eq!(
        reported, expected,
        "case {case:?}: expected c7a.16xlarge to publish validCores {expected:?}, got {reported:?}"
    );

    // And two widths of a host that enables its cores in pairs whatever the domain: the whole
    // list is served, one entry per count, rather than the single count its default would be.
    let paired: [(&str, &str, i32); 3] = [
        ("a third of the newest Graviton host", "m9g.16xlarge", 64),
        ("the whole of that host", "m9g.48xlarge", 192),
        (
            "a third of the same host, in the family with local devices",
            "c9gd.16xlarge",
            64,
        ),
    ];
    for (case, instance_type, cores) in paired {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        let expected: Vec<String> = (2..=cores / 2).map(|pairs| (pairs * 2).to_string()).collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish the even core counts from four up \
             to {cores}, got {reported:?}"
        );
    }
}

/// Rule 3: a published row wins over what the type's architecture, hypervisor or generation
/// would give — the vCPU split, the processor frequency and the capability flags.
#[tokio::test]
async fn a_published_row_overrides_the_answer_its_hardware_class_would_give() {
    let (router, _engine) = ec2_query::emulator();
    // `(case, instance type, member path, published value)`.
    let rows: [(&str, &str, &[&str], &str); 16] = [
        // A whole Mac host whose eight vCPUs are published as four cores running two threads
        // each, where an Arm architecture alone would give one thread per core.
        (
            "the Apple silicon host whose vCPUs are published as cores of two threads",
            "mac2.metal",
            &["vCpuInfo", "defaultCores"],
            "4",
        ),
        (
            "the thread count of that host",
            "mac2.metal",
            &["vCpuInfo", "defaultThreadsPerCore"],
            "2",
        ),
        (
            "the volumes that whole host holds, below what the shared pool would leave",
            "mac2.metal",
            &["ebsInfo", "maximumEbsAttachments"],
            "10",
        ),
        (
            "the packets of a session, copied by that host's controller",
            "mac2.metal",
            &["networkInfo", "trafficMirroringSupport"],
            "supported",
        ),
        (
            "the local clock that controller does not carry",
            "mac2.metal",
            &["phcSupport"],
            "unsupported",
        ),
        // An inference accelerated host whose published prerequisites leave out recovery and
        // NitroTPM, and whose processor is the part the host runs rather than its generation's.
        (
            "the frequency of the part the inference accelerated host runs",
            "dl2q.24xlarge",
            &["processorInfo", "sustainedClockSpeedInGhz"],
            "2.5",
        ),
        (
            "CloudWatch action based recovery, which that host is not offered",
            "dl2q.24xlarge",
            &["autoRecoverySupported"],
            "false",
        ),
        (
            "NitroTPM, which its hardware is not offered either",
            "dl2q.24xlarge",
            &["nitroTpmSupport"],
            "unsupported",
        ),
        (
            "the queues one interface of that whole-host size is handed",
            "dl2q.24xlarge",
            &[
                "networkInfo",
                "networkCards",
                "item",
                "defaultEnaQueueCountPerInterface",
            ],
            "32",
        ),
        // A bare metal size whose local NVMe devices hold data neither a recovery nor a move to
        // another host can carry over.
        (
            "recovery on a bare metal size with local devices",
            "m6idn.metal",
            &["autoRecoverySupported"],
            "false",
        ),
        (
            "reboot migration on that size",
            "m6idn.metal",
            &["rebootMigrationSupport"],
            "unsupported",
        ),
        (
            "the network cards of the whole host that size holds",
            "m6idn.metal",
            &["networkInfo", "maximumNetworkCards"],
            "2",
        ),
        (
            "the interfaces those two cards take together",
            "m6idn.metal",
            &["networkInfo", "maximumNetworkInterfaces"],
            "16",
        ),
        (
            "the Elastic Fabric Adapter on each of them",
            "m6idn.metal",
            &["networkInfo", "efaInfo", "maximumEfaInterfaces"],
            "2",
        ),
        (
            "that host's own attachment pool, which its local devices are not drawn from",
            "m6idn.metal",
            &["ebsInfo", "maximumEbsAttachments"],
            "31",
        ),
        // The same bare metal width WITHOUT local devices: the recovery and the move the size
        // above is not offered are offered on it, so neither answer is the generation's alone.
        (
            "recovery on the bare metal size of that host with no local devices",
            "m6in.metal",
            &["autoRecoverySupported"],
            "true",
        ),
    ];
    for (case, instance_type, path, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let reported = required_instance_type_member(case, &body, path);
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to report {path:?} {expected:?}, got \
             {reported:?}"
        );
    }
}

/// Rule 4: the ENA queue members of a card are the published ladder of the type's HOST — the
/// family with local NVMe devices reads the same rungs as the family without them, and no size
/// leaves one of those members absent.
#[tokio::test]
async fn the_card_queue_members_are_the_published_ladder_of_the_host() {
    let (router, _engine) = ec2_query::emulator();
    // `(size, queues one interface is given, queues one card holds, most one interface takes)`:
    // the rungs of the Ice Lake network optimized host, from its narrowest size to the width that
    // holds the whole host and carries two cards.
    let rows: [(&str, &str, &str, &str); 9] = [
        ("large", "2", "6", "2"),
        ("xlarge", "4", "16", "4"),
        ("2xlarge", "8", "32", "8"),
        ("4xlarge", "8", "64", "16"),
        ("8xlarge", "16", "128", "32"),
        ("12xlarge", "16", "128", "32"),
        ("16xlarge", "16", "240", "32"),
        ("24xlarge", "32", "480", "32"),
        ("32xlarge", "32", "256", "32"),
    ];
    for (size, queues, per_card, per_interface) in rows {
        let case = format!("the {size} of the family with local NVMe devices on that host");
        let case = case.as_str();
        let instance_type = format!("m6idn.{size}");
        let body = described_instance_type(case, &router, REGION, &instance_type).await;
        for card in reported_network_cards(case, &body) {
            for (member, expected) in [
                ("defaultEnaQueueCountPerInterface", queues),
                ("maximumEnaQueueCount", per_card),
                ("maximumEnaQueueCountPerInterface", per_interface),
                // The local devices are the guest's own hardware rather than interfaces the card
                // can hand out, so this size takes none beyond the ones it publishes.
                ("additionalFlexibleNetworkInterfaces", "0"),
            ] {
                let reported = card.get(member).map(String::as_str);
                assert_eq!(
                    reported,
                    Some(expected),
                    "case {case:?}: expected each card of {instance_type} to report {member} \
                     {expected:?}, got {reported:?}"
                );
            }
        }
        // The queues are the HOST's: the family without local devices publishes the same three
        // figures at the same width.
        let sibling = format!("m6in.{size}");
        let sibling_body = described_instance_type(case, &router, REGION, &sibling).await;
        for member in [
            "defaultEnaQueueCountPerInterface",
            "maximumEnaQueueCount",
            "maximumEnaQueueCountPerInterface",
        ] {
            let path = ["networkInfo", "networkCards", "item", member];
            let reported = required_instance_type_member(case, &body, &path);
            let published = required_instance_type_member(case, &sibling_body, &path);
            assert_eq!(
                reported, published,
                "case {case:?}: expected {instance_type} to report {member} as {sibling} does \
                 ({published:?}), got {reported:?}"
            );
        }
    }
}
