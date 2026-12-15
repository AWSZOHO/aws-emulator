// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the families whose published rows the catalog carries
//! for the newest AWS Graviton storage compute, extended-storage Intel, AWS Graviton4 storage and
//! 3rd generation AMD EPYC / AWS Graviton2 general purpose hardware.
//!
//! The rule under test: every member of a row is the figure AWS publishes for THAT instance type,
//! read off the type's own catalog row rather than computed from the size multiplier in its name —
//! the bandwidth one of its network cards sustains and reaches, the published column of that card,
//! the ENA queues one of its interfaces is given by default, the core counts it can be configured
//! with and the additional features of its processor. The two list members are always serialized as
//! LISTS (`VCpuInfo$ValidCores`, `ProcessorInfo$SupportedFeatures`), whatever their length, and the
//! interfaces of a type with more than one card are spread over those cards, so their counts add up
//! to the instance's published total.
//!
//! The rows of each table differ along what the rule generalises over: the family (five of them,
//! on four hardware generations and three processor vendors), the place of the size on its ladder
//! (the narrowest size, the sizes that burst above their share, the first size with a dedicated
//! share, the widest virtualized size and the bare metal sizes), the figure itself (fractions of a
//! Gbps through a whole host's 200, queue counts from two to thirty-two) and the SHAPE of a
//! published core-count list (every count, the even ones from four, every count up to a compute
//! complex and then the multiples of it, and a list no step describes). Every call goes over the
//! wire the service speaks, through the shared `super::ec2_query` harness.

use super::ec2_query::{
    self, described_instance_type, element, elements, instance_type_member_number,
    reported_instance_type_list, required, required_instance_type_member,
};

/// The Region every call here is signed for: the published hardware of an instance type is the
/// same in every Region, so one Region covers the rules.
const REGION: &str = "us-west-2";

/// How close two published figures have to be to be the same figure.
const FIGURE_TOLERANCE: f64 = 0.0001;

/// The member path of one figure of the first network card of the reported type.
fn card(member: &str) -> [&str; 4] {
    ["networkInfo", "networkCards", "item", member]
}

/// One row of the network table: what the type's own published row serves on its card.
struct CardRow {
    /// The case the row stands for, named in every assertion it fails.
    case: &'static str,
    instance_type: &'static str,
    /// `NetworkCardInfo$BaselineBandwidthInGbps` and `$PeakBandwidthInGbps`.
    baseline_gbps: f64,
    peak_gbps: f64,
    /// `NetworkCardInfo$NetworkPerformance` — the column of the CARD, which a type whose card
    /// reaches less than the instance is given publishes below the instance's own column.
    card_performance: &'static str,
    /// `NetworkCardInfo$DefaultEnaQueueCountPerInterface`.
    default_queues: &'static str,
}

/// The rule over the network members: each one is the published fact of the type whose card it is.
#[tokio::test]
async fn a_card_of_these_families_serves_the_published_figures_of_its_own_type() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [CardRow; 16] = [
        // The AWS Graviton2 general purpose ladder: what each burst size SUSTAINS under the one
        // ceiling its column names is the published figure of its own row, and every size is given
        // the ENA queues that host's adapter carries whatever its vCPUs.
        CardRow {
            case: "the narrowest size of the AWS Graviton2 general purpose ladder",
            instance_type: "m6g.medium",
            baseline_gbps: 0.5,
            peak_gbps: 10.0,
            card_performance: "Up to 10 Gigabit",
            default_queues: "8",
        },
        CardRow {
            case: "the size above it, which sustains more than twice its share",
            instance_type: "m6g.large",
            baseline_gbps: 0.75,
            peak_gbps: 10.0,
            card_performance: "Up to 10 Gigabit",
            default_queues: "8",
        },
        CardRow {
            case: "a middle size of that ladder",
            instance_type: "m6g.xlarge",
            baseline_gbps: 1.25,
            peak_gbps: 10.0,
            card_performance: "Up to 10 Gigabit",
            default_queues: "8",
        },
        CardRow {
            case: "the widest size of that ladder still below a dedicated share",
            instance_type: "m6g.4xlarge",
            baseline_gbps: 5.0,
            peak_gbps: 10.0,
            card_performance: "Up to 10 Gigabit",
            default_queues: "8",
        },
        CardRow {
            case: "the first size of that ladder whose column names what it sustains",
            instance_type: "m6g.8xlarge",
            baseline_gbps: 12.0,
            peak_gbps: 12.0,
            card_performance: "12 Gigabit",
            default_queues: "8",
        },
        // The 3rd generation AMD EPYC general purpose ladder, whose burst sizes sustain a share of
        // a 50 Gigabit host counted off their vCPUs.
        CardRow {
            case: "the narrowest size of the 3rd generation AMD EPYC general purpose ladder",
            instance_type: "m6a.large",
            baseline_gbps: 0.781,
            peak_gbps: 12.5,
            card_performance: "Up to 12.5 Gigabit",
            default_queues: "2",
        },
        CardRow {
            case: "the step of that ladder above it",
            instance_type: "m6a.xlarge",
            baseline_gbps: 1.562,
            peak_gbps: 12.5,
            card_performance: "Up to 12.5 Gigabit",
            default_queues: "4",
        },
        CardRow {
            case: "the widest AMD size still below a dedicated share",
            instance_type: "m6a.4xlarge",
            baseline_gbps: 6.25,
            peak_gbps: 12.5,
            card_performance: "Up to 12.5 Gigabit",
            default_queues: "8",
        },
        // The AWS Graviton4 storage ladder: a share of 0.586 Gigabit per vCPU, rounded to the three
        // decimals the published figures carry, except the one size whose published figure is the
        // adapter's own ceiling.
        CardRow {
            case: "the narrowest size of the AWS Graviton4 storage ladder",
            instance_type: "i8g.large",
            baseline_gbps: 1.172,
            peak_gbps: 10.0,
            card_performance: "Up to 10 Gigabit",
            default_queues: "2",
        },
        CardRow {
            case: "the size of that ladder whose column names a 12 Gigabit ceiling",
            instance_type: "i8g.2xlarge",
            baseline_gbps: 4.688,
            peak_gbps: 12.0,
            card_performance: "Up to 12 Gigabit",
            default_queues: "8",
        },
        CardRow {
            case: "the size of that ladder whose published figure is the adapter's ceiling",
            instance_type: "i8g.8xlarge",
            baseline_gbps: 25.0,
            peak_gbps: 25.0,
            card_performance: "Up to 25 Gigabit",
            default_queues: "8",
        },
        CardRow {
            case: "the size of that ladder whose figure carries three decimals",
            instance_type: "i8g.12xlarge",
            baseline_gbps: 28.125,
            peak_gbps: 28.125,
            // The published column writes the figure to two decimals where the Gbps members carry
            // three, so the text and the figures of one card are read from one published fact
            // rather than from each other.
            card_performance: "Up to 28.12 Gigabit",
            default_queues: "8",
        },
        CardRow {
            case: "the size of that ladder that holds half its host",
            instance_type: "i8g.24xlarge",
            baseline_gbps: 56.25,
            peak_gbps: 56.25,
            card_performance: "Up to 56.25 Gigabit",
            default_queues: "16",
        },
        CardRow {
            case: "the bare metal size of that half host, whose guest drives the adapter itself",
            instance_type: "i8g.metal-24xl",
            baseline_gbps: 56.25,
            peak_gbps: 56.25,
            card_performance: "Up to 56.25 Gigabit",
            default_queues: "32",
        },
        // The extended-storage Intel ladder, whose sizes publish 200 Gigabit per host and whose
        // cards from the `12xlarge` up name a ceiling of their own.
        CardRow {
            case: "the narrowest size of the extended-storage Intel ladder",
            instance_type: "i7ie.large",
            baseline_gbps: 2.083,
            peak_gbps: 25.0,
            card_performance: "Up to 25 Gigabit",
            default_queues: "2",
        },
        CardRow {
            case: "the size of that ladder whose card names a 75 Gigabit ceiling",
            instance_type: "i7ie.18xlarge",
            baseline_gbps: 75.0,
            peak_gbps: 75.0,
            card_performance: "Up to 75 Gigabit",
            default_queues: "16",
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
        for (member, expected) in [
            ("networkPerformance", row.card_performance),
            ("defaultEnaQueueCountPerInterface", row.default_queues),
        ] {
            let reported = required_instance_type_member(case, &body, &card(member));
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the card of {} to report {member} {expected:?}, got \
                 {reported:?}",
                row.instance_type
            );
        }
    }
}

/// One row of the core-count table: the counts the type publishes, whatever shape they take.
struct CoreRow {
    /// The case the row stands for, named in every assertion it fails.
    case: &'static str,
    instance_type: &'static str,
    /// Every entry of `VCpuInfo$ValidCores`, in the order the type reports them.
    valid_cores: Vec<i64>,
}

/// The rule over `VCpuInfo$ValidCores`: the counts a type can be configured with are the list AWS
/// publishes for that type, served as one entry per count.
#[tokio::test]
async fn a_type_of_these_families_serves_its_published_core_counts_as_a_list() {
    let (router, _engine) = ec2_query::emulator();
    let even_from_four = |cores: i64| -> Vec<i64> { (2..=cores / 2).map(|pair| pair * 2).collect() };
    let rows = [
        CoreRow {
            case: "a Graviton size whose cores are enabled a pair at a time",
            instance_type: "c9gd.16xlarge",
            valid_cores: even_from_four(64),
        },
        CoreRow {
            case: "the size of that ladder that holds the whole host, on the same terms",
            instance_type: "c9gd.48xlarge",
            valid_cores: even_from_four(192),
        },
        CoreRow {
            case: "the whole host of the AWS Graviton4 storage ladder",
            instance_type: "i8g.48xlarge",
            valid_cores: even_from_four(192),
        },
        CoreRow {
            case: "a narrower size of that ladder, whose cores are enabled one by one",
            instance_type: "i8g.8xlarge",
            valid_cores: (1..=32).collect(),
        },
        CoreRow {
            case: "the whole host of the extended-storage Intel ladder, taken one core at a time",
            instance_type: "i7ie.48xlarge",
            valid_cores: (1..=96).collect(),
        },
        CoreRow {
            case: "an AMD size whose cores are enabled inside one compute complex and then whole",
            instance_type: "m6a.12xlarge",
            valid_cores: vec![1, 2, 3, 4, 5, 6, 7, 8, 16, 24],
        },
        CoreRow {
            case: "the AMD size whose published list is the even counts to sixteen, then all",
            instance_type: "m6a.16xlarge",
            valid_cores: vec![4, 6, 8, 10, 12, 14, 16, 32],
        },
        CoreRow {
            case: "the AMD size that adds its own half to that list",
            instance_type: "m6a.24xlarge",
            valid_cores: vec![4, 6, 8, 10, 12, 14, 16, 32, 48],
        },
        CoreRow {
            case: "the AMD size whose cores sit on both processors",
            instance_type: "m6a.32xlarge",
            valid_cores: vec![8, 12, 16, 20, 24, 28, 32, 64],
        },
        CoreRow {
            case: "the AMD size that holds every core of both",
            instance_type: "m6a.48xlarge",
            valid_cores: vec![8, 12, 16, 20, 24, 28, 32, 64, 96],
        },
        CoreRow {
            case: "the AMD size whose list is the even counts up to its own",
            instance_type: "m6a.8xlarge",
            valid_cores: vec![4, 6, 8, 10, 12, 14, 16],
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let reported: Vec<i64> = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"])
            .iter()
            .map(|count| {
                count.parse().unwrap_or_else(|_| {
                    panic!("case {case:?}: a core count must be a number, got {count:?}")
                })
            })
            .collect();
        assert_eq!(
            reported, row.valid_cores,
            "case {case:?}: expected {} to publish validCores {:?}, got {reported:?}",
            row.instance_type, row.valid_cores
        );
        // Whatever its shape, the list ends at the cores the type runs by default: no caller can
        // ask a type for more cores than it has.
        let cores = instance_type_member_number(case, &body, &["vCpuInfo", "defaultCores"]);
        let widest = f64::from(i32::try_from(*row.valid_cores.last().unwrap_or(&0)).unwrap_or(0));
        assert!(
            (widest - cores).abs() < FIGURE_TOLERANCE,
            "case {case:?}: {} publishes {widest} cores at the end of its list and runs {cores}",
            row.instance_type
        );
    }
}

/// The rule over `ProcessorInfo$SupportedFeatures`: the additional features a processor publishes
/// are the type's own list, served as one entry per feature — a virtualized size of a host that is
/// also offered bare metal publishes both of them, and a type whose processor publishes none
/// reports the member not at all.
#[tokio::test]
async fn a_type_of_these_families_serves_its_published_processor_features_as_a_list() {
    let (router, _engine) = ec2_query::emulator();
    for (case, instance_type, expected) in [
        (
            "the narrowest virtualized size of the extended-storage Intel ladder",
            "i7ie.large",
            vec!["nested-virtualization", "metal-compatibility"],
        ),
        (
            "a middle size of that ladder",
            "i7ie.6xlarge",
            vec!["nested-virtualization", "metal-compatibility"],
        ),
        (
            "the widest virtualized size of that ladder",
            "i7ie.48xlarge",
            vec!["nested-virtualization", "metal-compatibility"],
        ),
        (
            "the bare metal size of that host, which runs no hypervisor inside a guest",
            "i7ie.metal-24xl",
            Vec::new(),
        ),
        (
            "a size of the AWS Graviton4 storage ladder, whose processor publishes no feature",
            "i8g.24xlarge",
            Vec::new(),
        ),
    ] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let processor_info = required(case, &body, "processorInfo");
        let reported = element(&processor_info, "supportedFeatures")
            .map(|features| elements(&features, "item"))
            .unwrap_or_default();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {instance_type} to publish supportedFeatures {expected:?}, \
             got {reported:?}"
        );
    }
}

/// The invariant over a type's network cards: an interface is attached to ONE card, so the
/// interfaces the cards of a type take add up to the instance's published total — on a type with
/// one card and on one whose two cards split an odd total alike.
#[tokio::test]
async fn the_cards_of_a_type_take_its_published_interfaces_between_them() {
    let (router, _engine) = ec2_query::emulator();
    for (case, instance_type) in [
        ("a type with two network cards", "i7ie.48xlarge"),
        (
            "the bare metal size of that host, which has the same two",
            "i7ie.metal-48xl",
        ),
        (
            "a type with two cards and an even interface total",
            "c6in.32xlarge",
        ),
        ("a type with one card", "i8g.24xlarge"),
        ("the narrowest size of another family", "m6g.large"),
    ] {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let count = |member: &str| -> i64 {
            let text =
                required_instance_type_member(case, &body, &["networkInfo", member]);
            text.parse()
                .unwrap_or_else(|_| panic!("case {case:?}: {member} must be a number, got {text:?}"))
        };
        let interfaces = count("maximumNetworkInterfaces");
        let reported_cards = count("maximumNetworkCards");
        // Read off the TREE: a card carries an `interfaceTypeSet` whose entries are `<item>`s of
        // their own, so the cards are the `<item>` children of `networkCards` and nothing else.
        let parsed = super::wire::document(case, &body);
        let network_info = parsed
            .descendants()
            .find(|node| node.is_element() && node.tag_name().name() == "networkInfo")
            .unwrap_or_else(|| panic!("case {case:?}: {instance_type} reports no networkInfo"));
        let per_card: Vec<i64> = super::wire::set_items(network_info, "networkCards")
            .into_iter()
            .map(|card| {
                let text = super::wire::child_text(card, "maximumNetworkInterfaces")
                    .unwrap_or_else(|| panic!("case {case:?}: a card reports no interfaces"));
                text.parse().unwrap_or_else(|_| {
                    panic!("case {case:?}: an interface count, got {text:?}")
                })
            })
            .collect();
        assert_eq!(
            i64::try_from(per_card.len()).unwrap_or_default(),
            reported_cards,
            "case {case:?}: {instance_type} reports {reported_cards} cards and serves \
             {per_card:?}"
        );
        assert_eq!(
            per_card.iter().sum::<i64>(),
            interfaces,
            "case {case:?}: expected the cards of {instance_type} to take its {interfaces} \
             interfaces between them, got {per_card:?}"
        );
    }
}
