// SPDX-License-Identifier: CC0-1.0

//! What a REFUSED `StartExportTask` leaves behind, and what the NEXT identical call is
//! answered with.
//!
//! The rule under test: **a `StartExportTask` refusal is decided from the request and the
//! state the services behind it already hold, so a call that was refused changes nothing — no
//! export task is recorded, no object is written under the export's own folder — and the same
//! request made again is answered with the same HTTP status, the same error `<Code>` and the
//! same sentence, however many times it is repeated. The acceptance it guards is unaffected:
//! after those refusals the same role, snapshot and key against the destination the role IS
//! granted on is accepted on the next call and recorded as a task.**
//!
//! This is what a client that retries a refused call depends on: AWS SDK callers re-issue
//! `StartExportTask` while an IAM change propagates and read the error each attempt answers,
//! so a refusal that drifted — a second attempt answered with another fault because the first
//! one had recorded something, or a destination left holding a partial export — would tell
//! that caller the opposite of what the service means. The suites beside this one each drive
//! every refusal ONCE (`export_role_bucket_scope` the role's grant, `export_destination_access`
//! the destination's own policy, `snapshot_export_to_s3` the whole refusal catalogue), so the
//! axis this one adds is REPETITION: the same request, several times over, with the answers
//! compared to each other rather than only to the wording.
//!
//! The rows span the refusal classes this operation answers from different services' state —
//! the role's identity policies (IAM), the role's trust document (IAM), the destination bucket
//! (Amazon S3) and the encryption key (AWS KMS) — so the rule is asserted for a refusal taken
//! on each of them rather than for the one the report that prompted this suite cited. The
//! control at the end is the accepted export, which DOES record a task: the table would pass
//! against a handler that refuses everything only if that row failed, which is what makes the
//! repetition rows mean something.
//!
//! A refusal carries one per-run value this suite deliberately does not compare: the
//! `RequestId` of the envelope, which is new for every call by construction. What is compared
//! is the status, the fault's `<Type>`, its `<Code>` and its `<Message>`.
//!
//! Amazon S3, IAM and AWS KMS are mounted beside this service on ONE engine exactly as the
//! assembled router mounts them, so the role, the destinations and the key are the ones those
//! services really hold, and the "nothing was written" half is read through Amazon S3's own
//! `ListObjectsV2`.

use crate::db_instances::{call, expect_ok, text, texts, REGION};
use crate::lifecycle_poll_loops::poll_until;
use crate::rds_s3_integration::{
    create_bucket, emulator, export_key_not_accessible_sentence, export_role_missing_permissions_sentence,
    export_role_not_found_sentence, export_role_policy, kms, role, s3,
};
use service_com_amazonaws_rds_amazonrdsv19::state as st;
use smithy_server_runtime::MultiServiceRouter;

/// The destination the export role's grant is written about.
const GRANTED_BUCKET: &str = "emu-repeat-granted";

/// A destination the object store HOLDS that no role here is granted anything on.
const OTHER_BUCKET: &str = "emu-repeat-elsewhere";

/// A well-formed bucket name the object store holds nothing under, for the row whose refusal
/// is the destination's own absence.
const ABSENT_BUCKET: &str = "emu-repeat-no-such-bucket";

/// The S3 action an export's FIRST call on its destination is authorized by, which is the call
/// a missing-permissions refusal names ("include the following required actions ...
/// s3:GetBucketLocation", `StartExportTask$IamRoleArn`).
const BUCKET_LOCATION: &str = "s3:GetBucketLocation";

/// How many times each refused row is repeated. More than two, so a row proves the answer is
/// the same on every later attempt rather than only on the second.
const ATTEMPTS: usize = 4;

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// Which role of the fixture a row runs its export as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    /// The role whose inline policy grants the export's calls on [`GRANTED_BUCKET`].
    Granted,
    /// A role IAM holds that carries no identity policy at all.
    Bare,
    /// A role IAM holds whose trust document does not admit the export principal.
    Mistrusted,
}

/// Which key reference a row passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    /// The key AWS KMS minted for this fixture.
    Minted,
    /// A key id AWS KMS holds nothing under.
    Absent,
}

/// One refused export: the request it makes, and the refusal every attempt of it must be
/// answered with.
struct Row {
    /// What the row is about, quoted by every assertion of it.
    case: &'static str,
    /// The `ExportTaskIdentifier`, which is also the task's folder in the destination.
    task: &'static str,
    /// Which role the export runs as.
    role: Role,
    /// The `S3BucketName` the row passes.
    bucket: &'static str,
    /// Which key reference it passes.
    key: Key,
    /// The HTTP status the refusal carries.
    status: u16,
    /// The wire error `<Code>` it carries.
    code: &'static str,
}

/// The rows: one refusal per service whose state decides it, each repeated.
const ROWS: &[Row] = &[
    Row {
        case: "a role granted another bucket, against a destination outside that grant",
        task: "emu-repeat-elsewhere-task",
        role: Role::Granted,
        bucket: OTHER_BUCKET,
        key: Key::Minted,
        status: 400,
        code: "IamRoleMissingPermissions",
    },
    Row {
        case: "a role carrying no identity policy, against the granted destination",
        task: "emu-repeat-bare-task",
        role: Role::Bare,
        bucket: GRANTED_BUCKET,
        key: Key::Minted,
        status: 400,
        code: "IamRoleMissingPermissions",
    },
    Row {
        case: "a role the export principal may not assume",
        task: "emu-repeat-mistrusted-task",
        role: Role::Mistrusted,
        bucket: GRANTED_BUCKET,
        key: Key::Minted,
        status: 404,
        code: "IamRoleNotFound",
    },
    Row {
        case: "a destination the object store holds nothing under",
        task: "emu-repeat-absent-bucket-task",
        role: Role::Granted,
        bucket: ABSENT_BUCKET,
        key: Key::Minted,
        status: 400,
        code: "InvalidS3BucketFault",
    },
    Row {
        case: "a key AWS KMS holds nothing under",
        task: "emu-repeat-absent-key-task",
        role: Role::Granted,
        bucket: GRANTED_BUCKET,
        key: Key::Absent,
        status: 400,
        code: "KMSKeyNotAccessibleFault",
    },
];

/// What the destination the object store HOLDS is refused with when it holds no bucket of the
/// requested name: the modelled `InvalidS3BucketFault`'s own sentence, whose one variable part
/// is the `S3BucketName` the request carried.
fn invalid_bucket_sentence(bucket: &str) -> String {
    format!(
        "The S3 bucket {bucket} isn't valid. Either it isn't located in the current AWS \
         Region or it doesn't exist."
    )
}

/// The key reference a row passes for [`Key::Absent`]: a key id of the right shape that AWS
/// KMS resolves no key for.
const ABSENT_KEY: &str = "11111111-2222-3333-4444-555555555555";

/// What one attempt answered, reduced to the parts of the answer that are the service's and
/// not the envelope's per-call values.
#[derive(Debug, PartialEq, Eq)]
struct Refusal {
    status: u16,
    kind: String,
    code: String,
    message: String,
}

/// Everything the rows need: the snapshot every export reads, the key they name, and the
/// roles IAM holds.
struct Fixture {
    router: MultiServiceRouter,
    snapshot_arn: String,
    key_arn: String,
    granted_role: String,
    bare_role: String,
    mistrusted_role: String,
}

impl Fixture {
    /// The `IamRoleArn` a row passes.
    fn role(&self, role: Role) -> &str {
        match role {
            Role::Granted => &self.granted_role,
            Role::Bare => &self.bare_role,
            Role::Mistrusted => &self.mistrusted_role,
        }
    }

    /// The `KmsKeyId` a row passes.
    fn key(&self, key: Key) -> &str {
        match key {
            Key::Minted => &self.key_arn,
            Key::Absent => ABSENT_KEY,
        }
    }

    /// One `StartExportTask` call of this fixture.
    async fn start(&self, row: &Row) -> (u16, String) {
        call(
            &self.router,
            "StartExportTask",
            &params![
                "ExportTaskIdentifier" => row.task,
                "SourceArn" => self.snapshot_arn,
                "S3BucketName" => row.bucket,
                "IamRoleArn" => self.role(row.role),
                "KmsKeyId" => self.key(row.key),
            ],
        )
        .await
    }

    /// The export tasks this region reports under `identifier`.
    async fn reported(&self, case: &str, identifier: &str) -> Vec<String> {
        let reported = expect_ok(
            case,
            call(
                &self.router,
                "DescribeExportTasks",
                &params!["ExportTaskIdentifier" => identifier],
            )
            .await,
        );
        texts(&reported, "ExportTaskIdentifier")
    }
}

/// The sentence the row's refusal carries, built from the request's own values.
fn sentence(fixture: &Fixture, row: &Row) -> String {
    match row.code {
        "IamRoleMissingPermissions" => export_role_missing_permissions_sentence(
            fixture.role(row.role),
            BUCKET_LOCATION,
            row.bucket,
        ),
        "IamRoleNotFound" => export_role_not_found_sentence(fixture.role(row.role)),
        "InvalidS3BucketFault" => invalid_bucket_sentence(row.bucket),
        "KMSKeyNotAccessibleFault" => export_key_not_accessible_sentence(fixture.key(row.key)),
        other => panic!("case {:?}: no sentence is stated for {other}", row.case),
    }
}

/// Stand the fixture up: an available DB instance, an available snapshot of it, the two
/// destinations the object store holds, the key, and the three roles.
async fn fixture() -> Fixture {
    let (router, _engine) = emulator();
    let instance = "emu-repeat-source";
    crate::rds_s3_integration::available_instance(&router, instance, "mysql").await;

    let snapshot = "emu-repeat-snapshot";
    expect_ok(
        "snapshot the source",
        call(
            &router,
            "CreateDBSnapshot",
            &params![
                "DBInstanceIdentifier" => instance,
                "DBSnapshotIdentifier" => snapshot,
            ],
        )
        .await,
    );
    // The snapshot is `creating` when the call answers and an export reads one that is
    // available: wait for that CONDITION rather than for a span.
    let described = params!["DBSnapshotIdentifier" => snapshot];
    let (reported, _) = poll_until(
        "snapshot the source",
        "the DB snapshot",
        || call(&router, "DescribeDBSnapshots", &described),
        |status, body| status == 200 && body.contains("<Status>available</Status>"),
    )
    .await;
    // The `SourceArn` every export passes is the ARN the service itself reports for the
    // snapshot, so this suite carries no idea of its own about that form.
    let snapshot_arn = text(&reported, "DBSnapshotArn");

    for bucket in [GRANTED_BUCKET, OTHER_BUCKET] {
        create_bucket(&router, bucket, REGION).await;
    }
    let created = kms(&router)
        .create_key()
        .description("the export's encryption key")
        .send()
        .await
        .expect("the emulated AWS KMS creates the export key");
    let key_arn = created
        .key_metadata()
        .and_then(|metadata| metadata.arn())
        .expect("the created key reports its ARN")
        .to_string();

    let granted_role = role(
        &router,
        "emu-repeat-granted-role",
        st::EXPORT_SERVICE_PRINCIPAL,
        Some(export_role_policy(GRANTED_BUCKET)),
    )
    .await;
    let bare_role = role(
        &router,
        "emu-repeat-bare-role",
        st::EXPORT_SERVICE_PRINCIPAL,
        None,
    )
    .await;
    // A role whose trust document admits another service: IAM holds it, and the export
    // principal cannot assume it.
    let mistrusted_role = role(
        &router,
        "emu-repeat-mistrusted-role",
        "ec2.amazonaws.com",
        Some(export_role_policy(GRANTED_BUCKET)),
    )
    .await;

    Fixture {
        router,
        snapshot_arn,
        key_arn,
        granted_role,
        bare_role,
        mistrusted_role,
    }
}

/// Every refused row, repeated: the same answer each time, nothing recorded and nothing
/// written — and then the accepted control, which does record its task.
#[tokio::test]
async fn a_refused_export_is_answered_the_same_way_on_every_attempt() {
    let fixture = fixture().await;

    for row in ROWS {
        let case = row.case;
        let expected_message = sentence(&fixture, row);
        let mut answers: Vec<Refusal> = Vec::new();
        for attempt in 1..=ATTEMPTS {
            let (status, body) = fixture.start(row).await;
            assert_eq!(
                status, row.status,
                "case {case:?} attempt {attempt}: expected HTTP {}, got {status} with {body}",
                row.status
            );
            let answer = Refusal {
                status,
                kind: text(&body, "Type"),
                code: text(&body, "Code"),
                message: text(&body, "Message"),
            };
            assert_eq!(
                answer.code, row.code,
                "case {case:?} attempt {attempt}: expected the code {:?}, got {:?} in {body}",
                row.code, answer.code
            );
            assert_eq!(
                answer.message, expected_message,
                "case {case:?} attempt {attempt}: expected the message {expected_message:?}, \
                 got {:?}",
                answer.message
            );
            answers.push(answer);
        }
        // Every attempt answered the same thing: the refusal is a function of the request and
        // the state, so repeating the request cannot move it.
        let first = &answers[0];
        for (attempt, answer) in answers.iter().enumerate().skip(1) {
            assert_eq!(
                answer,
                first,
                "case {case:?} attempt {}: expected the answer of the first attempt \
                 {first:?}, got {answer:?}",
                attempt + 1
            );
        }
        // And nothing was recorded by any of them: no task under the identifier …
        let recorded = fixture.reported(case, row.task).await;
        assert!(
            recorded.is_empty(),
            "case {case:?}: {ATTEMPTS} refused attempts record no export task, got {recorded:?}"
        );
        // … and no object in the destination, where the destination is one the object store
        // holds at all (the absent-bucket row has nothing to list).
        if row.bucket != ABSENT_BUCKET {
            let listed = s3(&fixture.router)
                .list_objects_v2()
                .bucket(row.bucket)
                .prefix(format!("{}/", row.task))
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: Amazon S3 lists {}: {error}", row.bucket)
                });
            let keys: Vec<String> = listed
                .contents()
                .iter()
                .filter_map(|object| object.key().map(str::to_string))
                .collect();
            assert!(
                keys.is_empty(),
                "case {case:?}: {ATTEMPTS} refused attempts write no object, got {keys:?}"
            );
        }
    }

    // The control: the same role, snapshot and key against the destination the role IS granted
    // on is accepted on the next call — the refusals above left the acceptance they guard
    // reachable.
    let accepted = Row {
        case: "the control: the destination the role's grant covers",
        task: "emu-repeat-granted-task",
        role: Role::Granted,
        bucket: GRANTED_BUCKET,
        key: Key::Minted,
        status: 200,
        code: "",
    };
    let case = accepted.case;
    let body = expect_ok(case, fixture.start(&accepted).await);
    let status = text(&body, "Status");
    assert!(
        st::EXPORT_TASK_STATUS_VALUES.contains(&status.as_str()),
        "case {case:?}: the accepted export reports a modelled status, got {body}"
    );
    assert_eq!(
        fixture.reported(case, accepted.task).await,
        vec![accepted.task.to_string()],
        "case {case:?}: the accepted export is the task reported under its own identifier"
    );
    // And an accepted export DID record something, which is the contrast that makes the rows
    // above an assertion rather than a tautology: the same call again is now the modelled
    // already-exists fault instead of the answer the first one gave.
    let (again_status, again_body) = fixture.start(&accepted).await;
    assert_eq!(
        again_status, 400,
        "case {case:?}: a second start under a recorded identifier is refused, got \
         {again_status} with {again_body}"
    );
    assert_eq!(
        text(&again_body, "Code"),
        "ExportTaskAlreadyExists",
        "case {case:?}: expected the already-exists fault, got {again_body}"
    );
}
