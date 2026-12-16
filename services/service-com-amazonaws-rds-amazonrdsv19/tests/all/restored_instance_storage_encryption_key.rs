// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the KMS key a RESTORED DB instance's storage is encrypted under.
//!
//! The rule under test: a restore that NAMES a `KmsKeyId` encrypts the restored DB instance
//! under that key — "If you specify a value for the `KmsKeyId` parameter, Amazon RDS encrypts
//! the restored DB instance with the specified KMS key", which both encrypts a restore of an
//! unencrypted source and re-encrypts an encrypted one under a different key
//! (`smithy_query(query="doc",shape="RestoreDBInstanceFromDBSnapshotMessage",member="KmsKeyId")`)
//! — while a restore that names none follows the source: encrypted under the source's own key
//! where the source is encrypted, and not encrypted at all where it isn't. The identifier the
//! restored instance REPORTS is the key's own ARN, whichever of the four spellings the member
//! admits ("the key ARN, key ID, alias ARN, or alias name for the KMS key") the request named
//! it by, exactly as a create reports it. A key KMS will not encrypt under is the modelled
//! `KMSKeyNotAccessibleFault` (HTTP 400, `Error/Type` `Sender`), and that restore creates
//! nothing.
//!
//! Asserted over a TABLE spanning what the rule generalises over: BOTH restores of a DB
//! instance that take a key (`RestoreDBInstanceFromDBSnapshot`, reading a snapshot, and
//! `RestoreDBInstanceToPointInTime`, reading a source instance's own continuous backup),
//! crossed with whether the source is encrypted, whether the request names a key, and which of
//! the four spellings it names it by — read BOTH through the restore's own answer and through
//! the `DescribeDBInstances` read-back, so the key is a fact of the stored instance rather
//! than of the envelope the restore happened to build.
//!
//! Every call goes over the wire as a real awsQuery form POST, and KMS is mounted beside this
//! service on ONE engine exactly as the assembled router mounts them, so the key each row
//! names is resolved against the service that OWNS it. Every wait is a poll for the CONDITION
//! the next call needs, never a sleep.

use service_com_amazonaws_rds_amazonrdsv19::state::RECOVERY_POINT_INTERVAL;
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instance_storage_encryption_key::{
    account_rds_key_arn, assert_storage_key, customer_key, CustomerKey, ExpectedKey,
};
use crate::db_instances::{
    call, expect_error, expect_ok, optional_text, subtrees, text, the_instance,
};
use crate::lifecycle_poll_loops::poll_until;
use crate::rds_s3_integration::emulator;

/// The instance class every source below is ordered with, which both engine families in the
/// table are offered with.
const CLASS: &str = "db.t3.medium";

/// Which restore one row drives: the two restores of a DB INSTANCE that take a `KmsKeyId`.
#[derive(Clone, Copy, Debug)]
enum Restore {
    /// `RestoreDBInstanceFromDBSnapshot` — the data a DB snapshot holds.
    FromSnapshot,
    /// `RestoreDBInstanceToPointInTime` — the source instance's own continuous backup.
    ToPointInTime,
}

impl Restore {
    /// The `Action` this restore is called as.
    fn action(self) -> &'static str {
        match self {
            Self::FromSnapshot => "RestoreDBInstanceFromDBSnapshot",
            Self::ToPointInTime => "RestoreDBInstanceToPointInTime",
        }
    }

    /// The members that name the SOURCE this restore reads and the instance it creates — the
    /// two operations address both differently.
    fn addressing(self, source: &Source, target: &str) -> Vec<(&'static str, String)> {
        match self {
            Self::FromSnapshot => vec![
                ("DBInstanceIdentifier", target.to_string()),
                ("DBSnapshotIdentifier", source.snapshot.clone()),
            ],
            Self::ToPointInTime => vec![
                ("TargetDBInstanceIdentifier", target.to_string()),
                ("SourceDBInstanceIdentifier", source.instance.clone()),
                ("UseLatestRestorableTime", "true".to_string()),
            ],
        }
    }
}

/// A source a row restores from: the instance, and the snapshot taken of it.
struct Source {
    instance: String,
    snapshot: String,
}

/// One row: which restore, which source, the key the request names, and what the restored
/// instance must report.
struct Row {
    case: String,
    restore: Restore,
    /// Whether this row restores from the ENCRYPTED source.
    from_encrypted: bool,
    /// The `KmsKeyId` the request names, in the spelling it names it by.
    named: Option<String>,
    /// `StorageEncrypted` as the restored instance must report it.
    encrypted: bool,
    expected: ExpectedKey,
}

/// The rows, over both restores: whether the source is encrypted, whether a key is named, and
/// which of the four spellings the member admits names it. Every row that names a key names
/// the SAME key, so the expectation for each of them is the one ARN that key publishes.
fn rows(key: &CustomerKey) -> Vec<Row> {
    let mut rows = Vec::new();
    for restore in [Restore::FromSnapshot, Restore::ToPointInTime] {
        let named = |case: &str, from_encrypted: bool, value: &str| Row {
            case: format!("{} of {case}", restore.action()),
            restore,
            from_encrypted,
            named: Some(value.to_string()),
            encrypted: true,
            expected: ExpectedKey::Named(key.key_arn.clone()),
        };
        rows.extend([
            Row {
                case: format!("{} of an unencrypted source naming no key", restore.action()),
                restore,
                from_encrypted: false,
                named: None,
                encrypted: false,
                expected: ExpectedKey::NoKey,
            },
            Row {
                case: format!("{} of an encrypted source naming no key", restore.action()),
                restore,
                from_encrypted: true,
                named: None,
                encrypted: true,
                expected: ExpectedKey::AccountDefault,
            },
            named(
                "an unencrypted source naming a key by its key id",
                false,
                &key.key_id,
            ),
            named(
                "an unencrypted source naming that key by an alias ARN",
                false,
                &key.alias_arn,
            ),
            named(
                "an encrypted source re-encrypted under a key named by its ARN",
                true,
                &key.key_arn,
            ),
            named(
                "an encrypted source re-encrypted under a key named by an alias name",
                true,
                &key.alias_name,
            ),
        ]);
    }
    rows
}

/// `DescribeDBInstances` for one identifier, answering the `<DBInstance>` the store holds.
async fn describe(router: &MultiServiceRouter, case: &str, identifier: &str) -> String {
    let params = [("DBInstanceIdentifier", identifier.to_string())];
    let body = expect_ok(case, call(router, "DescribeDBInstances", &params).await);
    the_instance(case, &body)
}

/// Create one source instance and poll until it reports `available` — the CONDITION the
/// snapshot and the restore below need, which the service's own clock brings about.
async fn source_instance(
    router: &MultiServiceRouter,
    identifier: &str,
    engine: &str,
    encrypted: bool,
) {
    let mut params: Vec<(&str, String)> = vec![
        ("DBInstanceIdentifier", identifier.to_string()),
        ("Engine", engine.to_string()),
        ("DBInstanceClass", CLASS.to_string()),
    ];
    if encrypted {
        params.push(("StorageEncrypted", "true".to_string()));
    }
    expect_ok(identifier, call(router, "CreateDBInstance", &params).await);
    let read = [("DBInstanceIdentifier", identifier.to_string())];
    poll_until(
        identifier,
        &format!("{identifier} reaching available"),
        || call(router, "DescribeDBInstances", &read),
        |status, body| {
            status == 200
                && subtrees(body, "DBInstance").first().is_some_and(|instance| {
                    optional_text(instance, "DBInstanceStatus").as_deref() == Some("available")
                })
        },
    )
    .await;
}

/// The instant `member` of an envelope carries, as the wire renders a timestamp.
fn instant_of(instance: &str, member: &str) -> Option<::aws_smithy_types::DateTime> {
    let rendered = optional_text(instance, member)?;
    ::aws_smithy_types::DateTime::from_str(
        &rendered,
        ::aws_smithy_types::date_time::Format::DateTime,
    )
    .ok()
}

/// Poll until the instance's PUBLISHED recovery point covers the backup it took when it came
/// up, which is what a point-in-time restore of it reads: `LatestRestorableTime` advances with
/// the clock in steps of [`RECOVERY_POINT_INTERVAL`], so a restore right after a create would
/// name an instant the published point has not reached. The CONDITION is read again until it
/// holds, never waited out for a span.
async fn restorable_point_covers_the_create(router: &MultiServiceRouter, identifier: &str) {
    let step = i64::try_from(RECOVERY_POINT_INTERVAL.as_secs()).unwrap_or(i64::MAX);
    let read = [("DBInstanceIdentifier", identifier.to_string())];
    poll_until(
        identifier,
        &format!("{identifier} publishing a recovery point past its creation"),
        || call(router, "DescribeDBInstances", &read),
        |status, body| {
            status == 200
                && subtrees(body, "DBInstance").first().is_some_and(|instance| {
                    match (
                        instant_of(instance, "LatestRestorableTime"),
                        instant_of(instance, "InstanceCreateTime"),
                    ) {
                        (Some(latest), Some(created)) => {
                            latest.secs() >= created.secs().saturating_add(step)
                        }
                        _ => false,
                    }
                })
        },
    )
    .await;
}

/// Take the snapshot one row restores from and poll until it is `available`: only an available
/// snapshot can be restored, and it becomes available on its own.
async fn source_snapshot(router: &MultiServiceRouter, instance: &str, snapshot: &str) {
    expect_ok(
        snapshot,
        call(
            router,
            "CreateDBSnapshot",
            &[
                ("DBInstanceIdentifier", instance),
                ("DBSnapshotIdentifier", snapshot),
            ],
        )
        .await,
    );
    let read = [("DBSnapshotIdentifier", snapshot.to_string())];
    poll_until(
        snapshot,
        &format!("{snapshot} reaching available"),
        || call(router, "DescribeDBSnapshots", &read),
        |status, body| {
            status == 200
                && subtrees(body, "DBSnapshot").first().is_some_and(|taken| {
                    optional_text(taken, "Status").as_deref() == Some("available")
                })
        },
    )
    .await;
}

/// The two sources every row reads — one unencrypted, one encrypted under the account's own
/// default key — each with the snapshot taken of it.
async fn sources(router: &MultiServiceRouter) -> (Source, Source) {
    let plain = Source {
        instance: "emu-restore-key-plain".to_string(),
        snapshot: "emu-restore-key-plain-snap".to_string(),
    };
    let encrypted = Source {
        instance: "emu-restore-key-crypt".to_string(),
        snapshot: "emu-restore-key-crypt-snap".to_string(),
    };
    source_instance(router, &plain.instance, "mysql", false).await;
    source_instance(router, &encrypted.instance, "postgres", true).await;
    source_snapshot(router, &plain.instance, &plain.snapshot).await;
    source_snapshot(router, &encrypted.instance, &encrypted.snapshot).await;
    (plain, encrypted)
}

#[tokio::test]
async fn a_restored_db_instance_is_encrypted_under_the_key_the_restore_names() {
    let (router, _engine) = emulator();
    let key = customer_key(&router).await;
    let account_default = account_rds_key_arn(&router).await;
    let (plain, encrypted) = sources(&router).await;
    // The point-in-time rows read the source's own continuous backup, so each source has to
    // publish a recovery point that covers it first.
    restorable_point_covers_the_create(&router, &plain.instance).await;
    restorable_point_covers_the_create(&router, &encrypted.instance).await;

    // The encrypted source really is encrypted under the account's default key, so a row that
    // names no key has something to carry over and a row that names one has something to
    // re-encrypt away from.
    let source_envelope = describe(&router, "the encrypted source", &encrypted.instance).await;
    assert_storage_key(
        "the encrypted source",
        "DescribeDBInstances",
        &source_envelope,
        true,
        &ExpectedKey::AccountDefault,
        &account_default,
    );

    for (index, row) in rows(&key).into_iter().enumerate() {
        let source = if row.from_encrypted {
            &encrypted
        } else {
            &plain
        };
        let target = format!("emu-restored-key-{index}");
        let mut params = row.restore.addressing(source, &target);
        if let Some(named) = &row.named {
            params.push(("KmsKeyId", named.clone()));
        }
        let body = expect_ok(&row.case, call(&router, row.restore.action(), &params).await);
        assert_storage_key(
            &row.case,
            row.restore.action(),
            &the_instance(&row.case, &body),
            row.encrypted,
            &row.expected,
            &account_default,
        );

        // Read back through the describe: the key is a fact of the STORED instance.
        let described = describe(&router, &row.case, &target).await;
        assert_storage_key(
            &row.case,
            "DescribeDBInstances",
            &described,
            row.encrypted,
            &row.expected,
            &account_default,
        );
    }
}

/// RULE: a restore naming a key KMS will not encrypt under is refused with the modelled
/// `KMSKeyNotAccessibleFault`, worded around the reference exactly as the request spelled it,
/// and restores nothing — the same fault, with the same sentence, a create of a DB instance
/// answers.
#[tokio::test]
async fn a_restore_naming_a_key_kms_reaches_nothing_through_is_refused_and_restores_nothing() {
    let (router, _engine) = emulator();
    let (plain, _encrypted) = sources(&router).await;

    // References of each kind KMS answers nothing usable for: an alias of this account that
    // points at no key, a key ARN of this Region naming a key KMS does not hold, and a value
    // that is none of the four forms the member documents at all.
    let references = [
        ("an alias pointing at no key", "alias/emu-restore-absent-key"),
        (
            "a key ARN naming no key of this account",
            "arn:aws:kms:us-west-2:000000000000:key/11111111-2222-3333-4444-555555555555",
        ),
        (
            "a value of no documented key-reference form",
            "zzzzzzzz-zzzz-zzzz-zzzz-zzzzzzzzzzzz",
        ),
    ];

    for (index, (what, reference)) in references.into_iter().enumerate() {
        for (which, restore) in [Restore::FromSnapshot, Restore::ToPointInTime]
            .into_iter()
            .enumerate()
        {
            let case = format!("{} naming {what}", restore.action());
            let target = format!("emu-restore-refused-{index}-{which}");
            let mut params = restore.addressing(&plain, &target);
            params.push(("KmsKeyId", reference.to_string()));
            let body = expect_error(
                &case,
                call(&router, restore.action(), &params).await,
                400,
                "KMSKeyNotAccessibleFault",
            );
            let kind = text(&body, "Type");
            assert_eq!(
                kind, "Sender",
                "case {case:?}: expected a Sender fault, got {kind:?} in {body}"
            );
            let message = text(&body, "Message");
            assert_eq!(
                message,
                format!(
                    "The specified KMS key [{reference}] does not exist, is not enabled or you \
                     do not have permissions to access it."
                ),
                "case {case:?}: expected the refusal to name the reference the request \
                 spelled, got {message:?}"
            );

            // And nothing was restored: the identifier the refused call named holds no
            // instance at all.
            let read = [("DBInstanceIdentifier", target.clone())];
            expect_error(
                &case,
                call(&router, "DescribeDBInstances", &read).await,
                404,
                "DBInstanceNotFound",
            );
        }
    }
}
