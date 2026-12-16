// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` serves for the families carved out of the AWS Graviton2 host and
//! out of the 1st generation AMD EPYC one, driven over the wire the service speaks through the
//! shared `super::ec2_query` harness.
//!
//! The rule under test: A PER-TYPE SCALAR FACT IS THE ONE AWS PUBLISHES FOR THAT TYPE, NOT A
//! FUNCTION OF THE SIZE SUFFIX IN ITS NAME. The size ladder a name carries gives a type its
//! vCPUs, its cores and its memory; the four EBS-optimized figures, the network figure a card
//! carries and the ENA queues it gives one interface, the local devices and their geometry, the
//! processor's sustained frequency, the core counts a caller may configure, the usage classes the
//! type is offered in and every capability flag are facts published per instance type. So two
//! sizes of one family disagree wherever AWS publishes them differently, two families on one host
//! publish the same rung of that host's ladder, and a list AWS publishes per type is served whole
//! rather than enumerated from one.
//!
//! Each table spans what the rule generalises over — the family (general purpose, memory
//! optimized, with local NVMe devices and without, on two different hosts), the place of a size
//! on its ladder (one that bursts above what it sustains, one whose share is dedicated, the
//! widest virtualized size, the bare metal size of the same host), and the member — so no single
//! row is the specification.

use super::ec2_query::{
    self, assert_published_ebs, described_instance_type, instance_type_member_number,
    reported_instance_type_list, reported_instance_type_member, required_instance_type_member,
};

/// The Region the catalog is read for; every row below is published the same in each.
const REGION: &str = "us-west-2";

/// The member path of one member of the type's FIRST network card.
fn card(member: &str) -> Vec<String> {
    vec![
        "networkInfo".to_string(),
        "networkCards".to_string(),
        "item".to_string(),
        member.to_string(),
    ]
}

/// That path as the harness takes it.
fn path_of(path: &[String]) -> Vec<&str> {
    path.iter().map(String::as_str).collect()
}

/// Rule: the four EBS-optimized figures of a type are the rung of its host's published ladder
/// that type sits on, so a size's figures are neither its neighbour's scaled by the ratio of
/// their vCPUs nor its own family's alone.
///
/// The rows differ along the host (Graviton2 and the 1st generation AMD EPYC), along the family
/// on that host (general purpose and memory optimized, with and without local NVMe devices) and
/// along the place of the size on its ladder: a size that bursts above the baseline it sustains,
/// the first size whose share is dedicated, the widest virtualized size and the bare metal size
/// of the same host. The pairs across families are the point of the rule: one host, one rung.
#[tokio::test]
async fn ebs_optimized_figures_are_the_published_rung_of_the_types_host() {
    /// One row: the case, its instance type and the four figures AWS publishes for it
    /// (sustained Mbps, sustained IOPS, the Mbps it reaches, the IOPS it reaches).
    struct EbsRow {
        case: &'static str,
        instance_type: &'static str,
        ebs: (f64, f64, f64, f64),
    }

    let (router, _engine) = ec2_query::emulator();
    let rows: [EbsRow; 10] = [
        EbsRow {
            case: "the narrowest Graviton2 memory optimized size, which bursts above its baseline",
            instance_type: "r6g.medium",
            ebs: (315.0, 2_500.0, 4_750.0, 20_000.0),
        },
        EbsRow {
            case: "the size of that family whose figure carries a fraction of a megabyte",
            instance_type: "r6g.2xlarge",
            ebs: (2_375.0, 12_000.0, 4_750.0, 20_000.0),
        },
        EbsRow {
            case: "the first size of that family whose share is dedicated",
            instance_type: "r6g.4xlarge",
            ebs: (4_750.0, 20_000.0, 4_750.0, 20_000.0),
        },
        EbsRow {
            case: "its widest virtualized size, which holds the host's own figures",
            instance_type: "r6g.16xlarge",
            ebs: (19_000.0, 80_000.0, 19_000.0, 80_000.0),
        },
        EbsRow {
            case: "the general purpose family with local devices on that same host, same rung",
            instance_type: "m6gd.4xlarge",
            ebs: (4_750.0, 20_000.0, 4_750.0, 20_000.0),
        },
        EbsRow {
            case: "and its `12xlarge`, whose IOPS stops below the share its bandwidth would give",
            instance_type: "m6gd.12xlarge",
            ebs: (14_250.0, 50_000.0, 14_250.0, 50_000.0),
        },
        EbsRow {
            case: "the bare metal size of that host, which answers as the widest virtualized one",
            instance_type: "m6gd.metal",
            ebs: (19_000.0, 80_000.0, 19_000.0, 80_000.0),
        },
        EbsRow {
            case: "a 1st generation EPYC size with local devices that bursts above its baseline",
            instance_type: "m5ad.2xlarge",
            ebs: (1_580.0, 8_333.0, 2_880.0, 16_000.0),
        },
        EbsRow {
            case: "the size of that family whose dedicated figure is 847.5 MB/s",
            instance_type: "m5ad.12xlarge",
            ebs: (6_780.0, 30_000.0, 6_780.0, 30_000.0),
        },
        EbsRow {
            case: "the memory optimized family on that host, whose widest size stops lower",
            instance_type: "r5ad.24xlarge",
            ebs: (13_570.0, 60_000.0, 13_570.0, 60_000.0),
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        assert_published_ebs(case, &body, row.ebs);
    }
}

/// What one network card of a type carries, as its row publishes it.
struct CardNetwork {
    case: &'static str,
    instance_type: &'static str,
    /// `NetworkInfo$NetworkPerformance` — the whole instance's column.
    instance_performance: &'static str,
    baseline_gbps: f64,
    peak_gbps: f64,
    /// `NetworkCardInfo$DefaultEnaQueueCountPerInterface` — the queues one interface is given.
    queues: &'static str,
}

/// Rule: the Gigabit a card carries and the ENA queues it gives one interface are published per
/// instance type, so neither is the size's share of its host and neither follows the vCPUs.
///
/// The rows differ along the host, along the family on it, along the place of the size on its
/// ladder (a burst size, a dedicated share, the whole host) and along the member. The narrow
/// sizes are the point of the rule: a size of one or two vCPUs is given the full queue count its
/// adapter carries, and it sustains MORE than its share of the host's bandwidth.
#[tokio::test]
async fn card_bandwidth_and_queue_counts_are_published_per_type() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [CardNetwork; 9] = [
        CardNetwork {
            case: "the narrowest Graviton2 memory optimized size",
            instance_type: "r6g.medium",
            instance_performance: "Up to 10 Gigabit",
            baseline_gbps: 0.5,
            peak_gbps: 10.0,
            queues: "8",
        },
        CardNetwork {
            case: "the size of that family whose baseline is 1.25 Gigabit",
            instance_type: "r6g.xlarge",
            instance_performance: "Up to 10 Gigabit",
            baseline_gbps: 1.25,
            peak_gbps: 10.0,
            queues: "8",
        },
        CardNetwork {
            case: "the size of that family whose column names what it sustains",
            instance_type: "r6g.8xlarge",
            instance_performance: "12 Gigabit",
            baseline_gbps: 12.0,
            peak_gbps: 12.0,
            queues: "8",
        },
        CardNetwork {
            case: "its `12xlarge`, which sustains the 20 Gigabit published for it",
            instance_type: "r6g.12xlarge",
            instance_performance: "20 Gigabit",
            baseline_gbps: 20.0,
            peak_gbps: 20.0,
            queues: "8",
        },
        CardNetwork {
            case: "the general purpose family with local devices on the same host, same rung",
            instance_type: "m6gd.4xlarge",
            instance_performance: "Up to 10 Gigabit",
            baseline_gbps: 5.0,
            peak_gbps: 10.0,
            queues: "8",
        },
        CardNetwork {
            case: "its `8xlarge`, whose share of that host is dedicated",
            instance_type: "m6gd.8xlarge",
            instance_performance: "12 Gigabit",
            baseline_gbps: 12.0,
            peak_gbps: 12.0,
            queues: "8",
        },
        CardNetwork {
            case: "the narrowest 1st generation EPYC size with local devices",
            instance_type: "m5ad.large",
            instance_performance: "Up to 10 Gigabit",
            baseline_gbps: 0.75,
            peak_gbps: 10.0,
            queues: "8",
        },
        CardNetwork {
            case: "the size of that family that sustains the 10 Gigabit it reaches",
            instance_type: "m5ad.12xlarge",
            instance_performance: "10 Gigabit",
            baseline_gbps: 10.0,
            peak_gbps: 10.0,
            queues: "8",
        },
        CardNetwork {
            case: "the memory optimized family on that host, at the same width",
            instance_type: "r5ad.2xlarge",
            instance_performance: "Up to 10 Gigabit",
            baseline_gbps: 2.5,
            peak_gbps: 10.0,
            queues: "8",
        },
    ];

    for row in rows {
        let case = row.case;
        let body = described_instance_type(case, &router, REGION, row.instance_type).await;
        let instance =
            required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            instance, row.instance_performance,
            "case {case:?}: expected {} to publish networkPerformance {:?}, got {instance:?}",
            row.instance_type, row.instance_performance
        );
        for (member, expected) in [
            ("baselineBandwidthInGbps", row.baseline_gbps),
            ("peakBandwidthInGbps", row.peak_gbps),
        ] {
            let path = card(member);
            let actual = instance_type_member_number(case, &body, &path_of(&path));
            assert!(
                (actual - expected).abs() < 0.0005,
                "case {case:?}: expected the card of {} to report {member} {expected}, got \
                 {actual}",
                row.instance_type
            );
        }
        let path = card("defaultEnaQueueCountPerInterface");
        let queues = reported_instance_type_member(case, &body, &path_of(&path));
        assert_eq!(
            queues.as_deref(),
            Some(row.queues),
            "case {case:?}: expected the card of {} to give one interface {} queues, got \
             {queues:?}",
            row.instance_type,
            row.queues
        );
    }
}

/// Rule: the core counts a type can be configured with (`VCpuInfo$ValidCores`) are the ones
/// published for it — the counts its hardware enables, in the step they are taken in and from the
/// smallest configuration it is offered — not every count from one up to its cores.
///
/// The rows differ along the step (the single cores of a Graviton2 size, the pairs an EPYC size
/// is taken in), along the smallest count the list starts at (its step, and the quarter of its
/// cores a wider size starts from), and along the shape of the list itself: the multiples of one
/// compute complex at the 48-vCPU width, and the published list of the size that holds the whole
/// host, which no single step describes.
#[tokio::test]
async fn valid_cores_are_the_counts_published_for_the_type() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, Vec<&str>); 8] = [
        (
            "a Graviton2 size, whose cores are taken one at a time",
            "r6g.4xlarge",
            vec!["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15",
                 "16"],
        ),
        (
            "a narrow EPYC size, whose cores are taken two at a time",
            "r5a.4xlarge",
            vec!["2", "4", "6", "8"],
        ),
        (
            "the 32-vCPU size of that family, whose list starts at a quarter of its cores",
            "r5a.8xlarge",
            vec!["4", "6", "8", "10", "12", "14", "16"],
        ),
        (
            "its 48-vCPU size, which publishes the multiples of one compute complex alone",
            "r5a.12xlarge",
            vec!["6", "12", "18", "24"],
        ),
        (
            "its 64-vCPU size, whose list starts at eight",
            "r5a.16xlarge",
            vec!["8", "10", "12", "14", "16", "18", "20", "22", "24", "26", "28", "30", "32"],
        ),
        (
            "the size of that host that holds every core of it",
            "r5ad.24xlarge",
            vec!["12", "18", "24", "36", "48"],
        ),
        (
            "the general purpose family on the same host, at the same width",
            "m5ad.24xlarge",
            vec!["12", "18", "24", "36", "48"],
        ),
        (
            "an accelerated Intel size of the same width, taken two at a time from a quarter",
            "p3dn.24xlarge",
            vec!["4", "6", "8", "10", "12", "14", "16", "18", "20", "22", "24", "26", "28", "30",
                 "32", "34", "36", "38", "40", "42", "44", "46", "48"],
        ),
    ];

    for (case, instance_type, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let cores = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"]);
        assert_eq!(
            cores, expected,
            "case {case:?}: expected {instance_type} to publish validCores {expected:?}, got \
             {cores:?}"
        );
    }
}

/// Rule: the usage classes a type is offered in are its OWN published list, so the
/// `capacity-block` class is reported for the accelerated types a block can reserve and for no
/// other type — never for every value the modelled enum carries.
///
/// The rows differ along the family letter (an accelerated GPU one, a Trainium one, an ordinary
/// general purpose one and an EC2 Mac), along the accelerated generation (one before blocks were
/// offered and two after) and along the size (the one that holds a whole accelerated host, and a
/// narrower one that shares it).
#[tokio::test]
async fn supported_usage_classes_are_the_types_own_published_list() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, Vec<&str>); 8] = [
        (
            "an accelerated size from a generation before a block could reserve one",
            "p3dn.24xlarge",
            vec!["on-demand", "spot"],
        ),
        (
            "the first accelerated generation a block reserves, at its whole-host size",
            "p4d.24xlarge",
            vec!["capacity-block", "on-demand", "spot"],
        ),
        (
            "a later accelerated generation, at that same width",
            "p5.48xlarge",
            vec!["capacity-block", "on-demand", "spot"],
        ),
        (
            "the narrower size of that generation, which shares a host rather than holding one",
            "p5.4xlarge",
            vec!["on-demand", "spot"],
        ),
        (
            "the Trainium size that holds a whole accelerated host",
            "trn1.32xlarge",
            vec!["capacity-block", "on-demand", "spot"],
        ),
        (
            "the narrow size of that family",
            "trn1.2xlarge",
            vec!["on-demand", "spot"],
        ),
        (
            "an ordinary general purpose size, whose letter is neither",
            "m6gd.large",
            vec!["on-demand", "spot"],
        ),
        (
            "an EC2 Mac, which runs on a Dedicated Host alone",
            "mac1.metal",
            vec!["on-demand"],
        ),
    ];

    for (case, instance_type, expected) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        let classes = reported_instance_type_list(case, &body, &["supportedUsageClasses"]);
        assert_eq!(
            classes, expected,
            "case {case:?}: expected {instance_type} to publish supportedUsageClasses \
             {expected:?}, got {classes:?}"
        );
    }
}

/// Rule: a capability flag, an attachment limit, a local store's geometry and a processor's
/// sustained frequency are the type's own published answers, so two sizes of one family disagree
/// where AWS publishes them differently and two families on one host do not answer alike.
///
/// The rows differ along the member, along the family on each host and along the size: the
/// virtualized sizes against the bare metal size of the same host, the family with local devices
/// against the one without, and the two widths of one family whose published frequency differs.
#[tokio::test]
async fn capability_limit_and_frequency_answers_are_the_types_own() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, Vec<&str>, &str); 20] = [
        // A reboot migration moves a running instance to another host, which cannot carry the
        // data of a local NVMe device over: the Graviton2 family without such devices is migrated
        // at every virtualized size and at its bare metal one, and the family with them at none.
        ("r6g.4xlarge", vec!["rebootMigrationSupport"], "supported"),
        ("r6g.metal", vec!["rebootMigrationSupport"], "supported"),
        (
            "m6gd.4xlarge",
            vec!["rebootMigrationSupport"],
            "unsupported",
        ),
        ("m6gd.metal", vec!["rebootMigrationSupport"], "unsupported"),
        (
            "m5ad.12xlarge",
            vec!["rebootMigrationSupport"],
            "unsupported",
        ),
        ("r5a.12xlarge", vec!["rebootMigrationSupport"], "supported"),
        // ENA Express is not offered on this hardware generation at all.
        ("r6g.xlarge", vec!["networkInfo", "enaSrdSupported"], "false"),
        (
            "m6gd.12xlarge",
            vec!["networkInfo", "enaSrdSupported"],
            "false",
        ),
        // An enclave is carved out from two vCPUs up on this architecture.
        ("r6g.large", vec!["nitroEnclavesSupport"], "supported"),
        ("m6gd.large", vec!["nitroEnclavesSupport"], "supported"),
        // The bare metal size of each Graviton2 host holds the published 31 EBS volumes, is
        // offered CloudWatch action based recovery on the family without local devices, and
        // copies the packets of a session under its guest.
        ("r6g.metal", vec!["ebsInfo", "maximumEbsAttachments"], "31"),
        ("m6gd.metal", vec!["ebsInfo", "maximumEbsAttachments"], "31"),
        ("r6g.metal", vec!["autoRecoverySupported"], "true"),
        (
            "r6g.metal",
            vec!["networkInfo", "trafficMirroringSupport"],
            "supported",
        ),
        // The EPYC families are not offered on a Dedicated Host, and the local devices of the
        // one that carries them come out of the attachment pool its volumes do.
        ("m5ad.12xlarge", vec!["dedicatedHostsSupported"], "false"),
        (
            "m5ad.12xlarge",
            vec!["ebsInfo", "maximumEbsAttachments"],
            "25",
        ),
        // The local store is published per type as a count and a size of its own.
        (
            "m5ad.12xlarge",
            vec!["instanceStorageInfo", "disks", "item", "count"],
            "2",
        ),
        (
            "m5ad.12xlarge",
            vec!["instanceStorageInfo", "disks", "item", "sizeInGB"],
            "900",
        ),
        // Two widths of one family whose published sustained frequency differs.
        (
            "r5ad.8xlarge",
            vec!["processorInfo", "sustainedClockSpeedInGhz"],
            "2.5",
        ),
        (
            "r5ad.12xlarge",
            vec!["processorInfo", "sustainedClockSpeedInGhz"],
            "2.2",
        ),
    ];

    for (instance_type, path, expected) in rows {
        let case = format!("{instance_type} {}", path.join("/"));
        let body = described_instance_type(&case, &router, REGION, instance_type).await;
        let members: Vec<&str> = path.clone();
        let got = required_instance_type_member(&case, &body, &members);
        assert_eq!(
            got,
            expected,
            "case {case:?}: expected {} {expected:?}, got {got:?}",
            path.join("/")
        );
    }
}

/// Rule: the local devices of a type are published per type — how many and how big — so a size
/// with two devices reports two rather than one of their combined size, and a geometry is not a
/// ratio of the size multiplier.
///
/// The rows walk one host's ladder from the narrowest size to its bare metal one, where the
/// device count steps from one to two and the size of a device goes DOWN as the instance grows.
#[tokio::test]
async fn local_device_geometry_is_published_per_type() {
    let (router, _engine) = ec2_query::emulator();
    let rows: [(&str, &str, &str, &str); 6] = [
        ("the narrowest size of the Graviton2 family with local devices", "m6gd.medium", "1", "59"),
        ("the size of that family four times its width", "m6gd.2xlarge", "1", "474"),
        ("the widest size with a single device", "m6gd.8xlarge", "1", "1900"),
        ("the next size up, which carries two smaller devices", "m6gd.12xlarge", "2", "1425"),
        ("the bare metal size, which holds the host's own two", "m6gd.metal", "2", "1900"),
        ("a 1st generation EPYC size, whose four devices are the host's", "m5ad.24xlarge", "4", "900"),
    ];

    for (case, instance_type, count, size_gb) in rows {
        let body = described_instance_type(case, &router, REGION, instance_type).await;
        for (member, expected) in [("count", count), ("sizeInGB", size_gb)] {
            let got = required_instance_type_member(
                case,
                &body,
                &["instanceStorageInfo", "disks", "item", member],
            );
            assert_eq!(
                got, expected,
                "case {case:?}: expected the local devices of {instance_type} to report {member} \
                 {expected:?}, got {got:?}"
            );
        }
    }
}

/// Reading a type twice reports it identically: an instance type is a published fact of the
/// catalog, so neither call changes what the other sees.
#[tokio::test]
async fn describing_a_type_twice_reports_the_same_facts() {
    let (router, _engine) = ec2_query::emulator();
    let case = "the same type read twice";
    for instance_type in ["r6g.12xlarge", "m6gd.metal", "m5ad.24xlarge"] {
        let first = described_instance_type(case, &router, REGION, instance_type).await;
        let second = described_instance_type(case, &router, REGION, instance_type).await;
        for member in ["baselineBandwidthInGbps", "peakBandwidthInGbps",
                       "defaultEnaQueueCountPerInterface"] {
            let path = card(member);
            let before = reported_instance_type_member(case, &first, &path_of(&path));
            let after = reported_instance_type_member(case, &second, &path_of(&path));
            assert_eq!(
                before, after,
                "case {case:?}: {instance_type} reported {member} {before:?} and then {after:?}"
            );
        }
        for path in [
            vec!["vCpuInfo", "validCores"],
            vec!["supportedUsageClasses"],
        ] {
            let members: Vec<&str> = path.clone();
            let before = reported_instance_type_list(case, &first, &members);
            let after = reported_instance_type_list(case, &second, &members);
            assert_eq!(
                before,
                after,
                "case {case:?}: {instance_type} reported {} {before:?} and then {after:?}",
                path.join("/")
            );
        }
    }
}
