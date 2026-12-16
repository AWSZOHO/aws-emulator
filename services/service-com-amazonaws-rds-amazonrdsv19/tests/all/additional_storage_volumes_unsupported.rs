// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `AdditionalStorageVolumes`, the member every door that brings a DB
//! instance into being now takes: `CreateDBInstance`, `CreateDBInstanceReadReplica`,
//! `RestoreDBInstanceFromS3`, `RestoreDBInstanceFromDBSnapshot`,
//! `RestoreDBInstanceToPointInTime` and `ModifyDBInstance`.
//!
//! The rule under test: a capability this service REPORTS as absent is enforced as absent, so
//! a request that names an additional storage volume is refused — it never comes back with an
//! instance that carries none of what was asked for. No DB instance class this service orders
//! offers one (`DescribeOrderableDBInstanceOptions` answers
//! `SupportsAdditionalStorageVolumes` false for every option it reports, which
//! `orderable_option_capability_members` pins, and
//! `DescribeValidDBInstanceModifications` reports no `AdditionalStorage` bound at all, which
//! `valid_db_instance_modifications` pins), so every one of those doors answers the SAME
//! sentence, naming the engine the instance would run, with the Query API code for the
//! parameters that cannot hold together.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper
//! this test target has, as a real awsQuery form POST, and the assertions read the XML the
//! emulator answers with.
//!
//! The tables below span what the rule generalises over: the engine families an instance is
//! created of — including the two whose documentation says additional storage volumes apply
//! to them — the shapes the `AdditionalStorageVolume` structure can be sent in (named alone,
//! every member supplied, and every volume name the member publishes at once), and each door
//! that takes the member, whether it names the engine itself or inherits it from the source
//! it reads. The last test is the other half of the rule: a request that names NO volume is
//! served, and the instance it creates reports no additional storage volume either.

use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instance_engine_endpoint::{DATABASE, MASTER_PASSWORD, MASTER_USER};
use crate::db_instances::{call, emulator, expect_error, expect_ok, text, texts};
use crate::lifecycle_poll_loops::poll_until;

/// The Query API code for parameters that cannot hold together, which is what a volume on an
/// instance that carries none is.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// The query parameters of one call, owned so a table row can hold them.
type Params = Vec<(&'static str, String)>;

/// The one sentence every door that takes the member answers for an instance of `engine`.
fn volumes_unsupported(engine: &str) -> String {
    format!(
        "AdditionalStorageVolumes can't be specified for a DB instance of engine {engine}: \
         it supports no additional storage volumes"
    )
}

/// Assert the refusal a door answers: its status, its wire code and its sentence.
fn expect_volume_refusal(case: &str, response: (u16, String), engine: &str) {
    let refused = expect_error(case, response, 400, INVALID_PARAMETER_COMBINATION);
    let reported = text(&refused, "Message");
    let expected = volumes_unsupported(engine);
    assert_eq!(
        reported, expected,
        "case {case:?}: expected the refusal {expected:?}, got {reported:?}"
    );
}

/// One engine family an instance is created of, with a class this service orders it in.
struct EngineRow {
    /// The engine the request names.
    engine: &'static str,
    /// A DB instance class that engine is ordered in.
    class: &'static str,
    /// The identifier fragment the cases of this engine are named with.
    slug: &'static str,
}

/// The engines the create table spans: the two whose `AdditionalStorageVolume` documentation
/// says the volumes apply to them (Oracle and SQL Server), and three it does not name.
const ENGINES: &[EngineRow] = &[
    EngineRow {
        engine: "oracle-se2",
        class: "db.m5.xlarge",
        slug: "ora",
    },
    EngineRow {
        engine: "sqlserver-ex",
        class: "db.t3.small",
        slug: "mssql",
    },
    EngineRow {
        engine: "postgres",
        class: "db.t3.micro",
        slug: "pg",
    },
    EngineRow {
        engine: "mysql",
        class: "db.m5.large",
        slug: "my",
    },
    EngineRow {
        engine: "mariadb",
        class: "db.t3.medium",
        slug: "maria",
    },
];

/// One shape the `AdditionalStorageVolumes` list can be sent in.
struct VolumeShape {
    /// The case name.
    case: &'static str,
    /// The identifier fragment the cases of this shape are named with.
    slug: &'static str,
    /// The query members the shape sends.
    ///
    /// Source: the `AdditionalStorageVolume` structure's own members and the volume names its
    /// `VolumeName` member publishes (`RDSDBDATA2 | RDSDBDATA3 | RDSDBDATA4`).
    members: &'static [(&'static str, &'static str)],
}

/// The shapes the volume table spans.
const VOLUME_SHAPES: &[VolumeShape] = &[
    VolumeShape {
        case: "one volume named and nothing else",
        slug: "named",
        members: &[("AdditionalStorageVolumes.member.1.VolumeName", "RDSDBDATA2")],
    },
    VolumeShape {
        case: "one volume with every member the structure publishes",
        slug: "full",
        members: &[
            ("AdditionalStorageVolumes.member.1.VolumeName", "RDSDBDATA3"),
            (
                "AdditionalStorageVolumes.member.1.AllocatedStorage",
                "20",
            ),
            ("AdditionalStorageVolumes.member.1.IOPS", "3000"),
            (
                "AdditionalStorageVolumes.member.1.MaxAllocatedStorage",
                "100",
            ),
            (
                "AdditionalStorageVolumes.member.1.StorageThroughput",
                "125",
            ),
            ("AdditionalStorageVolumes.member.1.StorageType", "GP3"),
        ],
    },
    VolumeShape {
        case: "every volume name the member publishes, at once",
        slug: "all",
        members: &[
            ("AdditionalStorageVolumes.member.1.VolumeName", "RDSDBDATA2"),
            ("AdditionalStorageVolumes.member.2.VolumeName", "RDSDBDATA3"),
            ("AdditionalStorageVolumes.member.3.VolumeName", "RDSDBDATA4"),
        ],
    },
];

/// `base` with the members of `shape` appended, as one call's parameters.
fn with_volumes(base: Params, shape: &VolumeShape) -> Params {
    let mut request = base;
    for (member, value) in shape.members {
        request.push((member, (*value).to_string()));
    }
    request
}

/// Read one DB instance until `settled` holds of the answer, and hand that answer back.
async fn instance_until(
    router: &MultiServiceRouter,
    case: &str,
    what: &str,
    identifier: &str,
    settled: impl Fn(&str) -> bool,
) -> String {
    let read = [("DBInstanceIdentifier", identifier)];
    let (body, _polls) = poll_until(
        case,
        what,
        || call(router, "DescribeDBInstances", &read),
        |status, body| status == 200 && settled(body),
    )
    .await;
    body
}

/// Create one DB instance that keeps automated backups and wait until it is `available`.
async fn available_source(router: &MultiServiceRouter, case: &str, identifier: &str) {
    expect_ok(
        case,
        call(
            router,
            "CreateDBInstance",
            &params![
                "DBInstanceIdentifier" => identifier,
                "Engine" => "postgres",
                "DBInstanceClass" => "db.t3.micro",
                "AllocatedStorage" => 20,
                "MasterUsername" => MASTER_USER,
                "MasterUserPassword" => MASTER_PASSWORD,
                "DBName" => DATABASE,
                "BackupRetentionPeriod" => 1,
            ],
        )
        .await,
    );
    instance_until(router, case, "the source instance", identifier, |body| {
        text(body, "DBInstanceStatus") == "available"
    })
    .await;
}

/// Rule at the door that names the engine itself: a create that asks for an additional
/// storage volume is refused, whatever engine it names and whatever shape the volume is sent
/// in, and leaves no instance behind.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_create_that_names_an_additional_storage_volume_is_refused_for_every_engine() {
    let router = emulator();
    for engine in ENGINES {
        for shape in VOLUME_SHAPES {
            let case = format!("{} asking for {}", engine.engine, shape.case);
            let identifier = format!("emu-asv-{}-{}", engine.slug, shape.slug);
            let request = with_volumes(
                params![
                    "DBInstanceIdentifier" => identifier,
                    "Engine" => engine.engine,
                    "DBInstanceClass" => engine.class,
                    "AllocatedStorage" => 40,
                ]
                .to_vec(),
                shape,
            );
            expect_volume_refusal(
                &case,
                call(&router, "CreateDBInstance", &request).await,
                engine.engine,
            );
            // A refused create leaves nothing behind: the identifier it named still resolves
            // to no instance at all.
            let (status, body) = call(
                &router,
                "DescribeDBInstances",
                &params!["DBInstanceIdentifier" => identifier],
            )
            .await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected the refused create to have stored no instance, got \
                 HTTP {status} with body {body}"
            );
        }
    }
}

/// Rule at the door that migrates from Amazon S3: the same refusal, answered before the
/// bucket the migration would read is resolved at all.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_s3_restore_refuses_an_additional_storage_volume_before_it_reads_the_bucket() {
    let router = emulator();
    for shape in VOLUME_SHAPES {
        let case = format!("an S3 restore asking for {}", shape.case);
        let identifier = format!("emu-asv-s3-{}", shape.slug);
        let request = with_volumes(
            params![
                "DBInstanceIdentifier" => identifier,
                "DBInstanceClass" => "db.m5.large",
                "Engine" => st::S3_RESTORE_INSTANCE.engine,
                "MasterUsername" => MASTER_USER,
                "MasterUserPassword" => MASTER_PASSWORD,
                "SourceEngine" => st::S3_RESTORE_INSTANCE.source_engine,
                "SourceEngineVersion" => "5.7.40",
                // A bucket and an ingestion role this emulator holds nothing for: the volume
                // is refused before either is looked at.
                "S3BucketName" => "emu-asv-no-such-bucket",
                "S3IngestionRoleArn" => "arn:aws:iam::000000000000:role/emu-asv-no-such-role",
            ]
            .to_vec(),
            shape,
        );
        expect_volume_refusal(
            &case,
            call(&router, "RestoreDBInstanceFromS3", &request).await,
            st::S3_RESTORE_INSTANCE.engine,
        );
    }
}

/// Rule at the doors that INHERIT the engine from a source they read — the read replica, the
/// restore from a DB snapshot, the point-in-time restore — and at the modification that
/// already answered it: one source instance, one snapshot of it, the same sentence from each
/// of them, naming the engine the instance would run.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_door_that_reads_a_source_refuses_an_additional_storage_volume() {
    let router = emulator();
    const SOURCE: &str = "emu-asv-source";
    const SNAPSHOT: &str = "emu-asv-snap";
    available_source(&router, "the source the doors below read", SOURCE).await;
    expect_ok(
        "take the snapshot the restore reads",
        call(
            &router,
            "CreateDBSnapshot",
            &params![
                "DBInstanceIdentifier" => SOURCE,
                "DBSnapshotIdentifier" => SNAPSHOT,
            ],
        )
        .await,
    );
    let read_snapshot = [("DBSnapshotIdentifier", SNAPSHOT)];
    poll_until(
        "the snapshot the restore reads",
        "the snapshot",
        || call(&router, "DescribeDBSnapshots", &read_snapshot),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
    // The point-in-time restore is refused for the PARAMETER above the refusals its temporal
    // window decides, so no case below waits for a window to open.

    // Each row: the door, the members that name its source and its target, and the engine the
    // instance it would bring up runs.
    let rows: &[(&str, &str, Params, &str)] = &[
        (
            "a read replica of the source",
            "CreateDBInstanceReadReplica",
            params![
                "DBInstanceIdentifier" => "emu-asv-replica",
                "SourceDBInstanceIdentifier" => SOURCE,
            ]
            .to_vec(),
            "postgres",
        ),
        (
            "a restore from the snapshot",
            "RestoreDBInstanceFromDBSnapshot",
            params![
                "DBInstanceIdentifier" => "emu-asv-from-snap",
                "DBSnapshotIdentifier" => SNAPSHOT,
            ]
            .to_vec(),
            "postgres",
        ),
        (
            "a restore from the snapshot naming the engine itself",
            "RestoreDBInstanceFromDBSnapshot",
            params![
                "DBInstanceIdentifier" => "emu-asv-from-snap-engine",
                "DBSnapshotIdentifier" => SNAPSHOT,
                "Engine" => "postgres",
            ]
            .to_vec(),
            "postgres",
        ),
        (
            "a point-in-time restore of the source",
            "RestoreDBInstanceToPointInTime",
            params![
                "SourceDBInstanceIdentifier" => SOURCE,
                "TargetDBInstanceIdentifier" => "emu-asv-pitr",
                "UseLatestRestorableTime" => true,
            ]
            .to_vec(),
            "postgres",
        ),
        (
            // The volume is refused above the temporal window: an instant a quarter-century
            // back, which no retention period of this source covers, is still answered for the
            // parameter rather than for the window.
            "a point-in-time restore naming an instant outside the window",
            "RestoreDBInstanceToPointInTime",
            params![
                "SourceDBInstanceIdentifier" => SOURCE,
                "TargetDBInstanceIdentifier" => "emu-asv-pitr-early",
                "RestoreTime" => "2000-01-01T00:00:00Z",
            ]
            .to_vec(),
            "postgres",
        ),
        (
            "a modification of the source",
            "ModifyDBInstance",
            params![
                "DBInstanceIdentifier" => SOURCE,
                "ApplyImmediately" => true,
            ]
            .to_vec(),
            "postgres",
        ),
    ];
    for (case, action, base, engine) in rows {
        for shape in VOLUME_SHAPES {
            let case = format!("{case} asking for {}", shape.case);
            let request = with_volumes(base.clone(), shape);
            expect_volume_refusal(&case, call(&router, action, &request).await, engine);
        }
    }
}

/// The other half of the rule: a request that names NO additional storage volume is served,
/// and the instance it brings up reports no additional storage volume either — so the refusal
/// above is not hiding a volume this service would otherwise have created.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_that_names_no_volume_is_served_and_its_instance_reports_none() {
    let router = emulator();
    const SOURCE: &str = "emu-asv-served-source";
    const SNAPSHOT: &str = "emu-asv-served-snap";
    available_source(&router, "the source of the served restore", SOURCE).await;
    let described = instance_until(
        &router,
        "the source of the served restore",
        "the source instance",
        SOURCE,
        |body| text(body, "DBInstanceStatus") == "available",
    )
    .await;
    assert!(
        texts(&described, "VolumeName").is_empty(),
        "case a created instance: expected no additional storage volume to be reported, got \
         {described}"
    );
    expect_ok(
        "take the snapshot the served restore reads",
        call(
            &router,
            "CreateDBSnapshot",
            &params![
                "DBInstanceIdentifier" => SOURCE,
                "DBSnapshotIdentifier" => SNAPSHOT,
            ],
        )
        .await,
    );
    let read_snapshot = [("DBSnapshotIdentifier", SNAPSHOT)];
    poll_until(
        "the snapshot the served restore reads",
        "the snapshot",
        || call(&router, "DescribeDBSnapshots", &read_snapshot),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
    const RESTORED: &str = "emu-asv-served-restore";
    expect_ok(
        "a restore that names no volume",
        call(
            &router,
            "RestoreDBInstanceFromDBSnapshot",
            &params![
                "DBInstanceIdentifier" => RESTORED,
                "DBSnapshotIdentifier" => SNAPSHOT,
            ],
        )
        .await,
    );
    let restored = instance_until(
        &router,
        "a restore that names no volume",
        "the restored instance",
        RESTORED,
        |body| text(body, "DBInstanceStatus") == "available",
    )
    .await;
    assert!(
        texts(&restored, "VolumeName").is_empty(),
        "case a restored instance: expected no additional storage volume to be reported, got \
         {restored}"
    );
}
