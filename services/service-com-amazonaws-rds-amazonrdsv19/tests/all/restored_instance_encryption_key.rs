// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `KmsKeyId` on the two INSTANCE restores — `RestoreDBInstanceFromDBSnapshot`
//! and `RestoreDBInstanceToPointInTime` — the member the model update added to both of them.
//!
//! The rule under test: a restore encrypts the instance it brings up under the key the request
//! NAMES — "if you specify a value for the `KmsKeyId` parameter, Amazon RDS encrypts the restored
//! DB instance with the specified KMS key", which covers encrypting a restore of an unencrypted
//! source — and reports that key by its own ARN whichever of the four spellings the member admits
//! the request carried ("the key ARN, key ID, alias ARN, or alias name for the KMS key"). A
//! request that names NO key follows the source: "if the DB snapshot [...] is encrypted, then
//! Amazon RDS encrypts the restored DB instance with the KMS key that was used to encrypt the DB
//! snapshot[; if it] isn't encrypted, then the restored DB instance isn't encrypted". And because
//! a key cannot encrypt anything unless KMS resolves it and reports it enabled, a key this
//! account holds nothing under, and a key it holds disabled, are both the modelled
//! `KMSKeyNotAccessibleFault` (HTTP 400, `Error/Type` `Sender`) — answered before anything is
//! stored, so a refused restore brings up no instance, exactly as the creates of an instance and
//! the cluster-level restores already answer it.
//!
//! The tables below span what the rule generalises over: both restore doors, all four spellings
//! the member accepts for a key KMS holds ENABLED, the request that names no key at all, and the
//! two halves of the one fault (a reference KMS resolves to nothing, in three of its spellings,
//! and a key KMS holds but has disabled).
//!
//! Every call goes over the wire as a real awsQuery form POST, and KMS is mounted beside this
//! service on ONE engine exactly as the assembled router mounts them, so every key named here is
//! resolved against the service that OWNS the answer. The keys are created per run through KMS's
//! own `CreateKey`, so no key identifier is restated in this file.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instance_engine_endpoint::{DATABASE, MASTER_PASSWORD, MASTER_USER};
use crate::db_instances::{call, expect_error, expect_ok, optional_text, text, REGION};
use crate::lifecycle_poll_loops::poll_until;
use crate::rds_s3_integration::{emulator, kms};

/// The canonical account id every generated emulator presents.
const ACCOUNT: &str = "000000000000";

/// The unencrypted source every restore below reads, and the snapshot taken of it.
const SOURCE: &str = "emu-restore-key-source";
const SNAPSHOT: &str = "emu-restore-key-snap";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// The query parameters of one call, owned so a table row can hold them.
type Params = Vec<(&'static str, String)>;

/// The sentence a restore answers `KMSKeyNotAccessibleFault` with, spelled out here so the
/// wording is pinned by the test rather than by the code under test.
fn key_not_accessible(key_id: &str) -> String {
    format!(
        "The specified KMS key [{key_id}] does not exist, is not enabled or you do not have \
         permissions to access it."
    )
}

/// The ARN form of a key of this account and Region.
fn key_arn(key_id: &str) -> String {
    format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/{key_id}")
}

/// The ARN form of an alias of this account and Region.
fn alias_arn(alias_name: &str) -> String {
    format!("arn:aws:kms:{REGION}:{ACCOUNT}:{alias_name}")
}

/// One key this emulator's own KMS holds, reported by its key id.
async fn created_key(router: &MultiServiceRouter, description: &str) -> String {
    kms(router)
        .create_key()
        .description(description)
        .send()
        .await
        .expect("the emulated KMS creates the key")
        .key_metadata()
        .map(|metadata| metadata.key_id().to_string())
        .expect("the created key reports its id")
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

/// The fixture every table runs against: the router, the unencrypted source and its snapshot,
/// and the two keys KMS really holds — one enabled, one disabled.
struct Fixture {
    router: MultiServiceRouter,
    enabled_key: String,
    disabled_key: String,
}

/// The alias the alias-form rows name the ENABLED key by.
const ENABLED_KEY_ALIAS: &str = "alias/emu-restore-key-enabled";

/// Stand the fixture up: an UNENCRYPTED source instance (so a row that names a key proves the
/// documented "encrypt a DB instance that you restore from an unencrypted DB snapshot"), a
/// snapshot of it, and the keys the rows name.
async fn fixture() -> Fixture {
    let (router, _engine) = emulator();
    expect_ok(
        "the source every restore reads",
        call(
            &router,
            "CreateDBInstance",
            &params![
                "DBInstanceIdentifier" => SOURCE,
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
    instance_until(
        &router,
        "the source every restore reads",
        "the source instance",
        SOURCE,
        |body| text(body, "DBInstanceStatus") == "available",
    )
    .await;
    expect_ok(
        "the snapshot the restores read",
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
        "the snapshot the restores read",
        "the snapshot",
        || call(&router, "DescribeDBSnapshots", &read_snapshot),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;

    let enabled_key = created_key(&router, "the key this account holds enabled").await;
    let disabled_key = created_key(&router, "the key this account disabled").await;
    kms(&router)
        .create_alias()
        .alias_name(ENABLED_KEY_ALIAS)
        .target_key_id(&enabled_key)
        .send()
        .await
        .expect("the emulated KMS creates the alias for that key");
    kms(&router)
        .disable_key()
        .key_id(&disabled_key)
        .send()
        .await
        .expect("the emulated KMS disables the key");
    Fixture {
        router,
        enabled_key,
        disabled_key,
    }
}

/// The members that name a restore FROM THE SNAPSHOT into `identifier`.
fn from_snapshot(identifier: &str) -> Params {
    params![
        "DBInstanceIdentifier" => identifier,
        "DBSnapshotIdentifier" => SNAPSHOT,
    ]
    .to_vec()
}

/// The members that name a POINT-IN-TIME restore of the source into `identifier`.
fn to_point_in_time(identifier: &str) -> Params {
    params![
        "SourceDBInstanceIdentifier" => SOURCE,
        "TargetDBInstanceIdentifier" => identifier,
        "UseLatestRestorableTime" => true,
    ]
    .to_vec()
}

/// `base` with `KmsKeyId` named as `key_id`, where the row names one.
fn with_key(base: Params, key_id: Option<&str>) -> Params {
    let mut request = base;
    if let Some(key_id) = key_id {
        request.push(("KmsKeyId", key_id.to_string()));
    }
    request
}

/// Rule at the restore from a DB snapshot: the instance it brings up is encrypted under the key
/// the request named, reported by that key's own ARN whichever spelling named it — and a request
/// that names none follows the snapshot, which here is unencrypted.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restore_from_a_snapshot_is_encrypted_under_the_key_the_request_names() {
    let fixture = fixture().await;
    let expected_arn = key_arn(&fixture.enabled_key);
    // Each row: the case, the identifier it restores into, and the spelling it names the one
    // enabled key by — all four the member accepts, plus the row that names no key at all.
    let rows: Vec<(&str, &str, Option<String>)> = vec![
        (
            "a bare key id",
            "emu-restore-key-id",
            Some(fixture.enabled_key.clone()),
        ),
        (
            "a key ARN",
            "emu-restore-key-arn",
            Some(key_arn(&fixture.enabled_key)),
        ),
        (
            "an alias name",
            "emu-restore-key-alias",
            Some(ENABLED_KEY_ALIAS.to_string()),
        ),
        (
            "an alias ARN",
            "emu-restore-key-alias-arn",
            Some(alias_arn(ENABLED_KEY_ALIAS)),
        ),
        ("no key at all", "emu-restore-key-none", None),
    ];
    for (case, identifier, key_id) in rows {
        let request = with_key(from_snapshot(identifier), key_id.as_deref());
        expect_ok(
            case,
            call(
                &fixture.router,
                "RestoreDBInstanceFromDBSnapshot",
                &request,
            )
            .await,
        );
        let described = instance_until(
            &fixture.router,
            case,
            "the restored instance",
            identifier,
            |body| text(body, "DBInstanceStatus") == "available",
        )
        .await;
        let (expected_encrypted, expected_key) = match &key_id {
            // Named a key: the restore is encrypted under it even though the snapshot is not.
            Some(_) => ("true", Some(expected_arn.as_str())),
            // Named none: the snapshot is unencrypted, so the restore is too, and no key
            // encrypts it.
            None => ("false", None),
        };
        let encrypted = text(&described, "StorageEncrypted");
        assert_eq!(
            encrypted, expected_encrypted,
            "case {case:?}: expected StorageEncrypted {expected_encrypted:?}, got \
             {encrypted:?} in {described}"
        );
        let reported = optional_text(&described, "KmsKeyId");
        assert_eq!(
            reported.as_deref(),
            expected_key,
            "case {case:?}: expected KmsKeyId {expected_key:?}, got {reported:?} in {described}"
        );
    }
}

/// The same rule at the point-in-time restore, which inherits its encryption from the SOURCE
/// instance rather than from a snapshot.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_point_in_time_restore_is_encrypted_under_the_key_the_request_names() {
    let fixture = fixture().await;
    // A point-in-time restore reads the recovery point the source PUBLISHES, so this test waits
    // for that point to reach an instant it recorded — the condition, read again until it holds
    // — rather than for a span to pass.
    let recorded = ::aws_smithy_types::DateTime::from(std::time::SystemTime::now());
    instance_until(
        &fixture.router,
        "the recovery point the restore reads",
        "the published recovery point",
        SOURCE,
        |body| {
            optional_text(body, "LatestRestorableTime")
                .and_then(|published| {
                    ::aws_smithy_types::DateTime::from_str(
                        &published,
                        ::aws_smithy_types::date_time::Format::DateTime,
                    )
                    .ok()
                })
                // The published point advances in whole-second steps, so it covers the recorded
                // instant once it has passed the second that instant fell in.
                .is_some_and(|published| published.secs() > recorded.secs())
        },
    )
    .await;
    let expected_arn = key_arn(&fixture.enabled_key);
    let rows: Vec<(&str, &str, Option<String>)> = vec![
        (
            "a key ARN",
            "emu-restore-pitr-key-arn",
            Some(expected_arn.clone()),
        ),
        (
            "an alias name",
            "emu-restore-pitr-key-alias",
            Some(ENABLED_KEY_ALIAS.to_string()),
        ),
        ("no key at all", "emu-restore-pitr-key-none", None),
    ];
    for (case, identifier, key_id) in rows {
        let request = with_key(to_point_in_time(identifier), key_id.as_deref());
        expect_ok(
            case,
            call(
                &fixture.router,
                "RestoreDBInstanceToPointInTime",
                &request,
            )
            .await,
        );
        let described = instance_until(
            &fixture.router,
            case,
            "the restored instance",
            identifier,
            |body| text(body, "DBInstanceStatus") == "available",
        )
        .await;
        let (expected_encrypted, expected_key) = match &key_id {
            Some(_) => ("true", Some(expected_arn.as_str())),
            None => ("false", None),
        };
        let encrypted = text(&described, "StorageEncrypted");
        assert_eq!(
            encrypted, expected_encrypted,
            "case {case:?}: expected StorageEncrypted {expected_encrypted:?}, got \
             {encrypted:?} in {described}"
        );
        let reported = optional_text(&described, "KmsKeyId");
        assert_eq!(
            reported.as_deref(),
            expected_key,
            "case {case:?}: expected KmsKeyId {expected_key:?}, got {reported:?} in {described}"
        );
    }
}

/// Rule at both doors: a key KMS will not encrypt under is the modelled fault, and the refused
/// restore brings up no instance at all.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restore_under_a_key_that_cannot_encrypt_is_refused_and_restores_nothing() {
    let fixture = fixture().await;
    // Each key row: the case and the reference the request names — the three spellings that
    // resolve to no key of this account, and the key KMS HOLDS but has disabled, by its id and
    // by its ARN.
    let keys: Vec<(String, String)> = vec![
        (
            "a key ARN KMS holds nothing under".to_string(),
            key_arn("11111111-2222-3333-4444-555555555555"),
        ),
        (
            "a bare key id KMS holds nothing under".to_string(),
            "22222222-3333-4444-5555-666666666666".to_string(),
        ),
        (
            "an alias this account holds no key under".to_string(),
            "alias/emu-restore-key-absent".to_string(),
        ),
        (
            "a disabled key named by its id".to_string(),
            fixture.disabled_key.clone(),
        ),
        (
            "a disabled key named by its ARN".to_string(),
            key_arn(&fixture.disabled_key),
        ),
    ];
    for (index, (key_case, key_id)) in keys.iter().enumerate() {
        for (door, action) in [
            ("a restore from the snapshot", "RestoreDBInstanceFromDBSnapshot"),
            (
                "a point-in-time restore",
                "RestoreDBInstanceToPointInTime",
            ),
        ] {
            let case = format!("{door} naming {key_case}");
            let identifier = format!(
                "emu-restore-badkey-{index}-{}",
                if action.ends_with("Snapshot") {
                    "snap"
                } else {
                    "pitr"
                }
            );
            let base = if action.ends_with("Snapshot") {
                from_snapshot(&identifier)
            } else {
                to_point_in_time(&identifier)
            };
            let refused = expect_error(
                &case,
                call(&fixture.router, action, &with_key(base, Some(key_id))).await,
                400,
                "KMSKeyNotAccessibleFault",
            );
            // The sentence echoes the reference exactly as the request SPELLED it, never the
            // key it would have resolved to.
            let reported = text(&refused, "Message");
            let expected = key_not_accessible(key_id);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the refusal {expected:?}, got {reported:?}"
            );
            let kind = text(&refused, "Type");
            assert_eq!(
                kind, "Sender",
                "case {case:?}: expected a Sender fault, got {kind:?} in {refused}"
            );
            let (status, body) = call(
                &fixture.router,
                "DescribeDBInstances",
                &params!["DBInstanceIdentifier" => identifier],
            )
            .await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected the refused restore to have stored no instance, got \
                 HTTP {status} with body {body}"
            );
        }
    }
}
