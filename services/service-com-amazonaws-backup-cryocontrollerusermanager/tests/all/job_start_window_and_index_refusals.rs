// SPDX-License-Identifier: CC0-1.0

//! How a BACKUP-JOB START and a RESTORE START word the refusals they decide about the backup
//! windows, the backup index and the kind of resource a recovery point names, driven as real
//! HTTP through the router.
//!
//! The rules under test:
//!
//! * a window stated BELOW the minimum documented for that member is its own condition, stated
//!   with that condition's token, a sentence naming the member and the minimum it was judged
//!   against, and that minimum in `Context` — while a window past the documented ceiling keeps
//!   the span sentence, so the two ends of the range are told apart by `Code`;
//! * a completion window is measured from the same instant as the start window, so one that
//!   does not reach at least 60 minutes past it leaves a job no time to run in and is refused
//!   with that condition's own token and fixed sentence, with NOTHING minted;
//! * an `Index` outside the set the model lists is that member's own condition, answered with
//!   this service's parameter-value shape carrying the token and the sentence — not the
//!   boundary's constraint report, which carries neither;
//! * the KIND of resource a `RecoveryPointArn` names is decided ahead of the lookup: an ARN of
//!   a resource type AWS Backup does not support is refused as that type, and the not-found
//!   condition is reserved for an ARN of a SUPPORTED type that names no stored point.
//!
//! The rows differ along what each rule generalises over: the value a window carries and which
//! end of its range it is outside, the pair of windows a start states, the form an out-of-set
//! `Index` takes, and the service namespace a recovery-point ARN carries.
//!
//! The request harness (`call`, `call_reported`, `create_vault`, `router`, `start_job`,
//! `ACCOUNT`, `REGION`) is the one `vault_and_backup_job.rs` exposes to this test binary.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::vault_and_backup_job::{
    call, call_reported, create_vault, error_code, router, start_job, string_at, ACCOUNT, REGION,
};

/// The vault every row names.
const VAULT: &str = "window-index-vault";

/// The wire error shape every refusal below is answered in.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// What a response reports about itself when the member is absent.
const UNSET: &str = "<unset>";

/// The minimum the model documents for `StartWindowMinutes` ("If this value is included, it
/// must be at least 60 minutes to avoid errors") and the maximum it documents for both windows
/// ("a maximum value of 100 years (52,560,000 minutes)").
const MIN_START_WINDOW_MINUTES: i64 = 60;
const MAX_WINDOW_MINUTES: i64 = 52_560_000;

/// The token and the sentence a window below its documented minimum is stated with
/// (`crate::state`'s `ERROR_CODE_WINDOW_BELOW_MINIMUM`, `window_below_minimum_message`), and
/// the `Context` it carries, which is that minimum.
const BELOW_MINIMUM_CODE: &str = "ERROR_3006";
const START_WINDOW_BELOW_MINIMUM: &str = "StartWindowMinutes parameter is below minimum value. \
                                          StartWindowMinutes minimum value is: 60 minutes";

/// The sentence a window past the documented ceiling keeps, which carries no token.
const START_WINDOW_SPAN: &str = "StartWindowMinutes must be between 60 and 52560000 minutes";
const COMPLETE_WINDOW_SPAN: &str = "CompleteWindowMinutes must be between 0 and 52560000 minutes";

/// The token and the fixed sentence a completion window that leaves no room beyond the start
/// window is stated with (`ERROR_CODE_COMPLETE_WINDOW_BELOW_START`,
/// `MESSAGE_COMPLETE_WINDOW_BELOW_START`).
const RELATIVE_WINDOW_CODE: &str = "ERROR_3007";
const RELATIVE_WINDOW_MESSAGE: &str =
    "CompleteWindowMinutes must be at least 60 minutes greater than StartWindowMinutes";

/// The token and the fixed sentence an `Index` outside the modelled set is stated with
/// (`ERROR_CODE_INDEX_INVALID`, `MESSAGE_INDEX_INVALID`).
const INDEX_CODE: &str = "ERROR_3409";
const INDEX_MESSAGE: &str = "Invalid Index value";

/// The token and the fixed sentence a recovery-point ARN of an unsupported resource type is
/// stated with (`ERROR_CODE_RESTORE_RESOURCE_TYPE_UNSUPPORTED`,
/// `MESSAGE_RESTORE_RESOURCE_TYPE_UNSUPPORTED`), beside the ones reserved for an ARN of a
/// supported type that names no stored point.
const UNSUPPORTED_TYPE_CODE: &str = "ERROR_3807";
const UNSUPPORTED_TYPE_MESSAGE: &str = "Invalid resource type. The resource type is not supported";
const NOT_FOUND_CODE: &str = "ERROR_3806";
const NOT_FOUND_MESSAGE: &str = "Cannot find recovery point";

/// A body member as a string, or `"<unset>"` when the member is absent.
fn member(body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or(UNSET)
        .to_string()
}

/// The IAM role a job and a restore are asked to be performed under.
fn role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole")
}

/// The protected resource every backup row is taken of.
fn resource_arn() -> String {
    format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/demo")
}

/// Create the vault every row names, so each row is judged against real state.
async fn vault(router: &MultiServiceRouter) {
    let (status, created) = create_vault(router, VAULT, "{}").await;
    assert_eq!(
        status, 200,
        "setup: CreateBackupVault {VAULT} expected 200, got {status} {created:?}"
    );
}

/// A `StartBackupJob` body naming the suite's vault, resource and role, with `members` merged
/// onto it.
fn start_body(members: Value) -> String {
    let mut body = json!({
        "BackupVaultName": VAULT,
        "ResourceArn": resource_arn(),
        "IamRoleArn": role_arn(),
    });
    for (name, value) in members.as_object().cloned().unwrap_or_default() {
        body[name] = value;
    }
    body.to_string()
}

/// How many backup jobs the account holds, which a refused start must not add to.
async fn stored_jobs(router: &MultiServiceRouter) -> usize {
    let (status, listed) = call(router, "GET", "/backup-jobs", None).await;
    assert_eq!(status, 200, "ListBackupJobs expected 200, got {listed:?}");
    listed["BackupJobs"].as_array().map_or(0, Vec::len)
}

/// One row of the window table: the members a start states, and the refusal those members
/// earn — `None` where the start is accepted.
struct WindowRow {
    case: &'static str,
    members: Value,
    refused: Option<WindowRefusal>,
}

/// What a refused row answers: the condition's token, its sentence and its `Context`, each
/// `"<unset>"` where the condition carries none.
struct WindowRefusal {
    code: &'static str,
    message: String,
    context: &'static str,
}

/// RULE: a backup window below the minimum documented for its member is refused with that
/// condition's token, a sentence naming the member and the minimum, and the minimum in
/// `Context`; a window past the documented ceiling keeps the span sentence, and a window
/// inside the span is accepted.
#[tokio::test]
async fn a_window_below_its_documented_minimum_states_the_minimum_it_was_judged_against() {
    let below_minimum = |message: String, context| {
        Some(WindowRefusal {
            code: BELOW_MINIMUM_CODE,
            message,
            context,
        })
    };
    let outside_the_span = |message: String| {
        Some(WindowRefusal {
            code: UNSET,
            message,
            context: UNSET,
        })
    };
    let row = |case, members, refused| WindowRow {
        case,
        members,
        refused,
    };
    // The rows span both ends of the documented range and both members that carry one.
    let rows: Vec<WindowRow> = vec![
        row(
            "a start window one minute below the floor",
            json!({"StartWindowMinutes": MIN_START_WINDOW_MINUTES - 1}),
            below_minimum(START_WINDOW_BELOW_MINIMUM.to_string(), "60"),
        ),
        row(
            "a start window of zero",
            json!({"StartWindowMinutes": 0}),
            below_minimum(START_WINDOW_BELOW_MINIMUM.to_string(), "60"),
        ),
        row(
            "a negative start window",
            json!({"StartWindowMinutes": -1}),
            below_minimum(START_WINDOW_BELOW_MINIMUM.to_string(), "60"),
        ),
        row(
            "the smallest start window the type can hold",
            json!({"StartWindowMinutes": i64::MIN}),
            below_minimum(START_WINDOW_BELOW_MINIMUM.to_string(), "60"),
        ),
        row(
            "a negative completion window, whose floor is zero",
            json!({"CompleteWindowMinutes": -1}),
            below_minimum(
                "CompleteWindowMinutes parameter is below minimum value. CompleteWindowMinutes \
                 minimum value is: 0 minutes"
                    .to_string(),
                "0",
            ),
        ),
        row(
            "a start window one minute past the ceiling",
            json!({"StartWindowMinutes": MAX_WINDOW_MINUTES + 1}),
            outside_the_span(START_WINDOW_SPAN.to_string()),
        ),
        row(
            "a completion window one minute past the ceiling",
            json!({"CompleteWindowMinutes": MAX_WINDOW_MINUTES + 1}),
            outside_the_span(COMPLETE_WINDOW_SPAN.to_string()),
        ),
        row(
            "a start window exactly at the floor",
            json!({"StartWindowMinutes": MIN_START_WINDOW_MINUTES}),
            None,
        ),
        row(
            "a start window exactly at the ceiling",
            json!({"StartWindowMinutes": MAX_WINDOW_MINUTES}),
            None,
        ),
    ];

    for WindowRow {
        case,
        members,
        refused,
    } in rows
    {
        let router = router();
        vault(&router).await;
        let (status, errortype, answered) =
            call_reported(&router, "PUT", "/backup-jobs", Some(&start_body(members))).await;
        match refused {
            Some(WindowRefusal {
                code,
                message,
                context,
            }) => {
                assert_eq!(
                    (
                        status,
                        errortype.as_str(),
                        member(&answered, "Code"),
                        member(&answered, "Message"),
                        member(&answered, "Context"),
                    ),
                    (
                        400,
                        INVALID_PARAMETER_VALUE,
                        code.to_string(),
                        message.clone(),
                        context.to_string(),
                    ),
                    "case {case:?}: expected the refusal {message:?}, got {status} {answered:?}"
                );
                assert_eq!(
                    stored_jobs(&router).await,
                    0,
                    "case {case:?}: a refused start must mint no backup job"
                );
            }
            None => {
                assert_eq!(
                    (status, error_code(&answered).as_str()),
                    (200, "<none>"),
                    "case {case:?}: a window inside the span must be accepted, got {status} \
                     {answered:?}"
                );
            }
        }
    }
}

/// RULE: a completion window has to reach at least 60 minutes past the start window the same
/// request states; one that does not is refused with that condition's token and fixed sentence
/// in this service's parameter-value shape, and nothing is minted.
#[tokio::test]
async fn a_completion_window_must_clear_the_start_window_by_an_hour() {
    // (case, StartWindowMinutes, CompleteWindowMinutes, is it refused?). The rows span the
    // boundary of the span, equal windows, a completion window under the start window, and the
    // calls that state only one of the two — which name no pair to measure.
    let rows: Vec<(&str, Option<i64>, Option<i64>, bool)> = vec![
        ("exactly an hour past the start window", Some(60), Some(120), false),
        ("one minute short of an hour", Some(60), Some(119), true),
        ("two windows of the same length", Some(600), Some(600), true),
        ("a completion window below the start window", Some(600), Some(60), true),
        ("a completion window of zero beside a stated start window", Some(60), Some(0), true),
        ("far beyond the start window", Some(60), Some(MAX_WINDOW_MINUTES), false),
        ("only a start window", Some(600), None, false),
        ("only a completion window", None, Some(0), false),
        ("neither window", None, None, false),
    ];

    for (case, start_window, complete_window, refused) in rows {
        let router = router();
        vault(&router).await;
        let mut members = json!({});
        if let Some(start_window) = start_window {
            members["StartWindowMinutes"] = json!(start_window);
        }
        if let Some(complete_window) = complete_window {
            members["CompleteWindowMinutes"] = json!(complete_window);
        }
        let (status, errortype, answered) =
            call_reported(&router, "PUT", "/backup-jobs", Some(&start_body(members))).await;
        if refused {
            assert_eq!(
                (
                    status,
                    errortype.as_str(),
                    member(&answered, "Code"),
                    member(&answered, "Message"),
                ),
                (
                    400,
                    INVALID_PARAMETER_VALUE,
                    RELATIVE_WINDOW_CODE.to_string(),
                    RELATIVE_WINDOW_MESSAGE.to_string(),
                ),
                "case {case:?} ({start_window:?}/{complete_window:?}): expected the relative \
                 window refusal, got {status} {answered:?}"
            );
            assert_eq!(
                stored_jobs(&router).await,
                0,
                "case {case:?}: a refused start must mint no backup job"
            );
        } else {
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (200, "<none>"),
                "case {case:?} ({start_window:?}/{complete_window:?}): expected the start to be \
                 accepted, got {status} {answered:?}"
            );
            assert_eq!(
                stored_jobs(&router).await,
                1,
                "case {case:?}: an accepted start mints exactly one backup job"
            );
        }
    }
}

/// RULE: an `Index` outside the set the model lists (`ENABLED | DISABLED`) is that member's own
/// condition — this service's parameter-value shape carrying the token and the fixed sentence —
/// and a value inside the set is accepted.
#[tokio::test]
async fn an_index_outside_the_modelled_set_is_refused_with_its_own_token() {
    // (case, the Index the start states, is it refused?). The rows span the forms an out-of-set
    // value takes — a value of the right shape that is not in the set, a differently-cased one,
    // one with surrounding space, an empty one — beside both values the set admits.
    let rows: Vec<(&str, &str, bool)> = vec![
        ("a value the set does not list", "PARTIAL", true),
        ("the lowercase spelling of a listed value", "enabled", true),
        ("a listed value with trailing space", "ENABLED ", true),
        ("no characters at all", "", true),
        ("a value of another member's enum", "AVAILABLE", true),
        ("the listed value that turns indexing on", "ENABLED", false),
        ("the listed value that turns indexing off", "DISABLED", false),
    ];

    for (case, index, refused) in rows {
        let router = router();
        vault(&router).await;
        let (status, errortype, answered) = call_reported(
            &router,
            "PUT",
            "/backup-jobs",
            Some(&start_body(json!({"Index": index}))),
        )
        .await;
        if refused {
            assert_eq!(
                (
                    status,
                    errortype.as_str(),
                    member(&answered, "Code"),
                    member(&answered, "Message"),
                ),
                (
                    400,
                    INVALID_PARAMETER_VALUE,
                    INDEX_CODE.to_string(),
                    INDEX_MESSAGE.to_string(),
                ),
                "case {case:?} (Index={index:?}): expected the index refusal, got {status} \
                 {answered:?}"
            );
            assert_eq!(
                stored_jobs(&router).await,
                0,
                "case {case:?}: a refused start must mint no backup job"
            );
        } else {
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (200, "<none>"),
                "case {case:?} (Index={index:?}): a listed value must be accepted, got {status} \
                 {answered:?}"
            );
        }
    }
}

/// RULE: the KIND of resource a `RecoveryPointArn` names is decided ahead of the lookup — an
/// ARN of a resource type AWS Backup does not support is refused as that type, while an ARN of
/// a SUPPORTED type that names no stored point is the not-found condition.
#[tokio::test]
async fn a_recovery_point_of_an_unsupported_resource_type_is_refused_as_that_type() {
    // (case, the RecoveryPointArn the restore names, the expected Code and Message). The
    // supported rows span the namespaces this service derives a supported type from
    // (`crate::state`'s `SUPPORTED_RESOURCE_TYPES`, via `resource_type_of`) and Backup's own
    // namespace, which is what the points this service mints are addressed under; the
    // unsupported rows span namespaces that name no type in that catalog.
    let rows: Vec<(&str, String, &str, &str)> = vec![
        (
            "a Lambda function",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:nightly"),
            UNSUPPORTED_TYPE_CODE,
            UNSUPPORTED_TYPE_MESSAGE,
        ),
        (
            "an SQS queue",
            format!("arn:aws:sqs:{REGION}:{ACCOUNT}:orders"),
            UNSUPPORTED_TYPE_CODE,
            UNSUPPORTED_TYPE_MESSAGE,
        ),
        (
            "a KMS key",
            format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/1234abcd-12ab-34cd-56ef-1234567890ab"),
            UNSUPPORTED_TYPE_CODE,
            UNSUPPORTED_TYPE_MESSAGE,
        ),
        (
            "an IAM role",
            format!("arn:aws:iam::{ACCOUNT}:role/service-role/AWSBackupDefaultServiceRole"),
            UNSUPPORTED_TYPE_CODE,
            UNSUPPORTED_TYPE_MESSAGE,
        ),
        (
            "a Backup recovery point this account does not hold",
            format!("arn:aws:backup:{REGION}:{ACCOUNT}:recovery-point:none-such"),
            NOT_FOUND_CODE,
            NOT_FOUND_MESSAGE,
        ),
        (
            "a Backup vault, which is not a recovery point at all",
            format!("arn:aws:backup:{REGION}:{ACCOUNT}:backup-vault:{VAULT}"),
            UNSUPPORTED_TYPE_CODE,
            UNSUPPORTED_TYPE_MESSAGE,
        ),
        (
            "a Backup plan, which is not a recovery point either",
            format!("arn:aws:backup:{REGION}:{ACCOUNT}:backup-plan:00000000-0000-4000-8000-000000000000"),
            UNSUPPORTED_TYPE_CODE,
            UNSUPPORTED_TYPE_MESSAGE,
        ),
        (
            "a DynamoDB table backup",
            format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/demo/backup/01"),
            NOT_FOUND_CODE,
            NOT_FOUND_MESSAGE,
        ),
        (
            "the live DynamoDB table, which is no backup of it",
            format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/demo"),
            UNSUPPORTED_TYPE_CODE,
            UNSUPPORTED_TYPE_MESSAGE,
        ),
        (
            "an EC2 snapshot",
            format!("arn:aws:ec2:{REGION}:{ACCOUNT}:snapshot/snap-0123456789abcdef0"),
            NOT_FOUND_CODE,
            NOT_FOUND_MESSAGE,
        ),
        (
            "an Aurora cluster snapshot",
            format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster-snapshot:orders-2026-01-01"),
            NOT_FOUND_CODE,
            NOT_FOUND_MESSAGE,
        ),
        (
            "the live EBS volume, which is no backup of it",
            format!("arn:aws:ec2:{REGION}:{ACCOUNT}:volume/vol-0123456789abcdef0"),
            UNSUPPORTED_TYPE_CODE,
            UNSUPPORTED_TYPE_MESSAGE,
        ),
        (
            "an EFS file system, whose points are Backup's own",
            format!("arn:aws:elasticfilesystem:{REGION}:{ACCOUNT}:file-system/fs-01"),
            UNSUPPORTED_TYPE_CODE,
            UNSUPPORTED_TYPE_MESSAGE,
        ),
    ];

    for (case, recovery_point_arn, code, message) in rows {
        let router = router();
        vault(&router).await;
        let body = json!({
            "RecoveryPointArn": recovery_point_arn,
            "Metadata": {"targetTableName": "restored"},
            "IamRoleArn": role_arn(),
        });
        let (status, errortype, answered) =
            call_reported(&router, "PUT", "/restore-jobs", Some(&body.to_string())).await;
        assert_eq!(
            (
                status,
                errortype.as_str(),
                member(&answered, "Code"),
                member(&answered, "Message"),
            ),
            (
                400,
                INVALID_PARAMETER_VALUE,
                code.to_string(),
                message.to_string(),
            ),
            "case {case:?} ({recovery_point_arn}): expected {message:?}, got {status} \
             {answered:?}"
        );
        let (status, listed) = call(&router, "GET", "/restore-jobs", None).await;
        assert_eq!(
            (status, listed["RestoreJobs"].as_array().map_or(0, Vec::len)),
            (200, 0),
            "case {case:?}: a refused start must persist no restore job, got {listed:?}"
        );
    }
}

/// RULE, the other member that states the type: a restore OF a resource type AWS Backup does
/// not support is refused as that type ahead of the recovery-point lookup, while a supported
/// one leaves the lookup to answer.
#[tokio::test]
async fn a_restore_of_an_unsupported_resource_type_is_refused_before_the_lookup() {
    // (case, the ResourceType the start names, the expected Code and Message). The supported
    // rows are types the catalog this service publishes lists
    // (`crate::state::SUPPORTED_RESOURCE_TYPES`, which `GetSupportedResourceTypes` reports);
    // the unsupported rows span a service Backup does not protect, a type that is no type at
    // all, and a listed type spelled differently — the catalog is read exactly.
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "a service Backup does not protect",
            "Lambda",
            UNSUPPORTED_TYPE_CODE,
            UNSUPPORTED_TYPE_MESSAGE,
        ),
        (
            "a type that names nothing",
            "Bogus",
            UNSUPPORTED_TYPE_CODE,
            UNSUPPORTED_TYPE_MESSAGE,
        ),
        (
            "a listed type in another case",
            "dynamodb",
            UNSUPPORTED_TYPE_CODE,
            UNSUPPORTED_TYPE_MESSAGE,
        ),
        (
            "a listed type",
            "DynamoDB",
            NOT_FOUND_CODE,
            NOT_FOUND_MESSAGE,
        ),
        (
            "another listed type",
            "CloudFormation",
            NOT_FOUND_CODE,
            NOT_FOUND_MESSAGE,
        ),
    ];

    for (case, resource_type, code, message) in rows {
        let router = router();
        vault(&router).await;
        let body = json!({
            "RecoveryPointArn":
                format!("arn:aws:backup:{REGION}:{ACCOUNT}:recovery-point:none-such"),
            "ResourceType": resource_type,
            "Metadata": {"targetTableName": "restored"},
            "IamRoleArn": role_arn(),
        });
        let (status, errortype, answered) =
            call_reported(&router, "PUT", "/restore-jobs", Some(&body.to_string())).await;
        assert_eq!(
            (
                status,
                errortype.as_str(),
                member(&answered, "Code"),
                member(&answered, "Message"),
            ),
            (
                400,
                INVALID_PARAMETER_VALUE,
                code.to_string(),
                message.to_string(),
            ),
            "case {case:?} (ResourceType={resource_type:?}): expected {message:?}, got {status} \
             {answered:?}"
        );
    }
}

/// RULE, the round trip: a start the window and index rules admit mints a job and a recovery
/// point the reads report, so the refusals above are about the values and not about the call.
#[tokio::test]
async fn a_start_inside_every_window_and_index_rule_is_stored_and_read_back() {
    let router = router();
    vault(&router).await;
    let (status, started) = start_job(
        &router,
        &start_body(json!({
            "StartWindowMinutes": MIN_START_WINDOW_MINUTES,
            "CompleteWindowMinutes": MIN_START_WINDOW_MINUTES + 60,
            "Index": "ENABLED",
        })),
    )
    .await;
    assert_eq!(
        (status, error_code(&started).as_str()),
        (200, "<none>"),
        "the accepted start must answer 200, got {status} {started:?}"
    );
    let job_id = string_at(&started, "BackupJobId");
    assert!(
        !job_id.is_empty(),
        "the accepted start must answer with a BackupJobId, got {started:?}"
    );
    let (status, read) = call(&router, "GET", &format!("/backup-jobs/{job_id}"), None).await;
    assert_eq!(
        (status, string_at(&read, "BackupJobId")),
        (200, job_id.clone()),
        "DescribeBackupJob must report the job the start minted, got {status} {read:?}"
    );
    assert_eq!(
        string_at(&read, "RecoveryPointArn"),
        string_at(&started, "RecoveryPointArn"),
        "the stored job must report the recovery point the start answered with, got {read:?}"
    );
}
