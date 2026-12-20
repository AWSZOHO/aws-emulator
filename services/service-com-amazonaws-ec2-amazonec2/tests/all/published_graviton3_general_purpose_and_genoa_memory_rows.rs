// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the Graviton3 general purpose family, the 4th
//! generation AMD EPYC memory optimized family and the narrow dense HDD storage and whole-host
//! block storage sizes beside them: the hardware facts AWS publishes per instance type, rather
//! than figures computed from the family letter and size multiplier in the type's name.
//!
//! Every call goes over the wire the service speaks, through the shared `super::ec2_query`
//! harness.
//!
//! The rule under test: every member `DescribeInstanceTypes` reports about one type — its
//! EBS-optimized figures, how many volumes it holds attached and whether that limit is the
//! volumes' own, the Gigabit its network card carries and the words its published column writes,
//! the ENA queues an interface is given by default, the adapter and host features it is offered,
//! and the core counts and thread counts its hardware can be configured with — is the figure AWS
//! publishes for THAT type. Two sizes of one family therefore need not stand in the ratio of
//! their widths, and a list-valued member reports every value the type's hardware is offered
//! rather than one derived element.

use super::ec2_query::{
    self, assert_published_ebs, core_counts_in_domains_of, described_instance_type,
    instance_type_member_number, reported_instance_type_list, reported_instance_type_member,
    required_instance_type_member,
};

/// The Region the catalog is read for.
const REGION: &str = "us-west-2";

/// The member path of one member of the type's first (and, for every type below, only) network
/// card, in the shape the harness's readers take.
fn card(member: &str) -> [&str; 4] {
    ["networkInfo", "networkCards", "item", member]
}

/// What one type's row publishes about its EBS hardware: the four figures of its row in the
/// published EBS-optimized table, how many volumes it holds attached and whether that limit is
/// the volumes' own or a share of the pool its other devices come out of.
struct EbsRow {
    case: &'static str,
    instance_type: &'static str,
    /// `(sustained Mbps, sustained IOPS, Mbps it reaches, IOPS it reaches)`.
    ebs: (f64, f64, f64, f64),
    /// `EbsInfo$MaximumEbsAttachments`.
    attachments: &'static str,
    /// `EbsInfo$AttachmentLimitType`.
    limit_kind: &'static str,
}

/// The rule, over the EBS members of the two ladders.
///
/// The rows differ along what the rule generalises over: the family (a Graviton3 general purpose
/// ladder whose volumes share the host's attachment pool, and an AMD EPYC memory optimized one
/// whose volumes are attached to EBS hardware of its own), the place of a size on its ladder (the
/// smallest size, a size that bursts above the baseline it sustains, the first size whose figures
/// are dedicated, a wide size and the one that holds a whole host) and the form of the limit
/// (`shared` against `dedicated`, and a bare metal size that publishes a figure of its own).
#[tokio::test]
async fn a_type_serves_the_ebs_figures_published_for_it() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [EbsRow; 11] = [
        EbsRow {
            case: "the one-vCPU size of the Graviton3 general purpose family",
            instance_type: "m7g.medium",
            ebs: (315.0, 2_500.0, 10_000.0, 40_000.0),
            attachments: "27",
            limit_kind: "shared",
        },
        EbsRow {
            case: "a Graviton3 size that bursts above the baseline it sustains",
            instance_type: "m7g.xlarge",
            ebs: (1_250.0, 6_000.0, 10_000.0, 40_000.0),
            attachments: "27",
            limit_kind: "shared",
        },
        EbsRow {
            case: "the first Graviton3 size whose EBS figures are dedicated",
            instance_type: "m7g.8xlarge",
            ebs: (10_000.0, 40_000.0, 10_000.0, 40_000.0),
            attachments: "27",
            limit_kind: "shared",
        },
        EbsRow {
            case: "a wide Graviton3 size",
            instance_type: "m7g.12xlarge",
            ebs: (15_000.0, 60_000.0, 15_000.0, 60_000.0),
            attachments: "27",
            limit_kind: "shared",
        },
        EbsRow {
            case: "the Graviton3 size that holds the whole host",
            instance_type: "m7g.16xlarge",
            ebs: (20_000.0, 80_000.0, 20_000.0, 80_000.0),
            attachments: "27",
            limit_kind: "shared",
        },
        EbsRow {
            case: "its bare metal size, which publishes its own volume limit",
            instance_type: "m7g.metal",
            ebs: (20_000.0, 80_000.0, 20_000.0, 80_000.0),
            attachments: "31",
            limit_kind: "shared",
        },
        EbsRow {
            case: "the one-vCPU size of the AMD EPYC memory optimized family",
            instance_type: "r7a.medium",
            ebs: (325.0, 2_500.0, 10_000.0, 40_000.0),
            attachments: "32",
            limit_kind: "dedicated",
        },
        EbsRow {
            case: "a size of that family that bursts above its baseline",
            instance_type: "r7a.2xlarge",
            ebs: (2_500.0, 12_000.0, 10_000.0, 40_000.0),
            attachments: "32",
            limit_kind: "dedicated",
        },
        EbsRow {
            case: "a size of that family with a dedicated share",
            instance_type: "r7a.12xlarge",
            ebs: (15_000.0, 60_000.0, 15_000.0, 60_000.0),
            attachments: "32",
            limit_kind: "dedicated",
        },
        EbsRow {
            case: "a wide size of that family, whose volume limit grows with the host it holds",
            instance_type: "r7a.32xlarge",
            ebs: (40_000.0, 160_000.0, 40_000.0, 160_000.0),
            attachments: "88",
            limit_kind: "dedicated",
        },
        EbsRow {
            case: "the bare metal size of that family, which shares its host between every device",
            instance_type: "r7a.metal-48xl",
            ebs: (40_000.0, 240_000.0, 40_000.0, 240_000.0),
            attachments: "79",
            limit_kind: "dedicated",
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        assert_published_ebs(case, &body, row.ebs);
        for (member, expected) in [
            ("maximumEbsAttachments", row.attachments),
            ("attachmentLimitType", row.limit_kind),
        ] {
            let actual = required_instance_type_member(case, &body, &["ebsInfo", member]);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {} to report {member} {expected:?}, got {actual:?}",
                row.instance_type
            );
        }
    }
}

/// What one type's row publishes about its network: the Gigabit its card carries, the words its
/// published column writes, the queues one interface is given and the adapter features it is
/// offered.
struct NetworkRow {
    case: &'static str,
    instance_type: &'static str,
    /// `NetworkInfo$NetworkPerformance`, which its ONE card reports as its own column.
    performance: &'static str,
    /// `NetworkCardInfo$BaselineBandwidthInGbps`.
    baseline_gbps: f64,
    /// `NetworkCardInfo$PeakBandwidthInGbps`.
    peak_gbps: f64,
    /// `NetworkCardInfo$DefaultEnaQueueCountPerInterface`.
    default_queues: &'static str,
    /// `NetworkInfo$EnaSrdSupported`.
    ena_srd: &'static str,
    /// `EfaInfo$MaximumEfaInterfaces`, where the type is offered an Elastic Fabric Adapter at
    /// all — and `None` where it is offered none, which reports no `EfaInfo` to read.
    efa_interfaces: Option<&'static str>,
}

/// The rule, over the network members of the two ladders.
///
/// The rows differ along the family, the place of a size on its ladder (a narrow size under an
/// `Up to` ceiling, the first size that sustains its column, a wide dedicated share and the bare
/// metal size), the queues the adapter hands an interface (one per vCPU up to the eight it hands
/// out by default, and the sixteen the widest sizes of the EPYC host publish) and whether the
/// type is offered ENA Express and an Elastic Fabric Adapter.
#[tokio::test]
async fn a_card_serves_the_network_figures_published_for_its_type() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [NetworkRow; 10] = [
        NetworkRow {
            case: "the one-vCPU size of the Graviton3 general purpose family",
            instance_type: "m7g.medium",
            performance: "Up to 12.5 Gigabit",
            baseline_gbps: 0.52,
            peak_gbps: 12.5,
            default_queues: "1",
            ena_srd: "false",
            efa_interfaces: None,
        },
        NetworkRow {
            case: "a Graviton3 size under the same ceiling",
            instance_type: "m7g.xlarge",
            performance: "Up to 12.5 Gigabit",
            baseline_gbps: 1.876,
            peak_gbps: 12.5,
            default_queues: "4",
            ena_srd: "false",
            efa_interfaces: None,
        },
        NetworkRow {
            case: "a Graviton3 size under the higher ceiling",
            instance_type: "m7g.4xlarge",
            performance: "Up to 15 Gigabit",
            baseline_gbps: 7.5,
            peak_gbps: 15.0,
            default_queues: "8",
            ena_srd: "false",
            efa_interfaces: None,
        },
        NetworkRow {
            case: "the first Graviton3 size that sustains its published column",
            instance_type: "m7g.8xlarge",
            performance: "15 Gigabit",
            baseline_gbps: 15.0,
            peak_gbps: 15.0,
            default_queues: "8",
            ena_srd: "false",
            efa_interfaces: None,
        },
        NetworkRow {
            case: "a wide Graviton3 size, offered ENA Express",
            instance_type: "m7g.12xlarge",
            performance: "22.5 Gigabit",
            baseline_gbps: 22.5,
            peak_gbps: 22.5,
            default_queues: "8",
            ena_srd: "true",
            efa_interfaces: None,
        },
        NetworkRow {
            case: "the Graviton3 size that holds the whole host, offered an adapter",
            instance_type: "m7g.16xlarge",
            performance: "30 Gigabit",
            baseline_gbps: 30.0,
            peak_gbps: 30.0,
            default_queues: "8",
            ena_srd: "true",
            efa_interfaces: Some("1"),
        },
        NetworkRow {
            case: "the one-vCPU size of the AMD EPYC memory optimized family",
            instance_type: "r7a.medium",
            performance: "Up to 12.5 Gigabit",
            baseline_gbps: 0.39,
            peak_gbps: 12.5,
            default_queues: "1",
            ena_srd: "false",
            efa_interfaces: None,
        },
        NetworkRow {
            case: "a size of that family under the same ceiling",
            instance_type: "r7a.2xlarge",
            performance: "Up to 12.5 Gigabit",
            baseline_gbps: 3.125,
            peak_gbps: 12.5,
            default_queues: "8",
            ena_srd: "false",
            efa_interfaces: None,
        },
        NetworkRow {
            case: "a size of that family whose share of the host is dedicated",
            instance_type: "r7a.12xlarge",
            performance: "18.75 Gigabit",
            baseline_gbps: 18.75,
            peak_gbps: 18.75,
            default_queues: "8",
            ena_srd: "true",
            efa_interfaces: None,
        },
        NetworkRow {
            case: "the bare metal size of that family, which carries the whole host's 50",
            instance_type: "r7a.metal-48xl",
            performance: "50 Gigabit",
            baseline_gbps: 50.0,
            peak_gbps: 50.0,
            default_queues: "16",
            ena_srd: "true",
            efa_interfaces: Some("1"),
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        for (member, expected) in [
            ("baselineBandwidthInGbps", row.baseline_gbps),
            ("peakBandwidthInGbps", row.peak_gbps),
        ] {
            let path = card(member);
            let actual = instance_type_member_number(case, &body, &path);
            assert!(
                (actual - expected).abs() < 0.0005,
                "case {case:?}: expected the card of {} to report {member} {expected}, got \
                 {actual}",
                row.instance_type
            );
        }

        let path = card("networkPerformance");
        let reported = required_instance_type_member(case, &body, &path);
        assert_eq!(
            reported, row.performance,
            "case {case:?}: expected the card of {} to publish networkPerformance {:?}, got \
             {reported:?}",
            row.instance_type, row.performance
        );

        let path = card("defaultEnaQueueCountPerInterface");
        let queues = reported_instance_type_member(case, &body, &path);
        assert_eq!(
            queues.as_deref(),
            Some(row.default_queues),
            "case {case:?}: expected the card of {} to report \
             defaultEnaQueueCountPerInterface {:?}, got {queues:?}",
            row.instance_type,
            row.default_queues
        );

        // Neither family's adapter takes a configurable number of ENA queues, and neither takes
        // an interface attachment from a secondary network — so no private address at all is
        // available on one, which is a figure rather than an absence.
        for (path, expected) in [
            (vec!["networkInfo", "flexibleEnaQueuesSupport"], "unsupported"),
            (vec!["networkInfo", "secondaryNetworkSupported"], "false"),
            (vec!["networkInfo", "ipv4AddressesPerSecondaryInterface"], "0"),
            (vec!["networkInfo", "enaSrdSupported"], row.ena_srd),
            (
                vec!["networkInfo", "efaSupported"],
                if row.efa_interfaces.is_some() {
                    "true"
                } else {
                    "false"
                },
            ),
        ] {
            let actual = required_instance_type_member(case, &body, &path);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {} to report {path:?} {expected:?}, got {actual:?}",
                row.instance_type
            );
        }

        let adapters =
            reported_instance_type_member(case, &body, &["networkInfo", "efaInfo", "maximumEfaInterfaces"]);
        assert_eq!(
            adapters.as_deref(),
            row.efa_interfaces,
            "case {case:?}: expected {} to report maximumEfaInterfaces {:?}, got {adapters:?}",
            row.instance_type,
            row.efa_interfaces
        );
    }
}

/// The rule for the smallest size of each ladder, whose interface limits are its own: AWS
/// publishes two interfaces of four private addresses each for it rather than the count its step
/// of the size ladder would give.
#[tokio::test]
async fn the_smallest_size_serves_the_interface_limits_published_for_it() {
    let (router, _engine) = ec2_query::emulator();
    for instance_type in ["m7g.medium", "r7a.medium"] {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (member, expected) in [
            ("maximumNetworkInterfaces", "2"),
            ("ipv4AddressesPerInterface", "4"),
            ("ipv6AddressesPerInterface", "4"),
        ] {
            let actual = required_instance_type_member(case, &body, &["networkInfo", member]);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {instance_type} to report {member} {expected:?}, got \
                 {actual:?}"
            );
        }
    }
}

/// The rule for the host features a bare metal size publishes: it runs the caller's software on
/// the host with no hypervisor under it, so CloudWatch action based recovery and the move to
/// another host on a user-initiated reboot are the HOST's to make and its PTP hardware clock sits
/// on its Nitro card either way.
#[tokio::test]
async fn a_bare_metal_size_serves_the_host_features_published_for_it() {
    let (router, _engine) = ec2_query::emulator();
    for instance_type in ["m7g.metal", "r7a.metal-48xl"] {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (member, expected) in [
            ("autoRecoverySupported", "true"),
            ("rebootMigrationSupport", "supported"),
            ("phcSupport", "supported"),
        ] {
            let actual = required_instance_type_member(case, &body, &[member]);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {instance_type} to report {member} {expected:?}, got \
                 {actual:?}"
            );
        }
    }
}

/// The core counts a type publishes (`VCpuInfo$ValidCores`) are every count its hardware is
/// offered with, and the thread counts (`$ValidThreadsPerCore`) every count its processor runs.
///
/// The rows differ along how the cores are taken: every count up to its own where they are
/// configured one at a time, every count up to one memory domain's and the multiples of them
/// above that, the multiples of the two processor sockets a dense storage size's cores sit on —
/// with the single core its narrowest size publishes beside its pair — and the pairs the size
/// that holds a two-socket Graviton4 host is offered, from the first pair on each socket up to
/// the whole host.
#[tokio::test]
async fn a_type_publishes_every_core_count_its_hardware_is_offered() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, Vec<i64>, i64); 7] = [
        (
            "a Graviton3 size whose cores are configured one at a time",
            "m7g.12xlarge",
            (1..=48).collect(),
            1,
        ),
        (
            "an AMD EPYC size narrower than one memory domain",
            "r7a.2xlarge",
            (1..=8).collect(),
            1,
        ),
        (
            "an AMD EPYC size whose cores sit in eight memory domains",
            "r7a.12xlarge",
            core_counts_in_domains_of(48, 6),
            1,
        ),
        (
            "the narrowest dense HDD storage size, which carries one core per socket",
            "d3.xlarge",
            vec![1, 2],
            2,
        ),
        (
            "the narrowest size of the family built for the network, on the same hardware",
            "d3en.xlarge",
            vec![1, 2],
            2,
        ),
        (
            "a dense HDD storage size whose cores are taken one per socket",
            "d3.2xlarge",
            vec![2, 4],
            2,
        ),
        (
            "the size that holds a two-socket Graviton4 host",
            "c8gb.48xlarge",
            (2..=96).map(|pairs| pairs * 2).collect(),
            1,
        ),
    ];

    for (case, instance_type, expected, threads_per_core) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let counts: Vec<i64> = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"])
            .iter()
            .map(|count| {
                count
                    .parse()
                    .unwrap_or_else(|_| panic!("case {case:?}: a core count, got {count:?}"))
            })
            .collect();
        assert_eq!(
            counts, expected,
            "case {case:?}: expected {instance_type} to publish validCores {expected:?}, got \
             {counts:?}"
        );

        let threads = reported_instance_type_list(case, &body, &["vCpuInfo", "validThreadsPerCore"]);
        let expected_threads: Vec<String> =
            (1..=threads_per_core).map(|count| count.to_string()).collect();
        assert_eq!(
            threads, expected_threads,
            "case {case:?}: expected {instance_type} to publish validThreadsPerCore \
             {expected_threads:?}, got {threads:?}"
        );
        let reported = required_instance_type_member(
            case,
            &body,
            &["vCpuInfo", "defaultThreadsPerCore"],
        );
        assert_eq!(
            reported,
            threads_per_core.to_string(),
            "case {case:?}: expected {instance_type} to report defaultThreadsPerCore \
             {threads_per_core}, got {reported:?}"
        );
    }
}

/// The invariant behind those rows: a published list of core counts is an ascending ladder of
/// distinct counts inside the type's OWN cores, ending at the cores it runs by default — whatever
/// steps its hardware takes them in.
#[tokio::test]
async fn published_core_counts_are_an_ascending_ladder_inside_the_types_own_cores() {
    let (router, _engine) = ec2_query::emulator();
    for instance_type in [
        "m7g.medium",
        "m7g.16xlarge",
        "r7a.medium",
        "r7a.12xlarge",
        "r7a.metal-48xl",
        "d3.xlarge",
        "d3en.xlarge",
        "c8gb.48xlarge",
    ] {
        let case = instance_type;
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let default_cores =
            instance_type_member_number(case, &body, &["vCpuInfo", "defaultCores"]) as i64;
        let counts: Vec<i64> = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"])
            .iter()
            .map(|count| {
                count
                    .parse()
                    .unwrap_or_else(|_| panic!("case {case:?}: a core count, got {count:?}"))
            })
            .collect();
        assert!(
            !counts.is_empty(),
            "case {case:?}: {instance_type} publishes no core count at all"
        );
        assert!(
            counts.windows(2).all(|pair| pair[0] < pair[1]),
            "case {case:?}: expected {instance_type} to publish an ascending ladder, got {counts:?}"
        );
        assert!(
            counts.iter().all(|count| (1..=default_cores).contains(count)),
            "case {case:?}: expected every count of {instance_type} between 1 and the \
             {default_cores} cores it runs, got {counts:?}"
        );
        assert_eq!(
            counts.last().copied(),
            Some(default_cores),
            "case {case:?}: expected the ladder of {instance_type} to end at its {default_cores} \
             cores, got {counts:?}"
        );
    }
}

/// The invariant behind the published figures: they are facts of the type, so the sustained EBS
/// bandwidth of a wide size is not its narrowest sibling's figure times the widths between them,
/// and no size sustains more bandwidth than it reaches.
#[tokio::test]
async fn a_published_figure_is_not_the_narrowest_size_times_its_width() {
    let (router, _engine) = ec2_query::emulator();
    let case = "the narrowest size against the one thirty-two times its width";
    let sustained_mbps = |body: &str| {
        instance_type_member_number(
            case,
            body,
            &["ebsInfo", "ebsOptimizedInfo", "baselineBandwidthInMbps"],
        )
    };
    // The widths these pairs stand in: the `8xlarge` of either ladder carries 32 times the vCPUs
    // of its `medium`.
    let widths = 32.0;

    for (narrow, wide) in [("m7g.medium", "m7g.8xlarge"), ("r7a.medium", "r7a.8xlarge")] {
        let narrow_body = described_instance_type(case, &router, REGION, narrow).await;
        let wide_body = described_instance_type(case, &router, REGION, wide).await;
        let (narrow_mbps, wide_mbps) = (sustained_mbps(&narrow_body), sustained_mbps(&wide_body));
        assert!(
            wide_mbps > narrow_mbps,
            "case {case:?}: {wide} must sustain more than {narrow}, got {wide_mbps} against \
             {narrow_mbps}"
        );
        assert!(
            (wide_mbps - narrow_mbps * widths).abs() > 1.0,
            "case {case:?}: {wide} sustains {wide_mbps} Mbps, {widths} times the {narrow_mbps} \
             Mbps of {narrow} — a size-derived figure rather than a published one"
        );
        for (instance_type, body) in [(narrow, &narrow_body), (wide, &wide_body)] {
            let reached = instance_type_member_number(
                case,
                body,
                &["ebsInfo", "ebsOptimizedInfo", "maximumBandwidthInMbps"],
            );
            let sustained = sustained_mbps(body);
            assert!(
                reached >= sustained,
                "case {case:?}: {instance_type} reaches {reached} Mbps under the {sustained} \
                 Mbps it sustains"
            );
            let card_sustained = instance_type_member_number(
                case,
                body,
                &card("baselineBandwidthInGbps"),
            );
            let card_reached =
                instance_type_member_number(case, body, &card("peakBandwidthInGbps"));
            assert!(
                card_reached >= card_sustained,
                "case {case:?}: the card of {instance_type} reports a peak of {card_reached} \
                 Gbps under the {card_sustained} Gbps it sustains"
            );
        }
    }
}

/// Reading a type twice reports it identically: a published row is a fact of the catalog, so
/// neither call changes what the other sees.
#[tokio::test]
async fn describing_a_type_twice_reports_the_same_row() {
    let (router, _engine) = ec2_query::emulator();
    let case = "the same type read twice";
    for instance_type in ["m7g.12xlarge", "r7a.12xlarge", "d3.xlarge", "c8gb.48xlarge"] {
        let first = described_instance_type(case, &router, REGION, instance_type).await;
        let second = described_instance_type(case, &router, REGION, instance_type).await;
        for path in [
            card("baselineBandwidthInGbps").to_vec(),
            card("defaultEnaQueueCountPerInterface").to_vec(),
            vec!["ebsInfo", "maximumEbsAttachments"],
        ] {
            let before = reported_instance_type_member(case, &first, &path);
            let after = reported_instance_type_member(case, &second, &path);
            assert_eq!(
                before, after,
                "case {case:?}: {instance_type} reported {path:?} {before:?} and then {after:?}"
            );
        }
        let before = reported_instance_type_list(case, &first, &["vCpuInfo", "validCores"]);
        let after = reported_instance_type_list(case, &second, &["vCpuInfo", "validCores"]);
        assert_eq!(
            before, after,
            "case {case:?}: {instance_type} reported validCores {before:?} and then {after:?}"
        );
    }
}
