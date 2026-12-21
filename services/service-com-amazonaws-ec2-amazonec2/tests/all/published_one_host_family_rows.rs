// SPDX-License-Identifier: CC0-1.0

//! The per-instance-type hardware facts `DescribeInstanceTypes` publishes for two families that
//! share a host with another family, driven over the wire this service speaks (`ec2Query`;
//! README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: the EBS performance and attachment limit, the network column and the
//! figures of the card that carries it, the interfaces a size attaches and the addresses each of
//! them takes, the ENA queue counts of its adapter, its processor's sustained frequency, the
//! connection-tracking default and the core counts it can be configured with are FACTS AWS
//! publishes per instance type
//! (`smithy_query(query="shape",shape="InstanceTypeInfo")`), not functions of the size suffix —
//! so two families carved out of ONE host publish the same figures at the same size, whatever
//! each family's name says about the memory it is offered per vCPU.
//!
//! The rows span what that generalises over: the memory optimized family on the newest AWS
//! Graviton hardware beside the family with local NVMe devices on that same host, and the
//! eighth generation Intel general purpose family with those devices beside the compute optimized
//! one on ITS host — two hardware generations, two processor vendors, and every step of both size
//! ladders including the bare metal ones. What the two families of one host do NOT share is what
//! follows from their names and from the local store itself, which the second test pins.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    assert_published_ebs, described_instance_type, emulator, instance_type_member_number,
    reported_instance_type_list,
    reported_instance_type_member, reported_network_cards, required_instance_type_member,
};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// Two families carved out of ONE host: the one under test and the sibling whose rows carry the
/// same host's published figures.
struct HostPair {
    case: &'static str,
    /// The family whose rows this fix recorded.
    family: &'static str,
    /// The family on the same host whose rows the catalog already held.
    sibling: &'static str,
    /// The size suffixes both families are offered in.
    sizes: &'static [&'static str],
    /// Whether both families carry the host's local NVMe devices, so the store is one of the
    /// figures they share: a family whose name carries no `d` holds none at all.
    shares_instance_store: bool,
}

/// The pairs under test.
const PAIRS: &[HostPair] = &[
    HostPair {
        case: "the newest AWS Graviton memory optimized family and its sibling with local devices",
        family: "r9g",
        sibling: "r9gd",
        sizes: &[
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
        ],
        shares_instance_store: false,
    },
    HostPair {
        case: "the eighth generation Intel general purpose family with local devices and the \
               compute optimized one on the same host",
        family: "m8id",
        sibling: "c8id",
        sizes: &[
            "large",
            "xlarge",
            "2xlarge",
            "4xlarge",
            "8xlarge",
            "12xlarge",
            "16xlarge",
            "24xlarge",
            "32xlarge",
            "48xlarge",
            "96xlarge",
            "metal-48xl",
            "metal-96xl",
        ],
        shares_instance_store: true,
    },
];

/// The members that are facts of the HOST, each as the path to it inside a reported instance
/// type.
const HOST_MEMBERS: &[&[&str]] = &[
    &["ebsInfo", "ebsOptimizedInfo", "baselineBandwidthInMbps"],
    &["ebsInfo", "ebsOptimizedInfo", "baselineThroughputInMBps"],
    &["ebsInfo", "ebsOptimizedInfo", "baselineIops"],
    &["ebsInfo", "ebsOptimizedInfo", "maximumBandwidthInMbps"],
    &["ebsInfo", "ebsOptimizedInfo", "maximumThroughputInMBps"],
    &["ebsInfo", "ebsOptimizedInfo", "maximumIops"],
    &["ebsInfo", "maximumEbsAttachments"],
    &["ebsInfo", "attachmentLimitType"],
    &["networkInfo", "networkPerformance"],
    &["networkInfo", "maximumNetworkInterfaces"],
    &["networkInfo", "maximumNetworkCards"],
    &["networkInfo", "ipv4AddressesPerInterface"],
    &["networkInfo", "ipv6AddressesPerInterface"],
    &[
        "networkInfo",
        "connectionTrackingConfiguration",
        "defaultTcpEstablishedTimeout",
    ],
    &["processorInfo", "sustainedClockSpeedInGhz"],
];

/// The list members that are facts of the host as well, read entry by entry.
const HOST_LISTS: &[&[&str]] = &[
    &["vCpuInfo", "validCores"],
    &["networkInfo", "bandwidthWeightings"],
];

/// The one reported body of `instance_type`.
async fn described(case: &str, router: &MultiServiceRouter, instance_type: &str) -> String {
    described_instance_type(case, router, REGION, instance_type).await
}

/// Rule: at every size, a family reports the figures of the host it is carved out of — the same
/// ones the family sharing that host reports for the same size.
#[tokio::test]
async fn two_families_of_one_host_publish_that_hosts_figures() {
    let (router, _engine) = emulator();

    for pair in PAIRS {
        for size in pair.sizes {
            let family_type = format!("{}.{size}", pair.family);
            let sibling_type = format!("{}.{size}", pair.sibling);
            let case = format!("{} ({family_type} beside {sibling_type})", pair.case);
            let described_family = described(&case, &router, &family_type).await;
            let described_sibling = described(&case, &router, &sibling_type).await;

            for path in HOST_MEMBERS {
                let reported = reported_instance_type_member(&case, &described_family, path);
                let published = reported_instance_type_member(&case, &described_sibling, path);
                assert_eq!(
                    reported, published,
                    "case {case:?}: expected {path:?} {published:?} — the figure its host \
                     publishes — got {reported:?}"
                );
            }
            for path in HOST_LISTS {
                let reported = reported_instance_type_list(&case, &described_family, path);
                let published = reported_instance_type_list(&case, &described_sibling, path);
                assert_eq!(
                    reported, published,
                    "case {case:?}: expected {path:?} {published:?}, got {reported:?}"
                );
            }
            let reported_cards = reported_network_cards(&case, &described_family);
            let published_cards = reported_network_cards(&case, &described_sibling);
            assert_eq!(
                reported_cards, published_cards,
                "case {case:?}: expected the host's network cards {published_cards:?}, got \
                 {reported_cards:?}"
            );

            // The local devices are the host's too for two families that both carry them, and a
            // family whose name carries no `d` holds none of them at all.
            let store_members: &[&[&str]] = &[
                &["instanceStorageSupported"],
                &["instanceStorageInfo", "totalSizeInGB"],
                &["instanceStorageInfo", "disks", "item", "count"],
                &["instanceStorageInfo", "disks", "item", "sizeInGB"],
            ];
            if pair.shares_instance_store {
                for path in store_members {
                    let reported = reported_instance_type_member(&case, &described_family, path);
                    let published = reported_instance_type_member(&case, &described_sibling, path);
                    assert_eq!(
                        reported, published,
                        "case {case:?}: expected the host's local devices at {path:?} \
                         {published:?}, got {reported:?}"
                    );
                }
            } else {
                let supported = required_instance_type_member(
                    &case,
                    &described_family,
                    &["instanceStorageSupported"],
                );
                let sibling_supported = required_instance_type_member(
                    &case,
                    &described_sibling,
                    &["instanceStorageSupported"],
                );
                assert_eq!(
                    (supported.as_str(), sibling_supported.as_str()),
                    ("false", "true"),
                    "case {case:?}: a family with no local devices reports none while its `d` \
                     sibling reports its own, got {supported:?} beside {sibling_supported:?}"
                );
            }
        }
    }
}

/// One size and the published figures its own row carries, written out independently of the
/// catalog that serves them.
struct PublishedRow {
    instance_type: &'static str,
    /// `(sustained Mbps, sustained IOPS, the Mbps it reaches, the IOPS it reaches)`.
    ebs: (f64, f64, f64, f64),
    /// How many Amazon EBS volumes it holds attached, and whether that limit is the volumes' own.
    attachments: (f64, &'static str),
    /// "The network performance", as the published column writes it.
    network_performance: &'static str,
    /// The interfaces it attaches and the private IPv4 addresses each of them takes.
    interfaces: (f64, f64),
    /// The interfaces one card takes beyond those, once its ENA queues are configured.
    additional_flexible_interfaces: f64,
    /// The sustained all-core frequency of its processor, in GHz.
    sustained_ghz: f64,
    /// The idle timeout, in seconds, its connection tracking applies to an established TCP
    /// connection.
    tcp_established_timeout: f64,
}

/// Rule, read absolutely: the figures above are the ones AWS publishes for the size, not a
/// function of its suffix — a narrow size of one family and a wide size of the other differ in
/// every one of them.
#[tokio::test]
async fn a_published_row_serves_the_figures_of_its_own_size() {
    let (router, _engine) = emulator();

    let rows = [
        PublishedRow {
            instance_type: "r9g.medium",
            ebs: (380.0, 2_500.0, 12_000.0, 48_000.0),
            attachments: (32.0, "dedicated"),
            network_performance: "Up to 15 Gigabit",
            interfaces: (2.0, 20.0),
            additional_flexible_interfaces: 0.0,
            sustained_ghz: 3.3,
            tcp_established_timeout: 350.0,
        },
        PublishedRow {
            instance_type: "r9g.16xlarge",
            ebs: (24_000.0, 96_000.0, 24_000.0, 96_000.0),
            attachments: (48.0, "dedicated"),
            network_performance: "34 Gigabit",
            interfaces: (16.0, 64.0),
            additional_flexible_interfaces: 0.0,
            sustained_ghz: 3.3,
            tcp_established_timeout: 350.0,
        },
        PublishedRow {
            instance_type: "m8id.4xlarge",
            ebs: (5_000.0, 20_000.0, 10_000.0, 40_000.0),
            attachments: (32.0, "dedicated"),
            network_performance: "Up to 15 Gigabit",
            interfaces: (8.0, 50.0),
            additional_flexible_interfaces: 0.0,
            sustained_ghz: 3.9,
            tcp_established_timeout: 350.0,
        },
        PublishedRow {
            instance_type: "m8id.96xlarge",
            ebs: (80_000.0, 480_000.0, 80_000.0, 480_000.0),
            attachments: (128.0, "dedicated"),
            network_performance: "100 Gigabit",
            interfaces: (24.0, 64.0),
            additional_flexible_interfaces: 0.0,
            sustained_ghz: 3.9,
            tcp_established_timeout: 350.0,
        },
    ];

    for row in rows {
        let case = row.instance_type;
        let body = described(case, &router, row.instance_type).await;

        assert_published_ebs(case, &body, row.ebs);

        let (attachments, limit_kind) = row.attachments;
        let reported_attachments =
            instance_type_member_number(case, &body, &["ebsInfo", "maximumEbsAttachments"]);
        assert!(
            (reported_attachments - attachments).abs() < f64::EPSILON,
            "case {case:?}: expected <maximumEbsAttachments> {attachments}, got \
             {reported_attachments}"
        );
        let reported_kind =
            required_instance_type_member(case, &body, &["ebsInfo", "attachmentLimitType"]);
        assert_eq!(
            reported_kind, limit_kind,
            "case {case:?}: expected <attachmentLimitType> {limit_kind:?}, got {reported_kind:?}"
        );

        let performance =
            required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            performance, row.network_performance,
            "case {case:?}: expected <networkPerformance> {:?}, got {performance:?}",
            row.network_performance
        );

        let (expected_interfaces, expected_addresses) = row.interfaces;
        for (member, expected) in [
            ("maximumNetworkInterfaces", expected_interfaces),
            ("ipv4AddressesPerInterface", expected_addresses),
            // An interface of a type that supports IPv6 takes as many of them as it takes
            // private IPv4 addresses.
            ("ipv6AddressesPerInterface", expected_addresses),
        ] {
            let reported = instance_type_member_number(case, &body, &["networkInfo", member]);
            assert!(
                (reported - expected).abs() < f64::EPSILON,
                "case {case:?}: expected <{member}> {expected}, got {reported}"
            );
        }

        let cards = reported_network_cards(case, &body);
        for card in &cards {
            let reported = card
                .get("additionalFlexibleNetworkInterfaces")
                .unwrap_or_else(|| {
                    panic!("case {case:?}: no <additionalFlexibleNetworkInterfaces>, got {cards:?}")
                });
            assert_eq!(
                reported,
                &format!("{}", row.additional_flexible_interfaces as i64),
                "case {case:?}: expected the published additional flexible interfaces {}, got \
                 {reported:?}",
                row.additional_flexible_interfaces
            );
        }

        let ghz =
            instance_type_member_number(case, &body, &["processorInfo", "sustainedClockSpeedInGhz"]);
        assert!(
            (ghz - row.sustained_ghz).abs() < f64::EPSILON,
            "case {case:?}: expected <sustainedClockSpeedInGhz> {}, got {ghz}",
            row.sustained_ghz
        );

        let timeout = instance_type_member_number(
            case,
            &body,
            &[
                "networkInfo",
                "connectionTrackingConfiguration",
                "defaultTcpEstablishedTimeout",
            ],
        );
        assert!(
            (timeout - row.tcp_established_timeout).abs() < f64::EPSILON,
            "case {case:?}: expected <defaultTcpEstablishedTimeout> {}, got {timeout}",
            row.tcp_established_timeout
        );
    }
}
