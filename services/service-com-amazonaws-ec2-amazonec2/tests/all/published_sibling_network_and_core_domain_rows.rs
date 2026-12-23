// SPDX-License-Identifier: CC0-1.0

//! The CPU-option ladder of two instance types that are the same WIDTH of the same host, which
//! no reading of either name tells apart.
//!
//! The rule under test: the core counts `DescribeInstanceTypes` publishes for a type
//! (`VCpuInfo$ValidCores`) are a fact of THAT type — of how its share of the host is laid out
//! over the host's memory domains — rather than of the vCPUs its name gives. So the widest
//! VIRTUALIZED size of the fourth generation AMD compute host, whose cores its hypervisor hands
//! out a whole domain at a time once the first domain is full, and the BARE METAL size of the
//! same host, which is the whole host with no hypervisor under it and takes any count of its
//! cores, publish DIFFERENT ladders at one and the same width — while a size whose cores all sit
//! in one domain publishes every count up to its own.
//!
//! The per-size table of published ladders is the `published_fourth_generation_amd_compute_rows`
//! suite's own and is not re-asserted here; what this suite pins is the CONTRAST, which no row
//! read on its own shows, and the invariants every published ladder holds to. The network
//! figures two families on one host publish, and the EBS and queue figures of a network
//! optimized family's rows, are
//! `published_sibling_network_and_network_optimized_rows`.
//!
//! Every call goes over the wire the service speaks, through the shared `super::ec2_query`
//! harness.

use super::ec2_query::{
    self, core_counts_in_domains_of, described_instance_type, instance_type_member_number,
    reported_instance_type_list,
};

/// The Region every call here is signed for: the catalog is the same in each.
const REGION: &str = "us-west-2";

/// The cores both types below run with: the whole host's own, one per vCPU (the family ships
/// with simultaneous multithreading disabled).
const WHOLE_HOST_CORES: i64 = 192;

/// The memory domains that host presents a guest, which the cores of a virtualized size are
/// spread over evenly.
const HOST_MEMORY_DOMAINS: i64 = 8;

/// The step the counts inside one domain go up in, for a width whose cores are handed out in
/// pairs: the even counts of a domain are published rather than every count of it.
const PAIRED_DOMAIN_CORE_STEP: i64 = 2;

/// And the smallest count such a width publishes: two pairs rather than one core.
const PAIRED_DOMAIN_SMALLEST_CORES: i64 = 4;

/// One row: a type, the cores it runs with, and the ladder it publishes.
struct Ladder {
    case: &'static str,
    instance_type: &'static str,
    cores: i64,
    /// The cores of ONE domain of its share, or `None` where every count up to its own is
    /// published.
    domain_cores: Option<i64>,
    /// The smallest count published, where the width is handed the cores of one domain in PAIRS
    /// from that floor rather than one at a time, and `None` where they are handed out singly.
    paired_from: Option<i64>,
}

/// Rule: the published ladder follows the type's own layout, so two types of ONE width answer
/// differently — and a size inside a single domain answers as every count up to its own.
#[tokio::test]
async fn one_width_two_published_core_ladders() {
    let (router, _engine) = ec2_query::emulator();
    let rows = [
        Ladder {
            case: "the widest virtualized size, whose cores are spread over the host's domains",
            instance_type: "c7a.48xlarge",
            cores: WHOLE_HOST_CORES,
            domain_cores: Some(WHOLE_HOST_CORES / HOST_MEMORY_DOMAINS),
            paired_from: Some(PAIRED_DOMAIN_SMALLEST_CORES),
        },
        Ladder {
            case: "the bare metal size of the same width, which IS the host",
            instance_type: "c7a.metal-48xl",
            cores: WHOLE_HOST_CORES,
            domain_cores: None,
            paired_from: None,
        },
        Ladder {
            case: "a size whose cores all sit in one domain",
            instance_type: "c7a.2xlarge",
            cores: 8,
            domain_cores: None,
            paired_from: None,
        },
    ];

    let mut published = Vec::new();
    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let reported: Vec<i64> = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"])
            .iter()
            .map(|count| {
                count
                    .parse()
                    .unwrap_or_else(|_| panic!("case {case:?}: a core count, got {count:?}"))
            })
            .collect();
        let expected = match (row.domain_cores, row.paired_from) {
            // A width handed the cores of one domain in pairs: the even counts of a domain from
            // its floor up, and then whole domains.
            (Some(domain), Some(floor)) => (floor..=row.cores)
                .filter(|count| {
                    (*count <= domain && count % PAIRED_DOMAIN_CORE_STEP == 0)
                        || count % domain == 0
                })
                .collect(),
            (Some(domain), None) => core_counts_in_domains_of(row.cores, domain),
            (None, _) => (1..=row.cores).collect(),
        };
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {} to publish the core counts {expected:?}, got {reported:?}",
            row.instance_type
        );

        // The invariants every published ladder holds to, whatever the type: it climbs, it
        // starts at the smallest count the type is offered and it stops at the cores it runs
        // with.
        assert!(
            reported.windows(2).all(|pair| pair[0] < pair[1]),
            "case {case:?}: expected the published counts of {} to climb, got {reported:?}",
            row.instance_type
        );
        let smallest = row.paired_from.unwrap_or(1);
        assert_eq!(
            (reported.first().copied(), reported.last().copied()),
            (Some(smallest), Some(row.cores)),
            "case {case:?}: expected the counts of {} to run from {smallest} cores to its {} own, \
             got {reported:?}",
            row.instance_type,
            row.cores
        );
        let cores = instance_type_member_number(case, &body, &["vCpuInfo", "defaultCores"]);
        assert!(
            (cores - row.cores as f64).abs() < f64::EPSILON,
            "case {case:?}: expected {} to report defaultCores {}, got {cores}",
            row.instance_type,
            row.cores
        );
        published.push((row.instance_type, reported));
    }

    // The contrast itself: two types of ONE width, two ladders — so the width is not what
    // produced either.
    let (left, right) = (&published[0], &published[1]);
    assert_ne!(
        left.1, right.1,
        "case \"one width, two ladders\": {} and {} are the same {WHOLE_HOST_CORES} cores of one \
         host and must publish different ladders, got {:?} for both",
        left.0, right.0, left.1
    );
}
