// SPDX-License-Identifier: CC0-1.0

//! The documented snapshot-export-to-Amazon-S3 workflow, driven the way a client script
//! drives it: snapshot a DB instance, start the export ONCE, poll the task to its terminal
//! status, read the objects out of the destination bucket.
//!
//! The rule under test: **`StartExportTask` decides a snapshot export SYNCHRONOUSLY, on the
//! start call itself. A request whose source is an available snapshot of this Region, whose
//! `S3BucketName` names a bucket Amazon S3 holds here, whose `IamRoleArn` names a role IAM
//! holds that `export.rds.amazonaws.com` may assume and that carries the calls the export
//! makes on that destination ("include the following required actions ... s3:PutObject*
//! s3:GetObject* s3:ListBucket s3:DeleteObject* s3:GetBucketLocation",
//! `StartExportTask$IamRoleArn`), and whose `KmsKeyId` names a key AWS KMS holds and whose
//! policy authorizes that role, is ACCEPTED ON THE FIRST CALL — whatever FORM those grants
//! take — and records a task the client then polls through the progression
//! `ExportTask$Status` publishes to `COMPLETE`, with every object the export wrote under
//! `<S3Prefix>/<ExportTaskIdentifier>/`. The faults a client retries on —
//! `IamRoleNotFoundFault` (HTTP 404, `IamRoleNotFound`),
//! `IamRoleMissingPermissionsFault` (HTTP 400, `IamRoleMissingPermissions`) and
//! `KMSKeyNotAccessibleFault` (HTTP 400) — are answered only for a role or a key that
//! really is absent or unauthorized, so a correctly granted export never has to be
//! retried.**
//!
//! The rows span what the rule generalises over — the FORM a correct grant takes, which is
//! the axis a caller varies and the rule may not: where the role's permission policy lives
//! (inline, or attached as a managed policy), how its actions are written (the user guide's
//! wildcarded names, the same five calls spelled exactly, and a service-wide grant over
//! every Amazon S3 action and resource), what its trust document says (the export principal
//! alone, and a list of service principals narrowed by a `Condition` on the account the
//! export is performed for), the PATH IAM holds the role under (the account root, and
//! `/service-role/`), which of the spellings `KmsKeyId` publishes names the key ("the key
//! ARN, key ID, alias ARN, or alias name" — that member's own documentation), and whether
//! the request names an `S3Prefix` at all. Each accepted row is driven END TO END: the task
//! it records is read back through `DescribeExportTasks`, polled to the status it stopped
//! in, and the objects it delivered are listed through Amazon S3's own `ListObjectsV2`.
//!
//! Three CONTROLS keep the retried faults where they belong, so the table cannot pass
//! against a handler that accepts everything: a role whose trust document does not admit the
//! export principal, a role carrying no permission policy at all, and a key reference AWS
//! KMS holds nothing under. Their sentences come from the shared fixture module beside this
//! suite, which states each of them once for the whole target.
//!
//! What this suite does NOT own, and does not restate: the progression itself is
//! `export_progression_is_observable` and `export_progression_a_client_can_finish_reading`;
//! WHERE a grant lives (inline, attached, absent) crossed with WHICH destination is named is
//! `export_role_bucket_scope`; a value that resolves to no role at all is
//! `export_unresolved_role_refusals`; the destination's own policy is
//! `export_destination_access`; and what the exported objects CONTAIN is
//! `snapshot_export_user_tables` and `wire_seeded_snapshot_export`. The subject here is the
//! FIRST call: that a correct grant, in each form a caller may write it, needs no second
//! attempt — so every row walks the whole workflow its own grant form was accepted under,
//! which is the claim a client retry loop rests on and is not asserted per form anywhere
//! else.
//!
//! Every call goes over the wire as a real awsQuery form POST, with IAM, AWS KMS and Amazon
//! S3 mounted beside this service on ONE engine exactly as the assembled router mounts them,
//! so the role, its policies, the key and the destination are the ones those services really
//! hold. Nothing here sleeps: each wait is a poll loop over a reporting call.

use crate::db_instances::{call, expect_error, expect_ok, optional_text, text, texts, REGION};
use crate::lifecycle_poll_loops::poll_until;
use crate::rds_s3_integration::{
    available_instance, create_bucket, emulator, export_key_not_accessible_sentence,
    export_role_missing_permissions_sentence, export_role_not_found_sentence, export_role_policy,
    iam, kms, role_with_trust_document, s3,
};
use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

/// The canonical account id every generated emulator presents.
const ACCOUNT: &str = "000000000000";

/// The destination every export below writes to.
const BUCKET: &str = "emu-first-call-export";

/// The DB instance the exported snapshot is taken of, and the snapshot itself.
const INSTANCE: &str = "emu-first-call-source";
const SNAPSHOT: &str = "emu-first-call-snapshot";

/// The statuses an export task is still UNDER WAY in, as `ExportTask$Status` publishes them
/// ("CANCELED CANCELING COMPLETE FAILED IN_PROGRESS STARTING"): the two a task that has
/// neither stopped nor been asked to stop reports. AWS publishes these values, so they are
/// written out here rather than read from the crate under test.
const UNDER_WAY: [&str; 2] = ["STARTING", "IN_PROGRESS"];

/// The statuses an export task has STOPPED in, likewise written out here.
const STOPPED: [&str; 3] = ["CANCELED", "COMPLETE", "FAILED"];

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// How the role of one row is TRUSTED: what its `AssumeRolePolicyDocument` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trust {
    /// `sts:AssumeRole` granted to the export principal alone — the form the user guide's
    /// export role carries.
    ExportPrincipal,
    /// The same grant written over a LIST of service principals that includes the export
    /// one, narrowed by a `Condition` on the account the export is performed for: the
    /// confused-deputy form a console-created service role carries. A trust relationship
    /// that admits the principal is a trust relationship whatever else the statement names.
    SeveralPrincipalsConditioned,
    /// `sts:AssumeRole` granted to Amazon RDS's own principal only, which the export
    /// principal is not — the control.
    ServiceOnly,
}

/// WHERE the role of one row carries the calls the export makes, and HOW those calls are
/// written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grant {
    /// An inline policy carrying the user guide's export role policy: the wildcarded action
    /// names `IamRoleArn` lists, on the bucket and on the objects in it.
    InlineDocumented,
    /// An inline policy naming the same five calls EXACTLY, with no wildcard in any action
    /// name.
    InlineExactActions,
    /// An inline policy granting every Amazon S3 action on every resource — the broad grant
    /// a script written against one account carries.
    InlineEveryS3Action,
    /// The user guide's policy attached as a MANAGED policy instead of inline, whose document
    /// IAM reports through the policy's default version.
    AttachedManaged,
    /// No permission policy at all — the control.
    Nothing,
}

/// Which spelling of the one encryption key a row passes, as `KmsKeyId` publishes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    /// The bare key id AWS KMS minted.
    Id,
    /// The key's own ARN.
    Arn,
    /// The name of an alias pointed at that key.
    AliasName,
    /// A key id AWS KMS holds nothing under — the control.
    Absent,
}

/// What a row's start call must be answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The export is accepted on this first call and runs to `COMPLETE`.
    Accepted,
    /// The export is refused on this first call with the modelled fault for a role the
    /// export principal cannot assume.
    RoleNotFound,
    /// Refused with the modelled fault naming the first call on the destination the role
    /// cannot make.
    RoleMissingPermissions,
    /// Refused with the modelled fault for a key reference AWS KMS holds no key under.
    KeyNotAccessible,
}

/// One row of the table: the form the row's grants take, and what the one start call it makes
/// must be answered with.
struct Row {
    case: &'static str,
    /// The `ExportTaskIdentifier`, which is also the role name the row's role is held under.
    identifier: &'static str,
    /// The IAM path the role is held under, `"/"` for the account root.
    path: &'static str,
    trust: Trust,
    grant: Grant,
    key: Key,
    /// The `S3Prefix` the request names, if any.
    prefix: Option<&'static str>,
    outcome: Outcome,
}

/// The rows: every form a correct grant takes, and the three controls.
const ROWS: &[Row] = &[
    Row {
        case: "the user guide's inline export policy, the key by its id, no prefix",
        identifier: "emu-first-call-documented",
        path: "/",
        trust: Trust::ExportPrincipal,
        grant: Grant::InlineDocumented,
        key: Key::Id,
        prefix: None,
        outcome: Outcome::Accepted,
    },
    Row {
        case: "the five calls spelled exactly, the key by its ARN, under a prefix",
        identifier: "emu-first-call-exact",
        path: "/",
        trust: Trust::ExportPrincipal,
        grant: Grant::InlineExactActions,
        key: Key::Arn,
        prefix: Some("exports/daily"),
        outcome: Outcome::Accepted,
    },
    Row {
        case: "a service-wide S3 grant, the key by an alias name",
        identifier: "emu-first-call-service-wide",
        path: "/",
        trust: Trust::ExportPrincipal,
        grant: Grant::InlineEveryS3Action,
        key: Key::AliasName,
        prefix: Some("wide"),
        outcome: Outcome::Accepted,
    },
    Row {
        case: "an attached managed policy, a conditioned trust over several principals, a \
               role under /service-role/",
        identifier: "emu-first-call-managed",
        path: "/service-role/",
        trust: Trust::SeveralPrincipalsConditioned,
        grant: Grant::AttachedManaged,
        key: Key::Id,
        prefix: None,
        outcome: Outcome::Accepted,
    },
    Row {
        case: "the control: a role the export principal may not assume",
        identifier: "emu-first-call-untrusted",
        path: "/",
        trust: Trust::ServiceOnly,
        grant: Grant::InlineDocumented,
        key: Key::Id,
        prefix: None,
        outcome: Outcome::RoleNotFound,
    },
    Row {
        case: "the control: a trusted role carrying no permission policy",
        identifier: "emu-first-call-ungranted",
        path: "/",
        trust: Trust::ExportPrincipal,
        grant: Grant::Nothing,
        key: Key::Id,
        prefix: None,
        outcome: Outcome::RoleMissingPermissions,
    },
    Row {
        case: "the control: a key reference AWS KMS holds nothing under",
        identifier: "emu-first-call-no-key",
        path: "/",
        trust: Trust::ExportPrincipal,
        grant: Grant::InlineDocumented,
        key: Key::Absent,
        prefix: None,
        outcome: Outcome::KeyNotAccessible,
    },
];

/// A key id AWS KMS holds no key under, for the control row.
const ABSENT_KEY: &str = "22222222-3333-4444-5555-666666666666";

/// The alias one row names the key by.
const ALIAS: &str = "alias/emu-first-call-export-key";

/// The S3 action an export's FIRST call on its destination is authorized by, which is the
/// call the missing-permissions refusal names ("s3:GetBucketLocation",
/// `StartExportTask$IamRoleArn`), written out here so the table pins the wording rather than
/// the code under test.
const BUCKET_LOCATION: &str = "s3:GetBucketLocation";

/// The trust document of one row: a statement granting `sts:AssumeRole` to the principals the
/// row's form names, with the `Condition` that form carries.
fn trust_document(trust: Trust) -> String {
    match trust {
        Trust::ExportPrincipal => format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"Service":"{}"}},"Action":"sts:AssumeRole"}}]}}"#,
            st::EXPORT_SERVICE_PRINCIPAL
        ),
        Trust::SeveralPrincipalsConditioned => format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"Service":["{}","{}"]}},"Action":["sts:AssumeRole"],"Condition":{{"StringEquals":{{"aws:SourceAccount":"{ACCOUNT}"}}}}}}]}}"#,
            st::RDS_SERVICE_PRINCIPAL,
            st::EXPORT_SERVICE_PRINCIPAL
        ),
        Trust::ServiceOnly => format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Principal":{{"Service":"{}"}},"Action":"sts:AssumeRole"}}]}}"#,
            st::RDS_SERVICE_PRINCIPAL
        ),
    }
}

/// The permission policy document of one row, where the row carries one inline or attached.
fn permission_document(grant: Grant) -> Option<String> {
    match grant {
        // The form the user guide's export role carries, which this test target states once.
        Grant::InlineDocumented | Grant::AttachedManaged => Some(export_role_policy(BUCKET)),
        // The same five calls `IamRoleArn` lists, with every wildcard expanded away.
        Grant::InlineExactActions => Some(format!(
            r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":["s3:PutObject","s3:GetObject","s3:ListBucket","s3:DeleteObject","s3:GetBucketLocation"],"Resource":["arn:aws:s3:::{BUCKET}","arn:aws:s3:::{BUCKET}/*"]}}]}}"#
        )),
        Grant::InlineEveryS3Action => Some(
            r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"s3:*","Resource":"*"}]}"#
                .to_string(),
        ),
        Grant::Nothing => None,
    }
}

/// Everything the rows share: the snapshot every export reads, the destination, and the key
/// in each spelling a request may name it by.
struct Fixture {
    router: MultiServiceRouter,
    snapshot_arn: String,
    key_id: String,
    key_arn: String,
}

impl Fixture {
    /// The `KmsKeyId` a row passes.
    fn key(&self, reference: Key) -> &str {
        match reference {
            Key::Id => &self.key_id,
            Key::Arn => &self.key_arn,
            Key::AliasName => ALIAS,
            Key::Absent => ABSENT_KEY,
        }
    }
}

/// Stand the shared fixture up: an available DB instance, an available snapshot of it, the
/// destination bucket, and the encryption key with an alias pointed at it.
async fn fixture() -> Fixture {
    let (router, _engine) = emulator();
    available_instance(&router, INSTANCE, "mysql").await;
    expect_ok(
        "the exported snapshot",
        call(
            &router,
            "CreateDBSnapshot",
            &params![
                "DBInstanceIdentifier" => INSTANCE,
                "DBSnapshotIdentifier" => SNAPSHOT,
            ],
        )
        .await,
    );
    // The snapshot is `creating` when the call answers and an export reads one that is
    // available: the suite waits for that CONDITION rather than for a span.
    let described = params!["DBSnapshotIdentifier" => SNAPSHOT];
    let (reported, _polls) = poll_until(
        "the exported snapshot",
        "the DB snapshot becoming available",
        || call(&router, "DescribeDBSnapshots", &described),
        |status, body| status == 200 && text(body, "Status") == st::SNAPSHOT_STATUS_AVAILABLE,
    )
    .await;
    // The `SourceArn` every row passes is the ARN the service itself reports for the
    // snapshot, so this suite carries no idea of its own about that form.
    let snapshot_arn = text(&reported, "DBSnapshotArn");

    create_bucket(&router, BUCKET, REGION).await;
    let created = kms(&router)
        .create_key()
        .description("the export's encryption key")
        .send()
        .await
        .expect("the emulated AWS KMS creates the export key");
    let metadata = created
        .key_metadata()
        .expect("the created key reports its metadata");
    let key_id = metadata.key_id().to_string();
    let key_arn = metadata
        .arn()
        .expect("the created key reports its ARN")
        .to_string();
    kms(&router)
        .create_alias()
        .alias_name(ALIAS)
        .target_key_id(&key_id)
        .send()
        .await
        .expect("the emulated AWS KMS points the alias at the export key");

    Fixture {
        router,
        snapshot_arn,
        key_id,
        key_arn,
    }
}

/// Create the role one row runs as — under the path the row names, carrying the trust
/// document and the permission policy its form states — and answer with its ARN.
async fn row_role(fixture: &Fixture, row: &Row) -> String {
    let router = &fixture.router;
    let document = trust_document(row.trust);
    let policy = permission_document(row.grant);
    if row.path == "/" && row.grant != Grant::AttachedManaged {
        // The shared helper holds a role at the account root with its policy inline.
        return role_with_trust_document(router, row.identifier, &document, policy).await;
    }
    let created = iam(router)
        .create_role()
        .role_name(row.identifier)
        .path(row.path)
        .assume_role_policy_document(&document)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {:?}: IAM creates the role: {error}", row.case));
    let role_arn = created
        .role()
        .map(|role| role.arn().to_string())
        .unwrap_or_else(|| panic!("case {:?}: the created role reports its ARN", row.case));
    if let Some(document) = policy {
        // The managed form: a policy of its own, attached to the role, whose document IAM
        // reports through the policy's default version.
        let policy = iam(router)
            .create_policy()
            .policy_name(format!("{}-managed", row.identifier))
            .policy_document(document)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {:?}: IAM creates the managed policy: {error}", row.case)
            });
        let policy_arn = policy
            .policy()
            .and_then(|policy| policy.arn())
            .unwrap_or_else(|| panic!("case {:?}: the created policy reports its ARN", row.case))
            .to_string();
        iam(router)
            .attach_role_policy()
            .role_name(row.identifier)
            .policy_arn(&policy_arn)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {:?}: IAM attaches the managed policy: {error}", row.case)
            });
    }
    role_arn
}

/// The keys Amazon S3 holds under one export's own path, through that service's own listing.
async fn delivered_keys(fixture: &Fixture, under: &str) -> Vec<String> {
    s3(&fixture.router)
        .list_objects_v2()
        .bucket(BUCKET)
        .prefix(under)
        .send()
        .await
        .expect("Amazon S3 lists the destination bucket")
        .contents()
        .iter()
        .filter_map(|object| object.key().map(str::to_string))
        .collect()
}

/// Every row: the one start call it makes is answered on its own, and a correctly granted
/// export is ACCEPTED by it and runs to `COMPLETE` with its objects delivered.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_granted_export_is_accepted_on_the_first_start_call() {
    let fixture = fixture().await;

    for row in ROWS {
        let case = row.case;
        let role_arn = row_role(&fixture, row).await;
        let key = fixture.key(row.key).to_string();
        let mut request = params![
            "ExportTaskIdentifier" => row.identifier,
            "SourceArn" => fixture.snapshot_arn,
            "S3BucketName" => BUCKET,
            "IamRoleArn" => role_arn,
            "KmsKeyId" => key,
        ]
        .to_vec();
        if let Some(prefix) = row.prefix {
            request.push(("S3Prefix", prefix.to_string()));
        }
        // ONE call, with no retry of any kind: what it answers is the whole of this row's
        // decision.
        let answered = call(&fixture.router, "StartExportTask", &request).await;

        let (status, code, expected_message) = match row.outcome {
            Outcome::Accepted => {
                accepted_export_runs_to_completion(&fixture, row, &answered).await;
                continue;
            }
            Outcome::RoleNotFound => (
                404,
                "IamRoleNotFound",
                export_role_not_found_sentence(&role_arn),
            ),
            Outcome::RoleMissingPermissions => (
                400,
                "IamRoleMissingPermissions",
                export_role_missing_permissions_sentence(&role_arn, BUCKET_LOCATION, BUCKET),
            ),
            Outcome::KeyNotAccessible => (
                400,
                "KMSKeyNotAccessibleFault",
                export_key_not_accessible_sentence(&key),
            ),
        };
        let body = expect_error(case, answered, status, code);
        let message = text(&body, "Message");
        assert_eq!(
            message, expected_message,
            "case {case:?}: expected the message {expected_message:?}, got {message:?} in {body}"
        );
        // A refused export records nothing: this Region holds no task under the identifier,
        // and the destination holds no object of it.
        let reported = expect_ok(
            case,
            call(
                &fixture.router,
                "DescribeExportTasks",
                &params!["ExportTaskIdentifier" => row.identifier],
            )
            .await,
        );
        assert!(
            texts(&reported, "ExportTaskIdentifier").is_empty(),
            "case {case:?}: a refused export records no task, got {reported}"
        );
        let under = st::export_prefix(row.prefix, row.identifier);
        let keys = delivered_keys(&fixture, &under).await;
        assert!(
            keys.is_empty(),
            "case {case:?}: a refused export delivers no object under {under}, got {keys:?}"
        );
    }
}

/// What an ACCEPTED row's answer has to be: a task recorded under way, which the reporting
/// call then reports, and which the clock takes to `COMPLETE` with every object the export
/// wrote under its own path in the destination bucket.
async fn accepted_export_runs_to_completion(fixture: &Fixture, row: &Row, answered: &(u16, String)) {
    let case = row.case;
    let body = expect_ok(case, answered.clone());
    let accepted = text(&body, "Status");
    assert!(
        UNDER_WAY.contains(&accepted.as_str()),
        "case {case:?}: the FIRST start call accepts the export and reports a status it is \
         still under way in ({UNDER_WAY:?}), got {accepted:?} in {body}"
    );
    assert_eq!(
        text(&body, "ExportTaskIdentifier"),
        row.identifier,
        "case {case:?}: the accepted export reports its own identifier, got {body}"
    );
    assert_eq!(
        text(&body, "S3Bucket"),
        BUCKET,
        "case {case:?}: the accepted export names the destination it was started for, got {body}"
    );

    // The acceptance is a task that was RECORDED, not an echo of the request: it is read
    // back through the reporting call a client polls.
    let describe = params!["ExportTaskIdentifier" => row.identifier];
    let reported = expect_ok(case, call(&fixture.router, "DescribeExportTasks", &describe).await);
    assert_eq!(
        texts(&reported, "ExportTaskIdentifier"),
        vec![row.identifier.to_string()],
        "case {case:?}: the accepted export is the task reported under its own identifier, \
         got {reported}"
    );

    // And the clock takes it to the terminal status the client's loop ends on.
    let (settled, _polls) = poll_until(
        case,
        "the export task reaching a status it has stopped in",
        || call(&fixture.router, "DescribeExportTasks", &describe),
        |status, body| status == 200 && STOPPED.contains(&text(body, "Status").as_str()),
    )
    .await;
    let status = text(&settled, "Status");
    assert_eq!(
        status, "COMPLETE",
        "case {case:?}: an export that was performed stops at \"COMPLETE\", got {status:?} in \
         {settled}"
    );
    assert_eq!(
        text(&settled, "PercentProgress"),
        st::COMPLETE_PERCENT_PROGRESS.to_string(),
        "case {case:?}: a completed export reports all of its progress, got {settled}"
    );
    assert_eq!(
        optional_text(&settled, "FailureCause"),
        None,
        "case {case:?}: an export that completed carries no failure cause, got {settled}"
    );
    assert_eq!(
        optional_text(&settled, "WarningMessage"),
        None,
        "case {case:?}: an export whose objects the destination all took carries no warning, \
         got {settled}"
    );

    // The objects are in the bucket under the export's own path: the file that says what the
    // export covered, and the per-table file beside it.
    let under = st::export_prefix(row.prefix, row.identifier);
    let keys = delivered_keys(fixture, &under).await;
    assert!(
        keys.contains(&format!("{under}export_info_{}.json", row.identifier)),
        "case {case:?}: a completed export writes the file that says what it exported under \
         {under}, got {keys:?}"
    );
    assert!(
        keys.iter().any(|key| key
            .starts_with(&format!("{under}export_tables_info_{}_from_1_to_", row.identifier))),
        "case {case:?}: a completed export writes the per-table file under {under}, got {keys:?}"
    );
}
