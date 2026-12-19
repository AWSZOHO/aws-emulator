// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the storage optimized families whose local store is
//! an AWS Nitro SSD and for the general purpose family built for the network on the same
//! hardware as its compute optimized sibling.
//!
//! The rule under test: every figure of an instance type's network card, its EBS-optimized
//! performance and its local instance store is the fact AWS PUBLISHES for that type — read off
//! the type's own catalog row — rather than a figure scaled from the size multiplier in its name
//! or a generic template's. Three readings of that one rule are asserted here:
//!
//! 1. A card reports the published figures of its own type: the two Gbps figures, the words of
//!    the "Network performance" column (the instance's own, and the ceiling ONE card of a
//!    multi-card type reaches where that differs), the interfaces the card attaches, the ENA
//!    queues one interface is given by default, the queues the whole card holds, the most one
//!    interface may be given and the interfaces the card takes beyond the published ones. A type
//!    whose adapter publishes no queue TOTAL reports neither that total nor those additional
//!    interfaces rather than an invented figure, and a size that carries two cards reports one
//!    entry per card, each carrying the instance's whole figure.
//! 2. The four published EBS figures and the local devices of a type are its own: a baseline the
//!    narrow sizes burst above and a dedicated figure from the width its family's table names,
//!    and a device count and size that do not follow from the size multiplier — a published
//!    1,875 GB device is not 1,874 GB.
//! 3. Along one family's ladder the queues an interface is given never fall as the size grows,
//!    never pass the ceiling the size's own row publishes and never pass the queues the whole
//!    card holds.
//!
//! Every call goes over the wire the service speaks, through the shared `super::ec2_query`
//! harness, and the rows of each table differ along what the rule generalises over: the silicon
//! and hardware generation (AWS Graviton2 with a 100 Gigabit adapter, AWS Graviton4 with extended
//! local devices, a network optimized Ice Lake host), the place of a size on its ladder (the
//! narrowest size, a burst size below the family's dedicated share, the first dedicated size, a
//! wide share, the size that holds the whole host and the bare metal size of that width), the
//! number of cards the size carries, and whether its adapter's queue count is configurable.

use super::ec2_query::{
    self, assert_published_ebs, described_instance_type, instance_type_member_number,
    reported_instance_type_list, reported_instance_type_member, required_instance_type_member,
};

/// The Region every call here is signed for. The published hardware of an instance type is the
/// same in every Region, so one Region covers the rule.
const REGION: &str = "us-west-2";

/// How close two published figures in Gbps have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.0001;

/// The member path of one figure of the first network card a type reports.
fn card(member: &str) -> [&str; 4] {
    ["networkInfo", "networkCards", "item", member]
}

/// One row of the card table: what one instance type's own published row serves for its card.
struct CardRow {
    /// The case the row stands for, named in every assertion it fails.
    case: &'static str,
    instance_type: &'static str,
    /// `NetworkInfo$NetworkPerformance`, the words of the instance's published column.
    performance: &'static str,
    /// `NetworkCardInfo$NetworkPerformance` — the column of ONE card, which names the ceiling
    /// that card's hardware reaches where the instance's column names something else, and the
    /// instance's own words otherwise.
    card_performance: &'static str,
    /// `NetworkCardInfo$BaselineBandwidthInGbps` and `$PeakBandwidthInGbps` of one card.
    baseline_gbps: f64,
    peak_gbps: f64,
    /// `NetworkCardInfo$MaximumNetworkInterfaces` — the interfaces ONE card attaches.
    interfaces: &'static str,
    /// `NetworkCardInfo$DefaultEnaQueueCountPerInterface`.
    queues: &'static str,
    /// `NetworkCardInfo$MaximumEnaQueueCount` and `$MaximumEnaQueueCountPerInterface`, where the
    /// type's row publishes the limits of its adapter, and `None` for a type that publishes no
    /// total for its card — which reports neither those limits nor the additional interfaces.
    queue_limits: Option<(&'static str, &'static str)>,
    /// `NetworkCardInfo$AdditionalFlexibleNetworkInterfaces`, where the row publishes it.
    additional_interfaces: Option<&'static str>,
    /// `NetworkInfo$MaximumNetworkCards` — how many cards the size carries.
    cards: usize,
}

/// Rule 1: each row's type serves the card facts published for that type.
#[tokio::test]
async fn a_published_row_serves_the_card_facts_of_its_storage_or_network_type() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [CardRow; 14] = [
        CardRow {
            case: "the narrowest size of the extended-storage Graviton ladder",
            instance_type: "i8ge.large",
            performance: "Up to 25 Gigabit",
            card_performance: "Up to 25 Gigabit",
            baseline_gbps: 3.125,
            peak_gbps: 25.0,
            interfaces: "3",
            queues: "2",
            queue_limits: Some(("6", "2")),
            additional_interfaces: Some("0"),
            cards: 1,
        },
        CardRow {
            case: "a burst size of that ladder whose vCPUs reach the adapter's default count",
            instance_type: "i8ge.2xlarge",
            performance: "Up to 25 Gigabit",
            card_performance: "Up to 25 Gigabit",
            baseline_gbps: 12.5,
            peak_gbps: 25.0,
            interfaces: "4",
            queues: "8",
            queue_limits: Some(("32", "8")),
            additional_interfaces: Some("0"),
            cards: 1,
        },
        CardRow {
            case: "the first size of that ladder whose share of the host is dedicated",
            instance_type: "i8ge.6xlarge",
            performance: "37.5 Gigabit",
            card_performance: "37.5 Gigabit",
            baseline_gbps: 37.5,
            peak_gbps: 37.5,
            interfaces: "10",
            queues: "8",
            queue_limits: Some(("96", "32")),
            additional_interfaces: Some("0"),
            cards: 1,
        },
        CardRow {
            case: "a wide share of that host, whose card's column names its own ceiling",
            instance_type: "i8ge.12xlarge",
            performance: "75 Gigabit",
            card_performance: "Up to 75 Gigabit",
            baseline_gbps: 75.0,
            peak_gbps: 75.0,
            interfaces: "12",
            queues: "16",
            queue_limits: Some(("192", "64")),
            additional_interfaces: Some("0"),
            cards: 1,
        },
        CardRow {
            case: "the virtualized size that holds half that host",
            instance_type: "i8ge.24xlarge",
            performance: "150 Gigabit",
            card_performance: "Up to 150 Gigabit",
            baseline_gbps: 150.0,
            peak_gbps: 150.0,
            interfaces: "24",
            queues: "16",
            queue_limits: Some(("384", "128")),
            additional_interfaces: Some("0"),
            cards: 1,
        },
        CardRow {
            case: "the bare metal size of that width, which is the same one card",
            instance_type: "i8ge.metal-24xl",
            performance: "150 Gigabit",
            card_performance: "Up to 150 Gigabit",
            baseline_gbps: 150.0,
            peak_gbps: 150.0,
            interfaces: "24",
            queues: "16",
            queue_limits: Some(("384", "128")),
            additional_interfaces: None,
            cards: 1,
        },
        CardRow {
            case: "the size of that host that holds it whole, across two cards",
            instance_type: "i8ge.48xlarge",
            performance: "300 Gigabit",
            card_performance: "Up to 300 Gigabit",
            baseline_gbps: 300.0,
            peak_gbps: 300.0,
            interfaces: "24",
            queues: "16",
            queue_limits: Some(("768", "128")),
            additional_interfaces: Some("0"),
            cards: 2,
        },
        CardRow {
            case: "the narrowest size of the Graviton2 network optimized storage ladder",
            instance_type: "im4gn.large",
            performance: "Up to 25 Gigabit",
            card_performance: "Up to 25 Gigabit",
            baseline_gbps: 3.125,
            peak_gbps: 25.0,
            interfaces: "3",
            queues: "2",
            queue_limits: None,
            additional_interfaces: None,
            cards: 1,
        },
        CardRow {
            case: "the first size of that ladder whose share of the host is dedicated",
            instance_type: "im4gn.4xlarge",
            performance: "25 Gigabit",
            card_performance: "25 Gigabit",
            baseline_gbps: 25.0,
            peak_gbps: 25.0,
            interfaces: "8",
            queues: "16",
            queue_limits: None,
            additional_interfaces: None,
            cards: 1,
        },
        CardRow {
            case: "the size of that ladder that holds the whole 100 Gigabit host",
            instance_type: "im4gn.16xlarge",
            performance: "100 Gigabit",
            card_performance: "100 Gigabit",
            baseline_gbps: 100.0,
            peak_gbps: 100.0,
            interfaces: "15",
            queues: "32",
            queue_limits: None,
            additional_interfaces: None,
            cards: 1,
        },
        CardRow {
            case: "the narrowest size of the network optimized Ice Lake general purpose ladder",
            instance_type: "m6in.large",
            performance: "Up to 25 Gigabit",
            card_performance: "Up to 25 Gigabit",
            baseline_gbps: 3.125,
            peak_gbps: 25.0,
            interfaces: "3",
            queues: "2",
            queue_limits: Some(("6", "2")),
            additional_interfaces: Some("0"),
            cards: 1,
        },
        CardRow {
            case: "a wide share of that host, which takes interfaces beyond the published ones",
            instance_type: "m6in.12xlarge",
            performance: "75 Gigabit",
            card_performance: "75 Gigabit",
            baseline_gbps: 75.0,
            peak_gbps: 75.0,
            interfaces: "8",
            queues: "16",
            queue_limits: Some(("128", "32")),
            additional_interfaces: Some("4"),
            cards: 1,
        },
        CardRow {
            case: "the size of that host given fifteen interfaces of sixteen queues each",
            instance_type: "m6in.16xlarge",
            performance: "100 Gigabit",
            card_performance: "100 Gigabit",
            baseline_gbps: 100.0,
            peak_gbps: 100.0,
            interfaces: "15",
            queues: "16",
            queue_limits: Some(("240", "32")),
            additional_interfaces: Some("1"),
            cards: 1,
        },
        CardRow {
            case: "the bare metal size of that host, whose two cards each carry its whole figure",
            instance_type: "m6in.metal",
            performance: "200 Gigabit",
            card_performance: "Up to 170 Gigabit",
            baseline_gbps: 200.0,
            peak_gbps: 200.0,
            interfaces: "8",
            queues: "32",
            queue_limits: None,
            additional_interfaces: None,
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
            (vec!["networkInfo", "networkPerformance"], row.performance),
            (card("networkPerformance").to_vec(), row.card_performance),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {} to report {path:?} {expected:?}, got {reported:?}",
                row.instance_type
            );
        }
        for (member, expected) in [
            ("maximumNetworkInterfaces", Some(row.interfaces)),
            ("defaultEnaQueueCountPerInterface", Some(row.queues)),
            ("maximumEnaQueueCount", row.queue_limits.map(|pair| pair.0)),
            (
                "maximumEnaQueueCountPerInterface",
                row.queue_limits.map(|pair| pair.1),
            ),
            (
                "additionalFlexibleNetworkInterfaces",
                row.additional_interfaces,
            ),
        ] {
            let reported = reported_instance_type_member(case, &body, &card(member));
            assert_eq!(
                reported.as_deref(),
                expected,
                "case {case:?}: expected the card of {} to report {member} {expected:?}, got \
                 {reported:?}",
                row.instance_type
            );
        }
        // A size that carries several cards reports one entry per card, and the count it
        // publishes is that many.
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

/// One row of the storage table: the published EBS performance and local devices of one type.
struct StorageRow {
    case: &'static str,
    instance_type: &'static str,
    /// `(sustained Mbps, sustained IOPS, the Mbps it reaches, the IOPS it reaches)`.
    ebs: (f64, f64, f64, f64),
    /// `InstanceStorageInfo$Disks` — `(devices, GB each)` — and the total they add up to.
    devices: (&'static str, &'static str),
    total_size_gb: &'static str,
}

/// Rule 2: the EBS figures and the local devices of a type are the published ones.
#[tokio::test]
async fn a_published_row_serves_the_ebs_and_local_devices_of_its_own_type() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [StorageRow; 6] = [
        StorageRow {
            case: "the narrowest extended-storage size, which holds a part of one device",
            instance_type: "i8ge.large",
            ebs: (625.0, 2_500.0, 10_000.0, 40_000.0),
            devices: ("1", "1250"),
            total_size_gb: "1250",
        },
        StorageRow {
            case: "the size of that ladder whose two whole devices are its recorded row",
            instance_type: "i8ge.6xlarge",
            ebs: (7_500.0, 30_000.0, 10_000.0, 40_000.0),
            devices: ("2", "7500"),
            total_size_gb: "15000",
        },
        StorageRow {
            case: "the size of that host that holds every one of its devices",
            instance_type: "i8ge.48xlarge",
            ebs: (60_000.0, 240_000.0, 60_000.0, 240_000.0),
            devices: ("16", "7500"),
            total_size_gb: "120000",
        },
        StorageRow {
            case: "a Graviton2 network optimized storage size, whose device is 1,875 GB",
            instance_type: "im4gn.xlarge",
            ebs: (2_500.0, 10_000.0, 10_000.0, 40_000.0),
            devices: ("1", "1875"),
            total_size_gb: "1875",
        },
        StorageRow {
            case: "the first size of that ladder whose EBS bandwidth is dedicated",
            instance_type: "im4gn.4xlarge",
            ebs: (10_000.0, 40_000.0, 10_000.0, 40_000.0),
            devices: ("1", "7500"),
            total_size_gb: "7500",
        },
        StorageRow {
            case: "the size of that ladder that holds the whole host's four devices",
            instance_type: "im4gn.16xlarge",
            ebs: (40_000.0, 160_000.0, 40_000.0, 160_000.0),
            devices: ("4", "7500"),
            total_size_gb: "30000",
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        assert_published_ebs(case, &body, row.ebs);
        let (devices, gb_each) = row.devices;
        for (path, expected) in [
            (
                vec!["instanceStorageInfo", "disks", "item", "count"],
                devices,
            ),
            (
                vec!["instanceStorageInfo", "disks", "item", "sizeInGB"],
                gb_each,
            ),
            (
                vec!["instanceStorageInfo", "totalSizeInGB"],
                row.total_size_gb,
            ),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {} to report {path:?} {expected:?}, got {reported:?}",
                row.instance_type
            );
        }
    }
}

/// The attachment limit a type publishes is its own too, and so is whether that limit belongs to
/// its volumes alone: the extended-storage family's volumes are attached to EBS hardware of the
/// type's own, while its bare metal size shares one pool with its devices and its interfaces.
#[tokio::test]
async fn a_published_row_serves_the_attachment_limit_kind_of_its_own_type() {
    let (router, _engine) = ec2_query::emulator();
    for (case, instance_type, limit_kind) in [
        (
            "the extended-storage size whose recorded row publishes its own limit",
            "i8ge.6xlarge",
            ("32", "dedicated"),
        ),
        (
            "the bare metal size of that host, which shares its one pool",
            "i8ge.metal-48xl",
            ("79", "shared"),
        ),
    ] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let (attachments, kind) = limit_kind;
        for (member, expected) in [
            ("maximumEbsAttachments", attachments),
            ("attachmentLimitType", kind),
        ] {
            let reported = required_instance_type_member(case, &body, &["ebsInfo", member]);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {instance_type} to report {member} {expected:?}, got \
                 {reported:?}"
            );
        }
    }
}

/// Rule 3: the invariant behind the queue figures — along one ladder the queues an interface is
/// given never fall as the size grows, never pass the ceiling the size's own row publishes, and
/// never pass the queues the whole card holds.
#[tokio::test]
async fn the_queue_counts_of_a_published_ladder_hold_along_it() {
    let (router, _engine) = ec2_query::emulator();
    let ladders: [&[&str]; 2] = [
        &[
            "i8ge.large",
            "i8ge.xlarge",
            "i8ge.2xlarge",
            "i8ge.3xlarge",
            "i8ge.6xlarge",
            "i8ge.12xlarge",
            "i8ge.18xlarge",
            "i8ge.24xlarge",
            "i8ge.48xlarge",
        ],
        &[
            "m6in.large",
            "m6in.xlarge",
            "m6in.2xlarge",
            "m6in.4xlarge",
            "m6in.8xlarge",
            "m6in.12xlarge",
            "m6in.16xlarge",
            "m6in.24xlarge",
            "m6in.32xlarge",
        ],
    ];
    for ladder in ladders {
        let mut previous_default = 0.0;
        for instance_type in ladder {
            let case = instance_type;
            let body = described_instance_type(case, &router, REGION, instance_type).await;
            let default =
                instance_type_member_number(case, &body, &card("defaultEnaQueueCountPerInterface"));
            let ceiling =
                instance_type_member_number(case, &body, &card("maximumEnaQueueCountPerInterface"));
            let per_card = instance_type_member_number(case, &body, &card("maximumEnaQueueCount"));
            assert!(
                default >= previous_default,
                "case {case:?}: expected the default queue count not to fall below the \
                 {previous_default} of the narrower size, got {default}"
            );
            assert!(
                default <= ceiling,
                "case {case:?}: expected the default queue count to stay at or under the \
                 published ceiling {ceiling}, got {default}"
            );
            assert!(
                ceiling <= per_card,
                "case {case:?}: expected the per-interface ceiling to stay at or under the \
                 {per_card} queues the card holds, got {ceiling}"
            );
            previous_default = default;
        }
    }
}
