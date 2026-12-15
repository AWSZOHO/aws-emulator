// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a call that PROVISIONS a DB instance reports as outstanding:
//! `DBInstance$PendingModifiedValues` and the status of the instance's option-group
//! membership.
//!
//! RULE 1: `PendingModifiedValues$MasterUserPassword` is "the master credentials for the DB
//! instance" — a change still being applied — so an instance reports one exactly while its own
//! provisioning request SUPPLIED that credential. An instance that INHERITED its credential from
//! the resource it was made from reports an empty element however fresh it is: the operation
//! that provisioned it models no `MasterUserPassword` at all
//! (`smithy_query(query="operation",operation="CreateDBInstanceReadReplica")`), so no credential
//! change was ever requested of it. A client that waits for pending modifications to drain must
//! not be shown a change nothing asked for.
//!
//! RULE 2: `OptionGroupMembership$Status` reports whether the group has been applied ("Valid
//! values are: `in-sync`, `pending-apply`, …"). A read replica is a NEW DB instance with an
//! engine of its own, so whichever group it holds is applied to that engine as part of
//! provisioning it: the call that provisions the replica answers `pending-apply` and every later
//! read reports `in-sync`.
//!
//! The rows span what the rules generalise over: the calls that provision a DB instance without
//! taking a master password (a replica of an instance, a restore from a snapshot) against the call
//! that does take one, and — for the membership — a group RDS provides itself against one the
//! account created, which is the pair the group rule turns on. `RestoreDBInstanceToPointInTime`
//! follows the same rule in the same state field and is not driven here: a restore of a source
//! created moments earlier is refused for its restore window, which is a question of its own.
//!
//! Every call goes over the wire through `db_instances::emulator`, and every wait is a poll loop
//! on a REPORTING call, so nothing here sleeps for a transition.

use service_com_amazonaws_rds_amazonrdsv19::state::GP3_BASELINE_IOPS;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{
    call, element_is_empty, emulator, expect_ok, optional_text, subtrees, text, the_instance,
};
use crate::lifecycle_poll_loops::{poll_until, read_instance};

/// The master user the sources of this suite are created with.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-99";

/// What a pending master credential is reported as: the member is `@sensitive`, so the value
/// stands in for the credential itself.
const MASKED: &str = "****";

/// The two statuses an option-group membership reports here.
const PENDING_APPLY: &str = "pending-apply";
const IN_SYNC: &str = "in-sync";

/// One call that provisions a DB instance FROM another resource, which is therefore given no
/// master credential of its own.
struct DerivedRow {
    case: &'static str,
    /// The operation that provisions it.
    operation: &'static str,
    /// The identifier the provisioned instance is created under.
    identifier: &'static str,
    /// The members naming the resource it is made from.
    made_from: Vec<(&'static str, String)>,
}

/// One read replica whose option-group membership and storage IOPS are read off the call that
/// provisions it.
struct ReplicaRow {
    case: &'static str,
    /// The source instance the replica is made from.
    source: &'static str,
    /// The replica's own identifier.
    replica: &'static str,
    /// The IOPS the source's storage delivers, which the replica inherits with it.
    iops: i32,
    /// The members the source's create names beyond the ones every source here carries.
    extra: Vec<(&'static str, String)>,
}

/// Poll `DescribeDBInstances` until the instance reports `status`, as the reported
/// `<DBInstance>`.
async fn poll_instance_until(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    status: &str,
) -> String {
    let (body, _polls) = poll_until(
        case,
        &format!("{identifier} reaching {status}"),
        || read_instance(router, identifier),
        |http_status, body| {
            http_status == 200 && text(&the_instance(case, body), "DBInstanceStatus") == status
        },
    )
    .await;
    the_instance(case, &body)
}

/// `DescribeDBSnapshots` for one snapshot, as the HTTP status and the body a poll loop reads.
///
/// A function rather than a closure body, so the future it answers OWNS the parameters it was
/// built from and a poll loop can call it again.
async fn read_snapshot_of(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBSnapshots",
        &[("DBSnapshotIdentifier", identifier.to_string())],
    )
    .await
}

/// Create a DB instance whose own request supplies the master credential, as the `<DBInstance>`
/// the create answered with.
async fn create_source(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    engine: &str,
    extra: &[(&str, String)],
) -> String {
    let mut request: Vec<(&str, String)> = vec![
        ("DBInstanceIdentifier", identifier.to_string()),
        ("Engine", engine.to_string()),
        ("DBInstanceClass", "db.t3.micro".to_string()),
        ("AllocatedStorage", "20".to_string()),
        ("MasterUsername", MASTER_USER.to_string()),
        ("MasterUserPassword", MASTER_PASSWORD.to_string()),
        ("BackupRetentionPeriod", "5".to_string()),
    ];
    request.extend(extra.iter().cloned());
    the_instance(
        case,
        &expect_ok(case, call(router, "CreateDBInstance", &request).await),
    )
}

/// The one `PendingModifiedValues` subtree an envelope carries, which every DB instance
/// envelope reports.
fn pending_of(case: &str, which: &str, instance: &str) -> String {
    let found = subtrees(instance, "PendingModifiedValues");
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: {which} must report exactly one PendingModifiedValues, got {instance}"
    );
    found.into_iter().next().expect("checked just above")
}

/// Assert whether `which`'s envelope reports a pending master credential, and that it reports
/// nothing else as pending either way: the only change a provisioning call has outstanding is
/// the credential it was given.
fn assert_pending_credential(case: &str, which: &str, instance: &str, expected: bool) {
    let pending = pending_of(case, which, instance);
    let reported = optional_text(&pending, "MasterUserPassword");
    assert_eq!(
        reported.as_deref(),
        expected.then_some(MASKED),
        "case {case:?}: {which} must report {} pending master credential, got {pending:?}",
        if expected { "the" } else { "no" }
    );
    assert_eq!(
        element_is_empty(&pending, "PendingModifiedValues"),
        !expected,
        "case {case:?}: {which} must identify no change beyond the credential, got {pending:?}"
    );
}

/// The `(OptionGroupName, Status)` of the one option-group membership an envelope reports.
fn membership(case: &str, which: &str, instance: &str) -> (String, String) {
    let found = subtrees(instance, "OptionGroupMembership");
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: {which} must report exactly one OptionGroupMembership, got {instance}"
    );
    let membership = found.into_iter().next().expect("checked just above");
    (
        text(&membership, "OptionGroupName"),
        text(&membership, "Status"),
    )
}

/// RULE 1: a provisioning call reports a pending master credential exactly when the request
/// SUPPLIED one, so the three calls that take no master password report an empty element.
#[tokio::test]
async fn only_a_provisioning_call_that_was_given_a_credential_reports_one_as_pending() {
    let router = emulator();
    // The source every derived instance below is made from, whose OWN create supplied the
    // credential every one of them inherits.
    let case = "a MySQL source instance created with a password of its own";
    let source = "emu-pendcred-source";
    let created = create_source(&router, case, source, "mysql", &[]).await;
    assert_pending_credential(case, "the create envelope", &created, true);
    let available = poll_instance_until(&router, case, source, "available").await;
    // Once the instance is up the credential has been applied: nothing is pending any more.
    assert_pending_credential(case, "the available source", &available, false);

    let snapshot_id = format!("{source}-snap");
    expect_ok(
        case,
        call(
            &router,
            "CreateDBSnapshot",
            &[
                ("DBInstanceIdentifier", source.to_string()),
                ("DBSnapshotIdentifier", snapshot_id.clone()),
            ],
        )
        .await,
    );
    let read_snapshot = || read_snapshot_of(&router, &snapshot_id);
    let (_snapshot, _polls) = poll_until(
        case,
        "the snapshot of the source reaching available",
        read_snapshot,
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;

    // Every call that provisions a DB instance FROM another resource: each models no
    // `MasterUserPassword`, so each inherits the source's credential and has none pending.
    let rows: &[DerivedRow] = &[
        DerivedRow {
            case: "a read replica of that instance",
            operation: "CreateDBInstanceReadReplica",
            identifier: "emu-pendcred-replica",
            made_from: vec![("SourceDBInstanceIdentifier", source.to_string())],
        },
        DerivedRow {
            case: "an instance restored from its snapshot",
            operation: "RestoreDBInstanceFromDBSnapshot",
            identifier: "emu-pendcred-restored",
            made_from: vec![("DBSnapshotIdentifier", snapshot_id.clone())],
        },
    ];
    for DerivedRow {
        case,
        operation,
        identifier,
        made_from,
    } in rows
    {
        let mut request: Vec<(&str, String)> =
            vec![("DBInstanceIdentifier", (*identifier).to_string())];
        request.extend(made_from.iter().cloned());
        let provisioned = the_instance(
            case,
            &expect_ok(case, call(&router, operation, &request).await),
        );
        assert_eq!(
            text(&provisioned, "DBInstanceStatus"),
            "creating",
            "case {case:?}: the provisioning call must answer the transient status, got \
             {provisioned}"
        );
        assert_pending_credential(case, "the provisioning envelope", &provisioned, false);
        let settled = poll_instance_until(&router, case, identifier, "available").await;
        assert_pending_credential(case, "the settled instance", &settled, false);
    }
}

/// RULE 2: the call that provisions a read replica answers with its option-group attachment
/// still outstanding, whichever group the replica holds, and the read after it reports the group
/// applied. `Iops` is reported for the replica's own storage on the same envelope.
#[tokio::test]
async fn a_read_replicas_option_group_is_pending_on_the_call_that_provisions_it() {
    let router = emulator();
    let group = "emu-replica-opt-group";
    expect_ok(
        "setup",
        call(
            &router,
            "CreateOptionGroup",
            &[
                ("OptionGroupName", group.to_string()),
                ("EngineName", "mysql".to_string()),
                ("MajorEngineVersion", "8.0".to_string()),
                (
                    "OptionGroupDescription",
                    "the group a source of this suite runs under".to_string(),
                ),
            ],
        )
        .await,
    );

    // The rows differ in the group the SOURCE runs under, which is the group the replica
    // inherits — one RDS provides itself (the source names none) and one the account created —
    // and in the IOPS the source's storage was provisioned with, which the replica inherits with
    // it: the baseline of the storage type, and a value the request named.
    let rows: &[ReplicaRow] = &[
        ReplicaRow {
            case: "a replica inheriting the default option group of its source's version",
            source: "emu-replica-opt-default",
            replica: "emu-replica-opt-default-rep",
            // No `Iops` named, so the storage type's own baseline is what it delivers.
            iops: GP3_BASELINE_IOPS,
            extra: vec![
                ("EngineVersion", "8.0.40".to_string()),
                ("StorageType", "gp3".to_string()),
            ],
        },
        ReplicaRow {
            case: "a replica inheriting an option group the account created",
            source: "emu-replica-opt-named",
            replica: "emu-replica-opt-named-rep",
            iops: 4000,
            extra: vec![
                ("EngineVersion", "8.0.40".to_string()),
                ("OptionGroupName", group.to_string()),
                ("StorageType", "gp3".to_string()),
                ("Iops", "4000".to_string()),
            ],
        },
    ];
    for ReplicaRow {
        case,
        source,
        replica,
        iops: expected_iops,
        extra,
    } in rows
    {
        create_source(&router, case, source, "mysql", extra).await;
        let available = poll_instance_until(&router, case, source, "available").await;
        let (inherited, status) = membership(case, "the available source", &available);
        assert_eq!(
            status, IN_SYNC,
            "case {case:?}: the source's own attachment settled before the replica existed, got \
             {status:?}"
        );

        let created = the_instance(
            case,
            &expect_ok(
                case,
                call(
                    &router,
                    "CreateDBInstanceReadReplica",
                    &[
                        ("DBInstanceIdentifier", (*replica).to_string()),
                        ("SourceDBInstanceIdentifier", (*source).to_string()),
                    ],
                )
                .await,
            ),
        );
        let (group_of_replica, status) = membership(case, "the create replica envelope", &created);
        assert_eq!(
            group_of_replica, inherited,
            "case {case:?}: a replica runs under the group it inherits, got {group_of_replica:?}"
        );
        assert_eq!(
            status, PENDING_APPLY,
            "case {case:?}: the call that provisions the replica must report the attachment as \
             {PENDING_APPLY:?}, got {status:?}"
        );
        // The IOPS the replica's storage delivers, which a client sizes its I/O by: the value
        // the source's storage was provisioned with, or the baseline of its storage type.
        let iops = optional_text(&created, "Iops").unwrap_or_else(|| {
            panic!(
                "case {case:?}: the replica must report the IOPS its storage delivers, got {created}"
            )
        });
        assert_eq!(
            iops.parse::<i32>().ok(),
            Some(*expected_iops),
            "case {case:?}: expected the IOPS of the replica's storage, got {iops:?}"
        );

        let settled = poll_instance_until(&router, case, replica, "available").await;
        let (_, status) = membership(case, "the settled replica", &settled);
        assert_eq!(
            status, IN_SYNC,
            "case {case:?}: the attachment the create owed is applied by the time anything reads \
             the replica, got {status:?}"
        );
        assert_eq!(
            optional_text(&settled, "Iops"),
            Some(iops),
            "case {case:?}: the replica must read back the IOPS its create published, got \
             {settled}"
        );
    }
}
