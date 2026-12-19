// SPDX-License-Identifier: CC0-1.0

//! The FORM a DB CLUSTER's IAM role association needs, at EVERY call that records one.
//!
//! The rule under test: **a member that names the IAM ROLE an association is made with takes an
//! IAM role ARN (`arn:<aws partition>:iam::<account digits>:role/<name>`), so a value of any
//! other form names no role for an engine to act under: it is refused HTTP 400
//! `InvalidParameterValue`, naming the value it rejected and the form that member states,
//! leaving no cluster behind — whichever call records the association. A value that DOES carry
//! the form passes to the role itself, and the association is recorded and reported.**
//!
//! An `AssociatedRoles` entry a cluster is CREATED or RESTORED with is the same association
//! `AddRoleToDBCluster` makes ("you can use the AssociatedRoles parameter to associate one or
//! more Amazon Web Services Identity and Access Management roles with the DB cluster",
//! `CreateDBCluster`), so the value it carries has to name a role just as that call's does —
//! and the model says so of the inline entry too: `DBClusterAssociatedRole$RoleArn`, the member
//! all four of those calls take their list's entries through, targets `IAMRoleArn` with the
//! `@pattern` `^arn:aws[a-z-]*:iam::[0-9]*:role/.*$` and a length of 20..2048
//! (`smithy_query(query="shape",shape="DBClusterAssociatedRole")`), the same form
//! `AddRoleToDBCluster$RoleArn` states. What this suite pins is that the form really decides
//! those four calls: a cluster acting under a value that names no role is a cluster AWS would
//! never have created, and the form gate is what keeps one from being created.
//!
//! The rows span what the rule generalises over — each field the IAM-role-ARN form fixes: the
//! ARN grammar itself, the partition, the vendor, the Region field, the account field and the
//! resource — on both sides of the rule, and the ENTRY the association is recorded through:
//! `CreateDBCluster`'s inline `AssociatedRoles`, `RestoreDBClusterFromSnapshot`'s,
//! `RestoreDBClusterToPointInTime`'s and `RestoreDBClusterFromS3`'s.
//!
//! Source for the form: the `IAMRoleArn` pattern this service's own model states for that
//! member, read with `smithy_query(query="shape",shape="DBClusterAssociatedRole")`.
//!
//! Every call goes over the wire against this service mounted beside the emulated IAM the role
//! is resolved against, exactly as the assembled router mounts them, and what a refusal must
//! carry — the status, the code, the rejected value and the modelled pattern — is spelled out
//! here rather than taken from the code under test. The sentence a refusal is WORDED in is the
//! one every member that publishes a constraint shares, so what the rows assert of it is that
//! it names the value and the form, not its surrounding words.
//!
//! The sibling suite [`crate::cluster_role_trust_at_every_entry`] holds the same four calls to
//! the TRUST of a role whose form is already good; this one holds them to the form.

use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, expect_error, expect_ok, text, REGION};
use crate::lifecycle_poll_loops::poll_until;
use crate::rds_s3_integration::{associated_roles, create_bucket, emulator, put_object, role};

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// The master user every cluster below is created with — test credentials, and the only place
/// in this suite they appear.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-41";

/// The service principal a role Amazon RDS acts under for a DB cluster feature must trust, which
/// every role this suite creates carries: what the rows vary is the FORM of the value, so nothing
/// here may be refused for the trust instead.
const RDS_PRINCIPAL: &str = "rds.amazonaws.com";

/// The canonical account id every generated emulator presents, so every ARN below is one this
/// emulator could have minted.
const ACCOUNT: &str = "000000000000";

/// The name IAM holds the role the WELL-FORMED rows name under.
const ROLE_NAME: &str = "emu-craf-role";

/// The `Status` an association that holds reports.
const ACTIVE: &str = "ACTIVE";

/// The code and status the Query API answers a value this parameter will not take with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";
const REFUSED_STATUS: u16 = 400;

/// The form the rejected value is reported against: the `@pattern` the model states for
/// `DBClusterAssociatedRole$RoleArn`, which a refusal has to name so the caller learns which
/// form the member takes. Source: `smithy_query(query="shape",shape="DBClusterAssociatedRole")`.
const ROLE_ARN_PATTERN: &str = "arn:aws[a-z-]*:iam::[0-9]*:role/.*";

/// The engine every cluster this suite creates itself runs, except the one the Amazon S3
/// migration creates, which is the single engine that operation publishes
/// (`st::S3_RESTORE_CLUSTER`).
const ENGINE: &str = "aurora-postgresql";

/// A `FeatureName` the Aurora PostgreSQL versions publish, and one the Aurora MySQL versions do:
/// `SupportedFeatureNames` as `DescribeDBEngineVersions` reports it. Each row's entry names a
/// feature its cluster's engine really publishes, so nothing here can be refused for the feature
/// instead of for the form.
const POSTGRESQL_FEATURE: &str = "s3Import";
const MYSQL_FEATURE: &str = "SageMaker";

/// The object a staged Amazon S3 backup is read from, and the bytes it carries — a backup is
/// binary and nothing here reads it, so the content only has to be non-empty.
const BACKUP_KEY: &str = "xtrabackup_info";
const BACKUP_BYTES: &[u8] = b"percona-xtrabackup-emulated-payload";

/// The `SourceEngineVersion` the staged backup was taken from, one of the series the migration
/// reads (`st::S3_RESTORE_CLUSTER`).
const SOURCE_ENGINE_VERSION: &str = "8.0";

/// The ingestion policy the Amazon RDS User Guide asks an Amazon S3 migration's ingestion role to
/// carry, so nothing a row below is refused for is that role's permissions.
fn ingestion_policy() -> String {
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":["s3:ListBucket","s3:GetObject"],"Resource":"*"}]}"#
        .to_string()
}

/// One role-ARN form row: the value an `AssociatedRoles` entry carries, and whether it is an IAM
/// role ARN.
struct FormRow {
    case: &'static str,
    role_arn: String,
    /// Whether the value carries the form the model's `IAMRoleArn` pattern states.
    well_formed: bool,
}

/// The forms a `RoleArn` can arrive in, one per field the IAM-role-ARN form fixes, on both sides
/// of the rule. The well-formed rows all name the SAME role IAM holds ([`ROLE_NAME`]), spelled in
/// the partitions and under the paths an ARN of that role can carry.
fn form_rows() -> Vec<FormRow> {
    let malformed = [
        ("a plain name, not an ARN at all", "emu-craf-plain-name-value".to_string()),
        ("fewer than the six fields an ARN carries", format!("arn:aws:iam::{ACCOUNT}")),
        ("an ARN of another vendor", "arn:aws:s3:::emu-craf-bucket/key".to_string()),
        ("an IAM user rather than a role", format!("arn:aws:iam::{ACCOUNT}:user/{ROLE_NAME}")),
        ("a resource that names no role", format!("arn:aws:iam::{ACCOUNT}:role")),
        (
            "an IAM ARN carrying a Region",
            format!("arn:aws:iam:{REGION}:{ACCOUNT}:role/{ROLE_NAME}"),
        ),
        (
            "an account field that is not digits",
            format!("arn:aws:iam::not-an-account:role/{ROLE_NAME}"),
        ),
        (
            "a partition outside the aws family",
            format!("arn:azure:iam::{ACCOUNT}:role/{ROLE_NAME}"),
        ),
    ];
    let well_formed = [
        ("the role ARN of this account", format!("arn:aws:iam::{ACCOUNT}:role/{ROLE_NAME}")),
        (
            "the same role in another partition of the aws family",
            format!("arn:aws-cn:iam::{ACCOUNT}:role/{ROLE_NAME}"),
        ),
        (
            "the same role named under a path",
            format!("arn:aws:iam::{ACCOUNT}:role/service-role/{ROLE_NAME}"),
        ),
    ];
    malformed
        .into_iter()
        .map(|(case, role_arn)| FormRow {
            case,
            role_arn,
            well_formed: false,
        })
        .chain(well_formed.into_iter().map(|(case, role_arn)| FormRow {
            case,
            role_arn,
            well_formed: true,
        }))
        .collect()
}

/// WHICH call records the association, as the members it is asked for with. Every one of them
/// carries the inline `AssociatedRoles` list whose entries state no form of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    /// `CreateDBCluster`'s inline `AssociatedRoles`.
    Create,
    /// `RestoreDBClusterFromSnapshot`'s list of the same shape.
    RestoreFromSnapshot,
    /// `RestoreDBClusterToPointInTime`'s.
    RestoreToPointInTime,
    /// `RestoreDBClusterFromS3`'s, which creates the one engine that migration publishes.
    RestoreFromS3,
}

impl Entry {
    /// The action this entry calls.
    fn action(self) -> &'static str {
        match self {
            Self::Create => "CreateDBCluster",
            Self::RestoreFromSnapshot => "RestoreDBClusterFromSnapshot",
            Self::RestoreToPointInTime => "RestoreDBClusterToPointInTime",
            Self::RestoreFromS3 => "RestoreDBClusterFromS3",
        }
    }

    /// The identifier fragment the cluster of this entry is named under.
    fn tag(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::RestoreFromSnapshot => "snap",
            Self::RestoreToPointInTime => "pitr",
            Self::RestoreFromS3 => "s3",
        }
    }

    /// The `FeatureName` the entry's association names: one the engine of the cluster that entry
    /// records on really publishes.
    fn feature(self) -> &'static str {
        match self {
            Self::RestoreFromS3 => MYSQL_FEATURE,
            _ => POSTGRESQL_FEATURE,
        }
    }
}

/// Every entry, in the order this suite drives them.
const ENTRIES: &[Entry] = &[
    Entry::Create,
    Entry::RestoreFromSnapshot,
    Entry::RestoreToPointInTime,
    Entry::RestoreFromS3,
];

/// The source estate the rows are run against: the cluster a point-in-time restore reads, the
/// snapshot a restore reads, and the bucket the Amazon S3 migration reads its backup from.
const SOURCE_CLUSTER: &str = "emu-craf-src";
const SOURCE_SNAPSHOT: &str = "emu-craf-snap";
const SOURCE_BUCKET: &str = "emu-craf-backups";

/// Create the source cluster and wait until it reports `available` — the state a snapshot is
/// taken in and a point-in-time restore is made from.
///
/// The CONDITION is polled for, never a span: the transition is owed on this service's own clock,
/// and the loop this test target shares has a deadline generous beside it.
async fn available_source_cluster(router: &MultiServiceRouter) {
    expect_ok(
        "the source cluster",
        call(
            router,
            "CreateDBCluster",
            &params![
                "DBClusterIdentifier" => SOURCE_CLUSTER,
                "Engine" => ENGINE,
                "MasterUsername" => MASTER_USER,
                "MasterUserPassword" => MASTER_PASSWORD,
            ],
        )
        .await,
    );
    let read = [("DBClusterIdentifier", SOURCE_CLUSTER)];
    poll_until(
        "the source cluster",
        "the source cluster",
        || call(router, "DescribeDBClusters", &read),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
}

/// Take the source cluster's snapshot and wait until it reports `available` — the state a restore
/// reads it in. Polled for the same reason as above.
async fn available_source_snapshot(router: &MultiServiceRouter) {
    expect_ok(
        "the source snapshot",
        call(
            router,
            "CreateDBClusterSnapshot",
            &params![
                "DBClusterIdentifier" => SOURCE_CLUSTER,
                "DBClusterSnapshotIdentifier" => SOURCE_SNAPSHOT,
            ],
        )
        .await,
    );
    let read = [("DBClusterSnapshotIdentifier", SOURCE_SNAPSHOT)];
    poll_until(
        "the source snapshot",
        "the source snapshot",
        || call(router, "DescribeDBClusterSnapshots", &read),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
}

/// The ARN of the ingestion role an Amazon S3 migration of `target` reads its backup as: a role
/// of this account, under a name of the target's own.
fn ingestion_role_arn(target: &str) -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/{target}-ingest")
}

/// The parameters one entry's call carries for the association of `role_arn` on the new cluster
/// `target`.
fn request(entry: Entry, target: &str, role_arn: &str) -> Vec<(&'static str, String)> {
    let mut members: Vec<(&'static str, String)> = match entry {
        Entry::Create => params![
            "DBClusterIdentifier" => target,
            "Engine" => ENGINE,
            "MasterUsername" => MASTER_USER,
            "MasterUserPassword" => MASTER_PASSWORD,
        ]
        .to_vec(),
        Entry::RestoreFromSnapshot => params![
            "DBClusterIdentifier" => target,
            "SnapshotIdentifier" => SOURCE_SNAPSHOT,
            "Engine" => ENGINE,
        ]
        .to_vec(),
        Entry::RestoreToPointInTime => params![
            "DBClusterIdentifier" => target,
            "SourceDBClusterIdentifier" => SOURCE_CLUSTER,
            "UseLatestRestorableTime" => true,
        ]
        .to_vec(),
        Entry::RestoreFromS3 => params![
            "DBClusterIdentifier" => target,
            "Engine" => st::S3_RESTORE_CLUSTER.engine,
            "MasterUsername" => MASTER_USER,
            "MasterUserPassword" => MASTER_PASSWORD,
            "SourceEngine" => st::S3_RESTORE_CLUSTER.source_engine,
            "SourceEngineVersion" => SOURCE_ENGINE_VERSION,
            "S3BucketName" => SOURCE_BUCKET,
            "S3IngestionRoleArn" => ingestion_role_arn(target),
        ]
        .to_vec(),
    };
    members.push((
        "AssociatedRoles.DBClusterAssociatedRole.1.RoleArn",
        role_arn.to_string(),
    ));
    members.push((
        "AssociatedRoles.DBClusterAssociatedRole.1.FeatureName",
        entry.feature().to_string(),
    ));
    members
}

/// The `(RoleArn, FeatureName, Status)` triples the cluster `identifier` reports now.
async fn reported_roles(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> Vec<(String, String, String)> {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeDBClusters",
            &[("DBClusterIdentifier", identifier)],
        )
        .await,
    );
    associated_roles(&body)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_call_that_records_a_cluster_role_holds_the_value_to_the_iam_role_arn_form() {
    let (router, _engine) = emulator();
    available_source_cluster(&router).await;
    available_source_snapshot(&router).await;
    // The backup the Amazon S3 migration reads, staged in this emulator's own Amazon S3 so the
    // migration resolves a source location that really holds one.
    create_bucket(&router, SOURCE_BUCKET, REGION).await;
    put_object(&router, SOURCE_BUCKET, BACKUP_KEY, BACKUP_BYTES.to_vec()).await;
    // The role the WELL-FORMED rows name, held by the IAM mounted beside this service and
    // trusting the principal Amazon RDS acts under: a row that is here to pass the FORM gate has
    // to name a role the association's next gate resolves.
    role(&router, ROLE_NAME, RDS_PRINCIPAL, None).await;

    for (index, row) in form_rows().iter().enumerate() {
        for entry in ENTRIES {
            let case = format!("{} ({})", row.case, entry.action());
            let target = format!("emu-craf-{}-{index}", entry.tag());
            if *entry == Entry::RestoreFromS3 {
                // The migration reads its backup AS its ingestion role, which is a role of its
                // own and always a well-formed one: what each row varies is the ASSOCIATED
                // entry's value.
                role(
                    &router,
                    &format!("{target}-ingest"),
                    RDS_PRINCIPAL,
                    Some(ingestion_policy()),
                )
                .await;
            }
            let answered = call(
                &router,
                entry.action(),
                &request(*entry, &target, &row.role_arn),
            )
            .await;

            if !row.well_formed {
                let body = expect_error(&case, answered, REFUSED_STATUS, INVALID_PARAMETER_VALUE);
                let message = text(&body, "Message");
                // The refusal names the VALUE it rejected and the FORM that member takes: those
                // are the two halves a caller has to work with, and both are the request's and
                // the model's rather than this emulator's own words.
                assert!(
                    message.contains(&row.role_arn),
                    "case {case:?}: expected the refusal to name the rejected value {:?}, got \
                     {message:?}",
                    row.role_arn
                );
                assert!(
                    message.contains(ROLE_ARN_PATTERN),
                    "case {case:?}: expected the refusal to name the form {ROLE_ARN_PATTERN:?}, \
                     got {message:?}"
                );
                // The cluster is never created, so the identifier the refused call named
                // resolves to nothing: a create or restore AWS would never have accepted
                // leaves nothing behind.
                let (status, body) = call(
                    &router,
                    "DescribeDBClusters",
                    &[("DBClusterIdentifier", target.as_str())],
                )
                .await;
                assert_eq!(
                    status, 404,
                    "case {case:?}: a refused call leaves no cluster behind, got {status} with \
                     {body}"
                );
                continue;
            }

            expect_ok(&case, answered);
            // The accepted association is REPORTED on the cluster it was recorded with, read
            // back through the describe, under the value the request carried and the `ACTIVE`
            // status an association in place holds.
            let held = reported_roles(&router, &case, &target).await;
            let wanted = (
                row.role_arn.clone(),
                entry.feature().to_string(),
                ACTIVE.to_string(),
            );
            assert!(
                held.contains(&wanted),
                "case {case:?}: expected the association {wanted:?} on {target}, got {held:?}"
            );
        }
    }
}
