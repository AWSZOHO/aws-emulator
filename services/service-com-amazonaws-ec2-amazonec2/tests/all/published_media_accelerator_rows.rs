// SPDX-License-Identifier: CC0-1.0

//! What `DescribeInstanceTypes` reports about a type whose accelerators are MEDIA devices, and
//! about the processor frequency of a family whose sizes publish two different ones — driven
//! over the wire the service speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST
//! answered with XML; README.md / OPERATIONS.md "Wire protocol").
//!
//! THE RULE both tables span: every hardware member of an instance type is the figure AWS
//! PUBLISHES for that one type, read off the type's own catalog row — its accelerator
//! inventory, its EBS-optimized figures and volume limit, its network column, the host features
//! it is offered, its boot modes, its placement group strategies, the core counts it can be
//! configured with and its processor's sustained frequency. None of them is a function of the
//! family letter and the size multiplier in the name: two sizes of one ladder do not stand in
//! the ratio of their sizes, and two sizes of ONE family can publish different figures for one
//! member.
//!
//! Members read from the model (`smithy_query shape=InstanceTypeInfo`, `shape=NetworkInfo`,
//! `shape=MediaAcceleratorInfo`, `shape=MediaDeviceInfo`): `mediaAcceleratorInfo`
//! (`accelerators` of `count`, `name`, `manufacturer`, `memoryInfo.sizeInMiB`, beside
//! `totalMediaMemoryInMiB`), `ebsInfo.ebsOptimizedInfo`, `ebsInfo.maximumEbsAttachments`,
//! `networkInfo.networkPerformance`, `networkInfo.efaSupported` / `efaInfo`,
//! `networkInfo.encryptionInTransitSupported`, `nitroEnclavesSupport`, `nitroTpmSupport`,
//! `supportedBootModes`, `placementGroupInfo.supportedStrategies`, `vCpuInfo.validCores` and
//! `processorInfo.sustainedClockSpeedInGhz`.
//!
//! The rows of each table differ along what the rule generalises over: how many accelerators the
//! size holds (one, two, and a whole host's eight), whether its EBS allocation bursts above its
//! baseline or is dedicated, whether it is offered an Elastic Fabric Adapter, whether it carries
//! media accelerators at all (a type with no accelerator of any kind, and one whose accelerators
//! are GPUs rather than media devices — neither named by the report this suite's rule came
//! from), and — for the frequency — the SIZE within one family, plus the sibling family on the
//! same processor carrying no local devices.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{
    assert_published_ebs, described_instance_type, instance_type_member_number,
    reported_instance_type_list, reported_instance_type_member, required_instance_type_member,
};

/// The Region every call here is signed for: an instance type is a fact of the catalog, the same
/// in every Region.
const REGION: &str = "us-west-2";

/// The body `DescribeInstanceTypes` answers for exactly one instance type.
async fn described(case: &str, router: &MultiServiceRouter, instance_type: &str) -> String {
    described_instance_type(case, router, REGION, instance_type).await
}

/// The media accelerator a media accelerated type carries, as the published catalog names it and
/// publishes the memory of ONE of them, in MiB. Written out here, independently of the catalog
/// row that serves it.
const MEDIA_ACCELERATOR: (&str, &str, f64) = ("U30", "Xilinx", 24_576.0);

/// One row of the inventory table: a type and the accelerators it holds, `None` for a type that
/// carries no media accelerator at all.
struct InventoryRow {
    case: &'static str,
    instance_type: &'static str,
    /// How many media accelerators the type publishes (`MediaDeviceInfo$Count`).
    accelerators: Option<f64>,
}

/// The inventory rows: the whole media accelerated ladder, plus two types that publish no media
/// accelerator — one with no accelerator of any kind and one whose accelerators are GPUs, so the
/// member is absent rather than invented for either.
const INVENTORY_ROWS: &[InventoryRow] = &[
    InventoryRow {
        case: "the narrowest media accelerated size, holding one card",
        instance_type: "vt1.3xlarge",
        accelerators: Some(1.0),
    },
    InventoryRow {
        case: "the size holding a quarter of the host, and two cards",
        instance_type: "vt1.6xlarge",
        accelerators: Some(2.0),
    },
    InventoryRow {
        case: "the size that holds the whole host and all eight cards",
        instance_type: "vt1.24xlarge",
        accelerators: Some(8.0),
    },
    InventoryRow {
        case: "a general purpose type with no accelerator of any kind",
        instance_type: "m5.xlarge",
        accelerators: None,
    },
    InventoryRow {
        case: "an accelerated type whose accelerators are GPUs",
        instance_type: "p3dn.24xlarge",
        accelerators: None,
    },
];

/// Rule: a type's media accelerator inventory is the one its own published row carries — the
/// count, the device, its manufacturer and the memory of ONE device, with the total media memory
/// being that memory times the count — and a type that carries none reports no inventory at all.
#[tokio::test]
async fn a_media_accelerated_type_serves_the_inventory_of_its_own_row() {
    let (router, _engine) = super::ec2_query::emulator();
    let (name, manufacturer, memory_mib_each) = MEDIA_ACCELERATOR;

    for row in INVENTORY_ROWS {
        let case = row.case;
        let body = described(case, &router, row.instance_type).await;
        let Some(expected_count) = row.accelerators else {
            let reported = reported_instance_type_member(case, &body, &["mediaAcceleratorInfo"]);
            assert!(
                reported.is_none(),
                "case {case:?}: expected no mediaAcceleratorInfo for {instance_type}, got \
                 {reported:?}",
                instance_type = row.instance_type
            );
            continue;
        };
        let device = ["mediaAcceleratorInfo", "accelerators", "item"];
        let member = |member: &'static str| -> Vec<&'static str> {
            device.iter().copied().chain([member]).collect()
        };
        let count = instance_type_member_number(case, &body, &member("count"));
        assert_eq!(
            count, expected_count,
            "case {case:?}: expected {expected_count} media accelerators on {instance_type}, got \
             {count}",
            instance_type = row.instance_type
        );
        for (path, expected) in [
            (member("name"), name), //
            (member("manufacturer"), manufacturer),
        ] {
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {path:?} {expected:?} on {instance_type}, got \
                 {reported:?}",
                instance_type = row.instance_type
            );
        }
        let each = instance_type_member_number(
            case,
            &body,
            &member("memoryInfo").into_iter().chain(["sizeInMiB"]).collect::<Vec<_>>(),
        );
        assert_eq!(
            each, memory_mib_each,
            "case {case:?}: expected {memory_mib_each} MiB per accelerator on {instance_type}, \
             got {each}",
            instance_type = row.instance_type
        );
        // The devices of one instance are identical, so the total media memory is one device's
        // memory times the count rather than a figure of its own.
        let total =
            instance_type_member_number(case, &body, &["mediaAcceleratorInfo", "totalMediaMemoryInMiB"]);
        assert_eq!(
            total,
            each * count,
            "case {case:?}: expected totalMediaMemoryInMiB {} on {instance_type}, got {total}",
            each * count,
            instance_type = row.instance_type
        );
    }
}

/// One row of the hardware table: what the type's own published row serves beside its
/// accelerators.
struct HardwareRow {
    case: &'static str,
    instance_type: &'static str,
    /// The four published EBS figures: `(sustained Mbps, sustained IOPS, the Mbps it reaches,
    /// the IOPS it reaches)`.
    ebs: (f64, f64, f64, f64),
    /// `EbsInfo$MaximumEbsAttachments`.
    attachments: f64,
    /// The words of the published "Network performance" column
    /// (`NetworkInfo$NetworkPerformance`).
    performance: &'static str,
    /// The Elastic Fabric Adapters the size is offered, `None` where it is offered none and
    /// reports no `efaInfo` at all.
    efa_interfaces: Option<f64>,
    /// The core counts AWS publishes for the size (`VCpuInfo$ValidCores`), `None` for a size
    /// whose published list this suite does not pin.
    valid_cores: Option<&'static [i64]>,
}

/// The hardware rows: every size of the media accelerated ladder, which differ in all of the
/// above although their names differ only by a size multiplier.
///
/// The narrowest size publishes a baseline it bursts above where the two wider ones publish a
/// dedicated figure; the volume limit falls as the size holds MORE accelerators, each of whose
/// media devices takes an attachment of the same shared pool, while the size that holds the whole
/// host publishes that pool less its primary interface alone; the network column is the size's
/// own dedicated share; and only the size that holds the host's whole network share is offered an
/// Elastic Fabric Adapter.
///
/// `valid_cores` is pinned for the two sizes that share the host, whose published counts are the
/// multiples of one accelerator's six cores; the size that holds the whole host publishes a list
/// of its own that the recordings behind this suite do not disclose, so the invariants below
/// cover it instead of a literal list.
const HARDWARE_ROWS: &[HardwareRow] = &[
    HardwareRow {
        case: "an eighth of the host, bursting above its baseline",
        instance_type: "vt1.3xlarge",
        ebs: (2_375.0, 10_000.0, 4_750.0, 20_000.0),
        attachments: 25.0,
        performance: "3.12 Gigabit",
        efa_interfaces: None,
        valid_cores: Some(&[6]),
    },
    HardwareRow {
        case: "a quarter of the host, with a dedicated allocation",
        instance_type: "vt1.6xlarge",
        ebs: (4_750.0, 20_000.0, 4_750.0, 20_000.0),
        attachments: 23.0,
        performance: "6.25 Gigabit",
        efa_interfaces: None,
        valid_cores: Some(&[6, 12]),
    },
    HardwareRow {
        case: "the whole host, with its entire network share",
        instance_type: "vt1.24xlarge",
        ebs: (19_000.0, 80_000.0, 19_000.0, 80_000.0),
        attachments: 27.0,
        performance: "25 Gigabit",
        efa_interfaces: Some(1.0),
        valid_cores: None,
    },
];

/// The host features the whole media accelerated family publishes, none of which follows from its
/// generation number: its adapter encrypts the traffic between two instances, its hardware offers
/// neither Nitro Enclaves nor NitroTPM, its guest boots the legacy BIOS alone, and it is offered
/// two of the three placement group strategies.
const FAMILY_FEATURES: [(&str, &str); 3] = [
    ("networkInfo.encryptionInTransitSupported", "true"),
    ("nitroEnclavesSupport", "unsupported"),
    ("nitroTpmSupport", "unsupported"),
];

/// The boot modes that family publishes (`InstanceTypeInfo$SupportedBootModes`): the legacy BIOS
/// alone, where the x86 types of its hardware generation otherwise publish UEFI beside it.
const FAMILY_BOOT_MODES: [&str; 1] = ["legacy-bios"];

/// The placement group strategies that family publishes, in the order it reports them.
const FAMILY_PLACEMENT_STRATEGIES: [&str; 2] = ["partition", "spread"];

/// The cores ONE accelerator's share of the host carries, which the published core counts of a
/// size of this family are the multiples of.
const CORES_PER_ACCELERATOR: i64 = 6;

/// Rule: each size of the media accelerated ladder serves the EBS, volume-limit, network,
/// adapter, host-feature, boot-mode, placement-strategy and core-count facts published for THAT
/// size, not ones scaled from its size multiplier.
#[tokio::test]
async fn a_media_accelerated_type_serves_the_hardware_facts_of_its_own_row() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in HARDWARE_ROWS {
        let case = row.case;
        let instance_type = row.instance_type;
        let body = described(case, &router, instance_type).await;
        assert_published_ebs(case, &body, row.ebs);
        let attachments =
            instance_type_member_number(case, &body, &["ebsInfo", "maximumEbsAttachments"]);
        assert_eq!(
            attachments, row.attachments,
            "case {case:?}: expected maximumEbsAttachments {} on {instance_type}, got \
             {attachments}",
            row.attachments
        );
        let performance =
            required_instance_type_member(case, &body, &["networkInfo", "networkPerformance"]);
        assert_eq!(
            performance, row.performance,
            "case {case:?}: expected networkPerformance {:?} on {instance_type}, got \
             {performance:?}",
            row.performance
        );
        // "Indicates whether Elastic Fabric Adapter (EFA) is supported"
        // (`NetworkInfo$EfaSupported`), with the interfaces it may hold reported for the sizes
        // that are offered one and nothing at all for the sizes that are not.
        let supported =
            required_instance_type_member(case, &body, &["networkInfo", "efaSupported"]);
        assert_eq!(
            supported,
            row.efa_interfaces.is_some().to_string(),
            "case {case:?}: expected efaSupported {} on {instance_type}, got {supported:?}",
            row.efa_interfaces.is_some()
        );
        let efa_info = reported_instance_type_member(
            case,
            &body,
            &["networkInfo", "efaInfo", "maximumEfaInterfaces"],
        );
        let reported_interfaces = efa_info.as_deref().map(|interfaces| {
            interfaces
                .parse::<f64>()
                .unwrap_or_else(|_| panic!("case {case:?}: an interface count, got {interfaces:?}"))
        });
        assert_eq!(
            reported_interfaces, row.efa_interfaces,
            "case {case:?}: expected maximumEfaInterfaces {:?} on {instance_type}, got \
             {reported_interfaces:?}",
            row.efa_interfaces
        );
        for (member, expected) in FAMILY_FEATURES {
            let path: Vec<&str> = member.split('.').collect();
            let reported = required_instance_type_member(case, &body, &path);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {member} {expected:?} on {instance_type}, got \
                 {reported:?}"
            );
        }
        let boot_modes = reported_instance_type_list(case, &body, &["supportedBootModes"]);
        assert_eq!(
            boot_modes, FAMILY_BOOT_MODES,
            "case {case:?}: expected the boot modes {FAMILY_BOOT_MODES:?} on {instance_type}, got \
             {boot_modes:?}"
        );
        let strategies = reported_instance_type_list(
            case,
            &body,
            &["placementGroupInfo", "supportedStrategies"],
        );
        assert_eq!(
            strategies, FAMILY_PLACEMENT_STRATEGIES,
            "case {case:?}: expected the supported strategies {FAMILY_PLACEMENT_STRATEGIES:?} on \
             {instance_type}, got {strategies:?}"
        );
        // The core counts the size can be configured with: the multiples of one accelerator's
        // share, ending at the size's own default cores.
        let cores: Vec<i64> = reported_instance_type_list(case, &body, &["vCpuInfo", "validCores"])
            .iter()
            .map(|count| {
                count
                    .parse()
                    .unwrap_or_else(|_| panic!("case {case:?}: a core count, got {count:?}"))
            })
            .collect();
        if let Some(expected) = row.valid_cores {
            assert_eq!(
                cores, expected,
                "case {case:?}: expected validCores {expected:?} on {instance_type}, got {cores:?}"
            );
        }
        let default =
            instance_type_member_number(case, &body, &["vCpuInfo", "defaultCores"]) as i64;
        assert_eq!(
            cores.last().copied(),
            Some(default),
            "case {case:?}: the published counts of {instance_type} end at its {default} cores, \
             got {cores:?}"
        );
        assert!(
            cores
                .iter()
                .all(|count| count % CORES_PER_ACCELERATOR == 0),
            "case {case:?}: every published count of {instance_type} is a whole accelerator's \
             {CORES_PER_ACCELERATOR} cores, got {cores:?}"
        );
    }
}

/// The two frequencies, in GHz, the processor of the first generation AMD EPYC host publishes:
/// its all-core turbo and its base frequency. Which of the two a size carries is a fact of that
/// SIZE, so the rows below carry both within one family.
const EPYC_TURBO_GHZ: f64 = 2.5;
const EPYC_BASE_GHZ: f64 = 2.2;

/// The frequency rows: (the case, the type, the frequency AWS publishes for it).
///
/// Both families with local NVMe devices on that host at every width — the general purpose one
/// and the memory optimized one, which publish the turbo figure at two widths and the base figure
/// at every other — beside the two families on the SAME processor carrying no local devices,
/// which publish the turbo figure at every width. So the rule is read per TYPE rather than per
/// family or per processor.
const FREQUENCY_ROWS: &[(&str, &str, f64)] = &[
    ("the narrowest size with local devices", "m5ad.large", EPYC_BASE_GHZ),
    ("one step up", "m5ad.xlarge", EPYC_BASE_GHZ),
    ("two steps up", "m5ad.2xlarge", EPYC_BASE_GHZ),
    ("four steps up", "m5ad.4xlarge", EPYC_BASE_GHZ),
    ("the first width that publishes the turbo figure", "m5ad.8xlarge", EPYC_TURBO_GHZ),
    ("the width between the two that do", "m5ad.12xlarge", EPYC_BASE_GHZ),
    ("the second width that publishes it", "m5ad.16xlarge", EPYC_TURBO_GHZ),
    ("the size that holds the whole host", "m5ad.24xlarge", EPYC_BASE_GHZ),
    // The memory optimized family on the same host, with the same split.
    ("the memory optimized sibling at its narrowest", "r5ad.large", EPYC_BASE_GHZ),
    ("that sibling at a turbo width", "r5ad.8xlarge", EPYC_TURBO_GHZ),
    ("and at another of them", "r5ad.16xlarge", EPYC_TURBO_GHZ),
    ("and at the width between them", "r5ad.12xlarge", EPYC_BASE_GHZ),
    // The families on the same processor with NO local devices, which publish the turbo figure
    // whatever the width: the fact is the type's, not the host's.
    ("the family without local devices, narrow", "m5a.large", EPYC_TURBO_GHZ),
    ("the same family at a width its sibling bases", "m5a.12xlarge", EPYC_TURBO_GHZ),
    ("its memory optimized counterpart", "r5a.24xlarge", EPYC_TURBO_GHZ),
];

/// Rule: the sustained clock speed a type reports is the figure AWS publishes for THAT type —
/// two sizes of one family carry different ones where the published catalog does.
#[tokio::test]
async fn the_published_processor_frequency_is_a_fact_of_the_size_not_of_the_family() {
    let (router, _engine) = super::ec2_query::emulator();

    for (case, instance_type, expected) in FREQUENCY_ROWS {
        let body = described(case, &router, instance_type).await;
        let reported = instance_type_member_number(
            case,
            &body,
            &["processorInfo", "sustainedClockSpeedInGhz"],
        );
        assert!(
            (reported - expected).abs() < 0.0001,
            "case {case:?}: expected sustainedClockSpeedInGhz {expected} for {instance_type}, got \
             {reported}"
        );
    }
}
