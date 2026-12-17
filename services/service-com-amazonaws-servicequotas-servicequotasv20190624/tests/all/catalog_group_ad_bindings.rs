// SPDX-License-Identifier: CC0-1.0

//! The default-quota rows ten service codes publish under the codes a recorded listing of
//! each states a quota, a member or a sentence for.
//!
//! THE RULE: a default-quota row published under a `QuotaCode` carries the `QuotaName`,
//! `Value`, `Unit`, `Adjustable`, `GlobalQuota`, `Period`, `UsageMetric` and `Description`
//! of the quota the catalog publishes UNDER THAT CODE, never a neighbouring row's — and the
//! sentence reaches the client with every clause it is published with, because the code is
//! the only stable identity a client resolves a limit by. A plane left with no code of its
//! own is published under NO row, because minting a code would assert an identity AWS never
//! assigned.
//!
//! The table below pins, field for field, the rows whose binding, limit, unit, window,
//! series or sentence a source available here states. It spans what the rule generalises
//! over rather than repeating one response: ten service codes; counted planes beside
//! per-API rates, aggregated capacities, a file size, a wait in seconds and reserved
//! capacity units; `Unit` `None` beside bytes, megabytes and seconds; adjustable rows beside
//! fixed ones; limits from 1 to 52,673,613,135,872; rows published over no window, over one
//! second, over five minutes and over an hour; no usage series beside an `AWS/Usage`
//! `CallCount` and a `ResourceCount`; and sentences in each voice these services publish —
//! none at all, a phrase closed without a full stop, a counted-plane phrase with one, a
//! sentence that states a rule past its first full stop, and a sentence that states a quota
//! is SHARED between two operations.
//!
//! The tests after the table assert the rule past those rows: that a plane a sourced
//! binding displaced answers one code or none, and that no two rows of one service share a
//! name or a sentence.
//!
//! SOURCE for every expectation: AWS's published Service Quotas data for that service code,
//! and the recorded `ListAWSDefaultServiceQuotas` response of the code for which
//! `QuotaCode` publishes which quota and for the text, window, series, unit, limit and
//! adjustability it states. A member no source available here states is pinned nowhere.
//!
//! The harness (`client`, `emulator`, `default_quotas_by_code`, `published_row`,
//! `served_facts`) is the one `quota_workflow.rs` owns.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::quota_workflow::{
    call_count, client, codes_publishing, default_quotas_by_code, emulator, pinned_sentence,
    published_row, resource_count, served_facts, Client, PublishedRow,
};

/// The service codes this suite walks.
const SERVICE_CODES: &[&str] = &[
    "ebs",
    "ecr",
    "elasticfilesystem",
    "elasticloadbalancing",
    "fms",
    "fsx",
    "gamelift",
    "kms",
    "quicksight",
    "rds",
];

/// The `AWS/Usage` display name the EBS DIRECT APIs publish their call counts under, which
/// is a service of its own rather than the EBS control plane's.
const EBS_DIRECT_USAGE_SERVICE: &str = "EBSDirect";

/// The `AWS/Usage` display name Elastic Load Balancing publishes its resource counts under.
const ELB_USAGE_SERVICE: &str = "Elastic Load Balancing";

/// The `AWS/Usage` display name Amazon RDS publishes its resource counts under.
const RDS_USAGE_SERVICE: &str = "RDS";

/// The `AWS/Usage` display name AWS KMS publishes its call counts under.
const KMS_USAGE_SERVICE: &str = "KMS";

/// The rows this suite pins, one block per service code.
const ROWS: &[PublishedRow] = &[
    // ebs — the COLD HDD (sc1) capacity plane and the MAGNETIC (standard)
    // storage-modification plane, each re-keyed onto its own code; the account's
    // `StartSnapshot` plane, which is one of the EBS DIRECT APIs and so carries that class's
    // scoped name and the direct APIs' own `AWS/Usage` display name; the account's
    // block-write rate at its published limit; and the archived snapshots of one volume,
    // with the sentence published under its code. The st1 capacity plane the first binding
    // displaced is published under `L-82ACEF56`, the code the recording states for it, so
    // `L-8656991D` — a code whose own quota no source names — carries the
    // `EnableFastSnapshotRestores` rate that binding displaced in turn.
    published_row(
        "ebs",
        "L-17AF77E8",
        "Storage for Cold HDD (sc1) volumes, in TiB",
        50.0,
    )
    .describe(
        "The maximum aggregated amount of storage, in TiB, that can be provisioned across \
         Cold HDD (sc1) volumes in this Region.",
    ),
    published_row(
        "ebs",
        "L-8656991D",
        "Rate of EnableFastSnapshotRestores requests",
        10.0,
    )
    .fixed()
    .period(1, "SECOND")
    .metered(call_count("EBS", "EnableFastSnapshotRestores"))
    .describe(
        "The maximum number of EnableFastSnapshotRestores requests you can make per second \
         in this account in the current Region.",
    ),
    published_row("ebs", "L-AFEBDF7A", "StartSnapshot requests per account", 10.0)
        .fixed()
        .period(1, "SECOND")
        .metered(call_count(EBS_DIRECT_USAGE_SERVICE, "StartSnapshot"))
        .describe("The maximum number of StartSnapshot requests allowed per account."),
    published_row(
        "ebs",
        "L-B9F7C487",
        "Storage modifications for Magnetic (standard) volumes, in TiB",
        500.0,
    )
    .describe(
        "The maximum aggregated amount of storage, in TiB, that can be requested in volume \
         modifications across Magnetic (standard) volumes in this Region.",
    ),
    published_row(
        "ebs",
        "L-AFAE1BE8",
        "PutSnapshotBlock requests per account",
        5000.0,
    )
    .period(1, "SECOND")
    .describe("The maximum number of PutSnapshotBlock requests allowed per account."),
    published_row("ebs", "L-E20676C1", "Archived snapshots per volume", 25.0)
        .describe("The maximum number of archived snapshots per volume."),
    // ecr — the TAG plane of one image and the image-LAYER size plane, each re-keyed off a
    // per-API rate; the RULE plane of a replication configuration, which is a different
    // quota from the destinations those rules replicate to; and the two push-path sentences
    // that reach the client with every clause they are published with — the one that names
    // that each layer is uploaded IN PARTS, and the one that states WHEN the layer-part size
    // quota applies.
    published_row("ecr", "L-9C9D5A08", "Tags per image", 1000.0)
        .fixed()
        .describe("The maximum number of tags per image."),
    published_row("ecr", "L-A71EAF5A", "Maximum layer size", 52_000.0)
        .fixed()
        .describe("The maximum size (MiB) of a layer."),
    published_row("ecr", "L-9B60BFFB", "Rules per replication configuration", 25.0)
        .fixed()
        .describe("The maximum number of rules in a replication configuration."),
    published_row("ecr", "L-A1670B10", "Rate of UploadLayerPart requests", 500.0)
        .period(1, "SECOND")
        .metered(call_count("ECR", "UploadLayerPart"))
        .describe(
            "The maximum number of UploadLayerPart requests that you can make per second in \
             the current Region. When an image is pushed, each new image layer is uploaded in \
             parts and the UploadLayerPart API is called once per each new image layer part.",
        ),
    published_row("ecr", "L-343F3D94", "Maximum layer part size", 10.0)
        .fixed()
        .describe(
            "The maximum size (MiB) of a layer part. This is only applicable if you are using \
             Amazon ECR API actions directly to initiate multipart uploads for image push \
             operations.",
        ),
    // elasticfilesystem — the OPEN FILES one NFS client may have at the same time, counted
    // in `None`, and the SIZE a single file may reach, measured in BYTES: read together,
    // `Unit` and `Value` are what state the magnitude of the limit. Beside them the WAIT
    // between two throughput-mode changes, in seconds, and the file-system operation rate,
    // whose sentence states past its first full stop what each kind of operation costs.
    published_row(
        "elasticfilesystem",
        "L-48B15094",
        "Open files per NFS client",
        65_536.0,
    )
    .fixed()
    .describe(
        "The maximum number of files that can be open at the same time for each NFS client",
    ),
    published_row("elasticfilesystem", "L-7FEABCD7", "File size", 52_673_613_135_872.0)
        .unit("Bytes")
        .fixed()
        .describe("The maximum size of a single file on an EFS file system"),
    published_row(
        "elasticfilesystem",
        "L-D6548EE7",
        "Minimum wait time between Throughput mode changes",
        86_400.0,
    )
    .unit("Seconds")
    .fixed()
    .describe(
        "The minimum amount of time that you have to wait after changing the Throughput mode \
         before you can change it again",
    ),
    published_row(
        "elasticfilesystem",
        "L-336A920F",
        "Rate of file system operations",
        250_000.0,
    )
    .fixed()
    .describe(
        "The maximum number of file system operations per second, for all connected clients, \
         on an EFS file system that is configured in General Purpose mode. Data or metadata \
         read operations consume one file operation, and data or metadata write operations \
         consume five file operations.",
    ),
    // elasticloadbalancing — the per-Region APPLICATION Load Balancer plane and the
    // per-Region TARGET plane of one target group, each metered by the series CloudWatch
    // publishes ITS OWN plane's count under; the reserved capacity of one GATEWAY Load
    // Balancer per availability zone, which publishes no series at all; and the
    // CA-certificate subject size of a trust store, at its published limit.
    published_row(
        "elasticloadbalancing",
        "L-53DA6B97",
        "Application Load Balancers per Region",
        50.0,
    )
    .period(5, "MINUTE")
    .metered(resource_count(
        ELB_USAGE_SERVICE,
        "ApplicationLoadBalancersPerRegion",
    ))
    .describe("The maximum number of Application Load Balancers per Region"),
    published_row(
        "elasticloadbalancing",
        "L-A0D0B863",
        "Targets per Target Group per Region",
        1000.0,
    )
    .metered(resource_count(ELB_USAGE_SERVICE, "TargetsPerTargetGroupPerRegion"))
    .describe("The maximum number of targets per target group per Region"),
    published_row(
        "elasticloadbalancing",
        "L-9E6F9012",
        "Reserved Gateway Load Balancer Capacity Units (LCU) per Gateway Load Balancer, per \
         availability zone",
        45_000.0,
    )
    .describe(
        "The maximum number of Reserved Gateway Load Balancer Capacity Units (LCUs) per \
         Gateway Load Balancer, per availability zone",
    ),
    published_row(
        "elasticloadbalancing",
        "L-F31E307C",
        "CA certificates subject size per trust store",
        10_000.0,
    )
    .describe("The maximum number of CA certificates subject size per trust store"),
    // fms — the STATELESS rule group capacity of a Network Firewall policy, a capacity
    // ceiling where this catalog had served a per-second API rate, and the stateless rule
    // GROUPS beside it; and the two admin-account and policy-scope planes whose sentence the
    // recording states.
    published_row(
        "fms",
        "L-7F63BF51",
        "Stateless rule group capacity per Network Firewall policy",
        30_000.0,
    )
    .fixed()
    .describe(
        "The maximum number of rules that can be included in a stateless  rule group within \
         a Firewall Manager Network Firewall policy.",
    ),
    published_row(
        "fms",
        "L-941CF907",
        "Stateless rule groups per Network Firewall policy",
        20.0,
    )
    .fixed()
    .describe(
        "The maximum number of stateless rule groups that you can use in a Firewall Manager \
         Network Firewall policy.",
    ),
    published_row("fms", "L-450C679C", "Accounts per Firewall Manager admin", 10_000.0).describe(
        "The maximum number of accounts that you can be managed by Firewall Manager under a \
         single FMS admin.",
    ),
    published_row(
        "fms",
        "L-98694ACE",
        "Explicitly included or excluded accounts per policy per Region",
        200.0,
    )
    .describe(
        "The maximum number of accounts per Region that you can explicitly include in scope \
         or explicitly exclude from scope for a Firewall Manager policy.",
    ),
    // fsx — the per-FAMILY planes: the Windows backups where this catalog had served a
    // `DescribeFileSystems` rate, the OpenZFS file-system count, the HDD capacity of one
    // Lustre persistent file system at its published figure, and the four planes whose
    // sentence the recording states.
    published_row("fsx", "L-E94C1C19", "Windows backups", 500.0).describe(
        "The maximum number of user-initiated backups for all Amazon FSx for Windows File \
         Server file systems that you can have in this account.",
    ),
    published_row("fsx", "L-59D0763F", "OpenZFS file systems", 100.0).describe(
        "The maximum number of Amazon FSx for OpenZFS file systems that you can create in \
         this account.",
    ),
    published_row(
        "fsx",
        "L-736F3D6F",
        "Lustre Persistent HDD storage capacity (per file system)",
        102_000.0,
    )
    .describe(
        "The maximum amount of HDD storage capacity (in GiB) that you can configure for an \
         Amazon FSx for Lustre persistent file system.",
    ),
    published_row("fsx", "L-DD0F7417", "OpenZFS backups", 10_000.0).describe(
        "The maximum number of user-initiated backups for all Amazon FSx for OpenZFS file \
         systems that you can have in this account.",
    ),
    published_row("fsx", "L-84EAF187", "Windows HDD storage capacity", 524_288.0).describe(
        "The maximum amount of HDD storage capacity (in GiB) allowed for all Amazon FSx for \
         Windows File Server file systems in this account.",
    ),
    published_row("fsx", "L-C5F860DD", "ONTAP throughput capacity", 10_240.0).describe(
        "The total amount of throughput capacity (in MBps) allowed for all Amazon FSx for \
         NetApp ONTAP file systems in this account.",
    ),
    published_row("fsx", "L-57578687", "ONTAP SSD IOPS", 2_000_000.0).describe(
        "The total amount of SSD IOPS allowed for all Amazon FSx for NetApp ONTAP file \
         systems in this account.",
    ),
    // gamelift — the ANYWHERE fleets of a Region, a different ceiling from the per-fleet
    // location plane this code had carried, beside the managed EC2 fleets of the same
    // Region, the attributes of one matchmaking player and the policy period of a fleet
    // configuration, each with the sentence the recording states.
    published_row("gamelift", "L-593688D9", "Anywhere fleets per region", 30.0)
        .describe("The maximum number of Anywhere fleets allowed (in any status) per region."),
    published_row("gamelift", "L-FDDD1260", "Managed EC2 fleets per region", 20.0)
        .describe("The maximum number of managed EC2 fleets allowed (in any status) per region."),
    published_row(
        "gamelift",
        "L-CCBBB4DA",
        "Player attributes per matchmaking player",
        10.0,
    )
    .fixed()
    .describe("The maximum number of player attributes for each player in a matchmaking ticket."),
    published_row(
        "gamelift",
        "L-9F9DE0B2",
        "Maximum PolicyPeriodInMinutes per fleet configuration",
        60.0,
    )
    .describe(
        "The maximum period (in minutes) allowed in a fleet's resource policy configuration.",
    ),
    // kms — the data-key-pair rate SHARED by `GenerateDataKeyPair` and
    // `GenerateDataKeyPairWithoutPlaintext` for one key spec: its sentence states that the
    // quota is shared and so applies to requests of this TYPE, and its usage series joins
    // the key spec to the operation with a HYPHEN rather than parenthesising it the way the
    // quota's own name does. Beside it one of the per-operation rates, whose three
    // identifying members are all the operation's own name.
    published_row(
        "kms",
        "L-AE57B391",
        "GenerateDataKeyPair (RSA_3072) request rate",
        4.0,
    )
    .period(1, "SECOND")
    .metered(call_count(KMS_USAGE_SERVICE, "GenerateDataKeyPair-RSA_3072"))
    .describe(
        "Maximum requests per second to generate RSA_3072 data key pairs. This shared quota \
         applies to GenerateDataKeyPair and GenerateDataKeyPairWithoutPlaintext requests for \
         RSA_3072 data key pairs. When you reach this quota, KMS rejects this type of request \
         for the remainder of the interval.",
    ),
    published_row("kms", "L-161E93A6", "ListRetirableGrants request rate", 100.0)
        .period(1, "SECOND")
        .metered(call_count(KMS_USAGE_SERVICE, "ListRetirableGrants"))
        .describe(
            "Maximum ListRetirableGrants requests per second. When you reach this quota, KMS \
             rejects requests for this operation for the remainder of the interval.",
        ),
    // quicksight — the SIZE one artifact stored in a personal space may reach, measured in
    // megabytes, and the three sentences that reach the client as the service words them:
    // the per-file attachment ceiling and the per-artifact one both say SINGLE, which is
    // what makes them per-file rather than aggregate.
    published_row("quicksight", "L-C656FCEB", "Maximum artifact file size", 500.0)
        .unit("Megabytes")
        .fixed()
        .describe(
            "The maximum size in megabytes (MBs) of a single artifact stored in personal space.",
        ),
    published_row("quicksight", "L-1BEE4AC3", "Maximum file attachment size", 50.0)
        .unit("Megabytes")
        .fixed()
        .describe("The maximum size in megabytes (MBs) of a single file attachment."),
    published_row(
        "quicksight",
        "L-FDFAC9CF",
        "Maximum custom agent instruction length",
        50_000.0,
    )
    .fixed()
    .describe("The maximum number of characters allowed in a custom agent instruction."),
    published_row(
        "quicksight",
        "L-197D9B71",
        "Pinned and in-folder conversation history retention in days",
        750.0,
    )
    .fixed()
    .describe(
        "The number of days conversation history that is both pinned and in a folder is \
         retained before deletion.",
    ),
    // rds — three account-level RESOURCE planes, each metered by its own `ResourceCount`
    // series over the ONE-HOUR window this service publishes its resource counts over, and
    // one of them published as a hard limit.
    published_row("rds", "L-272F1212", "Manual DB instance snapshots", 100.0)
        .period(1, "HOUR")
        .metered(resource_count(RDS_USAGE_SERVICE, "ManualSnapshots"))
        .describe("The maximum number of manual DB instance snapshots"),
    published_row("rds", "L-9FA33840", "Option groups", 20.0)
        .period(1, "HOUR")
        .metered(resource_count(RDS_USAGE_SERVICE, "OptionGroups"))
        .describe("The maximum number of option groups"),
    published_row("rds", "L-CB9BE6F8", "Integrations", 100.0)
        .fixed()
        .period(1, "HOUR")
        .metered(resource_count(RDS_USAGE_SERVICE, "Integrations"))
        .describe(
            "The maximum number of integrations allowed in this account in the current AWS \
             Region",
        ),
];

/// The planes a sourced binding above DISPLACED, and for which no source available here
/// names a code: published under NO row, rather than under a neighbouring quota's code.
///
/// SOURCE: the recorded `ListAWSDefaultServiceQuotas` response of each service code, which
/// states the quota published under every code this catalog had served these planes from
/// while naming no code for the planes themselves.
const UNCITED: &[(&str, &str)] = &[
    ("ebs", "Rate of ResetSnapshotAttribute requests"),
    ("ebs", "Rate of RestoreSnapshotTier requests"),
    ("ecr", "Rate of CreateRepository requests"),
    ("ecr", "Rate of DescribeRepositories requests"),
    ("ecr", "Replication destinations per registry"),
    ("elasticfilesystem", "Provisioned throughput per file system"),
    ("elasticfilesystem", "Rate of CreateReplicationConfiguration requests"),
    ("elasticfilesystem", "Rate of PutBackupPolicy requests"),
    ("elasticloadbalancing", "Registered instances per Classic Load Balancer"),
    (
        "elasticloadbalancing",
        "Targets per target group per Application Load Balancer",
    ),
    ("fms", "Rate of GetProtocolsList requests"),
    ("fms", "Rate of GetResourceSet requests"),
    ("fsx", "Rate of DescribeFileSystems requests"),
    ("fsx", "Lustre file systems"),
    ("gamelift", "Fleet locations per fleet"),
];

/// Every catalog this suite walks, each keyed by its rows' `QuotaCode`.
async fn catalogs(caller: &Client) -> BTreeMap<&'static str, BTreeMap<String, Value>> {
    let mut catalogs = BTreeMap::new();
    for service_code in SERVICE_CODES {
        catalogs.insert(
            *service_code,
            default_quotas_by_code(caller, service_code).await,
        );
    }
    catalogs
}

/// Every pinned code publishes the quota its OWN code carries — name, limit, unit,
/// adjustability, window, series and sentence — through the listing, the single default read
/// and the applied plane alike.
#[tokio::test]
async fn a_row_carries_the_quota_published_under_its_own_code() {
    let engine = emulator();
    let caller = client(&engine, "eu-west-1");
    let catalogs = catalogs(&caller).await;

    for row in ROWS {
        let case = format!("{}/{}", row.service_code, row.quota_code);
        let pair = json!({"ServiceCode": row.service_code, "QuotaCode": row.quota_code});
        let listed = catalogs[row.service_code]
            .get(row.quota_code)
            .unwrap_or_else(|| panic!("case {case}: expected the code to be published"));
        let read = caller.ok("GetAWSDefaultServiceQuota", pair.clone()).await["Quota"].clone();
        assert_eq!(
            &read, listed,
            "case {case}: the listing carries the record the single read returns, got {read} \
             and {listed}"
        );

        assert_eq!(
            served_facts(&read),
            row.expected_facts(),
            "case {case}: expected the members published under this code, got {read}"
        );
        assert_eq!(
            read["Description"],
            match pinned_sentence(row) {
                Some(sentence) => json!(sentence),
                None => Value::Null,
            },
            "case {case}: expected the sentence published under this code, got {read}"
        );

        // The applied plane resolves the same quota under the same code, and with nothing
        // applied over it reports the published default and the published sentence.
        let applied = caller.ok("GetServiceQuota", pair).await["Quota"].clone();
        assert_eq!(
            (
                applied["QuotaName"].clone(),
                applied["Value"].clone(),
                applied["Description"].clone(),
            ),
            (
                json!(row.quota_name),
                json!(row.value),
                read["Description"].clone(),
            ),
            "case {case}: the applied read resolves the same quota at its default, got {applied}"
        );
    }
}

/// A plane a sourced binding displaced is published under the code AWS publishes it under
/// or under NO row at all — never under a code that now names another quota, and never under
/// a code minted for it here.
#[tokio::test]
async fn a_displaced_plane_with_no_code_of_its_own_answers_no_row() {
    let engine = emulator();
    let caller = client(&engine, "us-east-2");
    let catalogs = catalogs(&caller).await;

    for (service_code, displaced) in UNCITED {
        let holders = codes_publishing(&catalogs[*service_code], displaced);
        assert!(
            holders.is_empty(),
            "case {service_code} {displaced:?}: a plane with no code of its own is published \
             under no row, got {holders:?}"
        );
    }

    // And each pinned row is the ONE holder of the quota its code publishes.
    for row in ROWS {
        let holders = codes_publishing(&catalogs[row.service_code], row.quota_name);
        assert_eq!(
            holders,
            vec![row.quota_code],
            "case {} {:?}: expected the quota under exactly its own code, got {holders:?}",
            row.service_code,
            row.quota_name
        );
    }
}

/// Over the WHOLE catalog of each of these service codes: a `QuotaName` and a `Description`
/// each name ONE quota, so no row borrows a neighbour's identity or its text.
#[tokio::test]
async fn a_name_and_a_sentence_name_one_quota_of_a_service() {
    let engine = emulator();
    let caller = client(&engine, "ap-southeast-2");
    let catalogs = catalogs(&caller).await;

    let mut described = 0_usize;
    for service_code in SERVICE_CODES {
        let listed = &catalogs[*service_code];
        assert!(
            !listed.is_empty(),
            "case {service_code}: expected the service's published catalog, got no rows"
        );

        let mut names: BTreeMap<&str, &str> = BTreeMap::new();
        let mut sentences: BTreeMap<&str, &str> = BTreeMap::new();
        let mut codes: BTreeSet<&str> = BTreeSet::new();
        for (code, quota) in listed {
            let case = format!("{service_code}/{code}");
            assert!(
                codes.insert(code),
                "case {case}: a code publishes exactly one row, got it twice"
            );
            let name = quota["QuotaName"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: a row publishes a name, got {quota}"));
            if let Some(first) = names.insert(name, code) {
                panic!(
                    "case {case}: a published name belongs to ONE quota, got {name:?} under \
                     {code} and under {first}"
                );
            }
            if let Some(sentence) = quota["Description"].as_str() {
                described += 1;
                if let Some(first) = sentences.insert(sentence, code) {
                    panic!(
                        "case {case}: a published sentence describes ONE quota, got \
                         {sentence:?} under {code} and under {first}"
                    );
                }
            }
        }
    }

    assert!(
        described > 150,
        "case catalog: the rule must be asserted over the described rows of these catalogs, \
         got {described}"
    );
}

/// A guard on the TABLE above, not on the emulator: the rows must span the classes the rule
/// generalises over, so the assertions are not one shape of row repeated. It fails only if a
/// later edit narrows the table.
#[test]
fn the_table_spans_the_classes_the_rule_generalises_over() {
    let services: BTreeSet<&str> = ROWS.iter().map(|row| row.service_code).collect();
    let units: BTreeSet<&str> = ROWS.iter().map(|row| row.unit).collect();
    let windows: BTreeSet<Option<&str>> = ROWS
        .iter()
        .map(|row| row.period.map(|(_, unit)| unit))
        .collect();
    let metered = ROWS.iter().filter(|row| row.metric.is_some()).count();
    let fixed = ROWS.iter().filter(|row| !row.adjustable).count();
    let limits: BTreeSet<String> = ROWS.iter().map(|row| row.value.to_string()).collect();

    assert!(
        services.len() == SERVICE_CODES.len()
            && units.len() >= 4
            && windows.len() >= 4
            && metered >= 7
            && fixed >= 10
            && fixed < ROWS.len()
            && metered < ROWS.len()
            && limits.len() >= 15,
        "case table: expected a table spanning the rule's classes, got {} services, {} units, \
         {} windows, {metered} metered rows, {fixed} fixed rows and {} distinct limits of {} \
         rows",
        services.len(),
        units.len(),
        windows.len(),
        limits.len(),
        ROWS.len()
    );
}
