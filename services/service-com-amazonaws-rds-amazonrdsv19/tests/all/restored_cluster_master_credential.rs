// SPDX-License-Identifier: CC0-1.0

//! The master CREDENTIAL a restored DB cluster's login is verified against.
//!
//! RULE: a call that creates a DB cluster carrying a master USER establishes the password that
//! user's login is verified against — either the one the request carries (`MasterUserPassword`)
//! or the one Amazon RDS generates and keeps in Amazon Web Services Secrets Manager for a
//! request that asked it to (`ManageMasterUserPassword`: "the master user password is managed by
//! RDS in Amazon Web Services Secrets Manager", and "can't manage the master user password with
//! Amazon Web Services Secrets Manager if MasterUserPassword is specified"). A request that
//! carries NEITHER names a login no password could ever authenticate, so it is refused
//! `InvalidParameterValue` with the sentence Amazon RDS answers a parameter it was not given —
//! "The parameter MasterUserPassword must be provided and must not be blank." — and nothing is
//! created; a request that carries BOTH is the documented conflict, refused in its own sentence.
//!
//! `RestoreDBClusterFromS3` is where the rule bites hardest, because `MasterUsername` is a
//! required member of that request: the restored cluster always has a login, and the cluster's
//! own engine endpoint is opened for it, so a restore admitted without a password would publish
//! a database endpoint for a user with no credential at all.
//!
//! The rows differ along what the rule generalises over: which of the two members the request
//! carries (the password, the management flag, both, neither) and, for the accepted rows, that
//! the cluster really is there afterwards, read back through `DescribeDBClusters`.
//!
//! Amazon S3 and IAM are mounted beside this service on ONE engine, exactly as the assembled
//! router mounts them, so the backup the restore reads and the role it acts under are what
//! those services really hold.

use std::sync::Arc;

use crate::db_instances::{call, expect_error, expect_ok, text, REGION};
use crate::rds_s3_integration::{create_bucket, put_object, role};
use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

/// The master user every restore below names, and the password the rows that carry one send —
/// test credentials, and the only place in this suite they appear.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-99";

/// The service principal an ingestion role trusts: Amazon RDS acts under it.
const RDS_PRINCIPAL: &str = "rds.amazonaws.com";

/// The bytes the staged backup file carries — a backup is binary and nothing here reads it, so
/// the content only has to be non-empty.
const BACKUP_BYTES: &[u8] = b"percona-xtrabackup-emulated-payload";

/// The bucket and the ingestion role every row below shares.
const BUCKET: &str = "emu-restore-credential-bucket";
const ROLE_NAME: &str = "emu-restore-credential-ingest";

/// The sentence Amazon RDS answers a master password it was not given, spelled out here so the
/// wording is pinned by the test rather than by the code under test.
fn must_be_provided(member: &str) -> String {
    format!("The parameter {member} must be provided and must not be blank.")
}

/// One row: the case, the identifier the restore names, and the credential members it carries
/// beside the required ones.
type Row = (&'static str, &'static str, Vec<(&'static str, &'static str)>);

/// `RestoreDBClusterFromS3` with every required member, plus `extra`.
fn restore_params(identifier: &str, extra: &[(&'static str, &'static str)]) -> Vec<(String, String)> {
    let mut full: Vec<(String, String)> = vec![
        ("DBClusterIdentifier".to_string(), identifier.to_string()),
        ("Engine".to_string(), st::S3_RESTORE_CLUSTER.engine.to_string()),
        ("MasterUsername".to_string(), MASTER_USER.to_string()),
        (
            "SourceEngine".to_string(),
            st::S3_RESTORE_CLUSTER.source_engine.to_string(),
        ),
        ("SourceEngineVersion".to_string(), "8.0.28".to_string()),
        ("S3BucketName".to_string(), BUCKET.to_string()),
        (
            "S3IngestionRoleArn".to_string(),
            format!("arn:aws:iam::000000000000:role/{ROLE_NAME}"),
        ),
    ];
    for (member, value) in extra {
        full.push(((*member).to_string(), (*value).to_string()));
    }
    full
}

/// A router carrying this service plus the four a restore of this shape resolves against —
/// Amazon S3 (the source bucket and its backup), IAM (the ingestion role), Secrets Manager (the
/// secret a managed master password is kept in) and KMS (the key that secret is encrypted
/// under) — all over ONE shared engine, exactly as the assembled router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Verifying signatures is the emulator's concern, not this service's; these tests sign
    // nothing, so the check is off and the scope header is read for routing only.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_rds_amazonrdsv19::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_kms_trentservice::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// Stand the shared fixture up: the bucket holding one backup file, and the ingestion role the
/// restore reads it as.
async fn fixture() -> MultiServiceRouter {
    let router = emulator();
    create_bucket(&router, BUCKET, REGION).await;
    put_object(&router, BUCKET, "xtrabackup_info", BACKUP_BYTES.to_vec()).await;
    role(
        &router,
        ROLE_NAME,
        RDS_PRINCIPAL,
        Some(
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":["s3:ListBucket","s3:GetObject"],"Resource":"*"}]}"#
                .to_string(),
        ),
    )
    .await;
    router
}

/// Whether this Region holds a DB cluster under `identifier` at all.
async fn is_recorded(router: &MultiServiceRouter, identifier: &str) -> bool {
    let (status, _body) = call(
        router,
        "DescribeDBClusters",
        &[("DBClusterIdentifier", identifier)],
    )
    .await;
    status == 200
}

#[tokio::test]
async fn a_restore_with_no_master_credential_at_all_is_refused() {
    let router = fixture().await;
    // The two shapes that establish NO password: the member left out, and the member sent empty
    // — neither gives the restored cluster's login anything to be verified against.
    let rows: [Row; 2] = [
        (
            "neither the password nor the management flag",
            "emu-restore-credential-absent",
            Vec::new(),
        ),
        (
            "the management flag explicitly off and no password",
            "emu-restore-credential-unmanaged",
            vec![("ManageMasterUserPassword", "false")],
        ),
    ];
    for (case, identifier, extra) in rows {
        let body = expect_error(
            case,
            call(
                &router,
                "RestoreDBClusterFromS3",
                &restore_params(identifier, &extra),
            )
            .await,
            400,
            "InvalidParameterValue",
        );
        let message = text(&body, "Message");
        let expected = must_be_provided("MasterUserPassword");
        assert_eq!(
            message, expected,
            "case {case:?}: expected the message {expected:?}, got {message:?} in {body}"
        );
        assert!(
            !is_recorded(&router, identifier).await,
            "case {case:?}: a refused restore must leave no cluster in the store"
        );
    }
}

#[tokio::test]
async fn a_restore_that_establishes_a_password_is_accepted() {
    let router = fixture().await;
    // Either member on its own establishes the credential: the password the request carries, or
    // the one Amazon RDS generates and manages for it.
    let rows: [Row; 2] = [
        (
            "the password the request carries",
            "emu-restore-credential-supplied",
            vec![("MasterUserPassword", MASTER_PASSWORD)],
        ),
        (
            "the password Amazon RDS manages",
            "emu-restore-credential-managed",
            vec![("ManageMasterUserPassword", "true")],
        ),
    ];
    for (case, identifier, extra) in rows {
        expect_ok(
            case,
            call(
                &router,
                "RestoreDBClusterFromS3",
                &restore_params(identifier, &extra),
            )
            .await,
        );
        assert!(
            is_recorded(&router, identifier).await,
            "case {case:?}: an accepted restore must leave the cluster in the store"
        );
    }
}

#[tokio::test]
async fn a_restore_carrying_both_is_the_documented_conflict() {
    let router = fixture().await;
    let case = "both the password and the management flag";
    let identifier = "emu-restore-credential-both";
    let body = expect_error(
        case,
        call(
            &router,
            "RestoreDBClusterFromS3",
            &restore_params(
                identifier,
                &[
                    ("MasterUserPassword", MASTER_PASSWORD),
                    ("ManageMasterUserPassword", "true"),
                ],
            ),
        )
        .await,
        400,
        "InvalidParameterValue",
    );
    let message = text(&body, "Message");
    let expected = st::manage_master_user_password_conflict_message("MasterUserPassword");
    assert_eq!(
        message, expected,
        "case {case:?}: expected the message {expected:?}, got {message:?} in {body}"
    );
    assert!(
        !is_recorded(&router, identifier).await,
        "case {case:?}: a refused restore must leave no cluster in the store"
    );
}
