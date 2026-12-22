// SPDX-License-Identifier: CC0-1.0

//! A `DeleteApplicationVersion` whose source-bundle delete object storage REFUSES
//! reports the refusal object storage answered, not just the status it answered with.
//!
//! The rule under test: when `DeleteSourceBundle=true` and the Amazon S3 delete of the
//! version's bundle is refused, the modelled `SourceBundleDeletionException` carries the
//! refusal sentence the object store itself worded — who was refused, which action, on
//! which resource and which policy in force decided it — followed by the bucket and the
//! key of the bundle that was left behind, and the version record still goes.
//!
//! The suite mounts the S3 service beside Elastic Beanstalk on ONE engine
//! ([`Emulator::with_object_storage`]) — what the assembled emulator does — and puts the
//! bucket policy that refuses the delete through the S3 front door, so the refusal the
//! version delete reports is one object storage really took. The rows span what the rule
//! generalises over: the shape of the key the deny names (flat, nested, deeply nested)
//! and the breadth of the deny (one object, every object of the bucket). The second test
//! spans the other thing it generalises over — WHERE the deny was decided — by denying
//! the same action in the caller's own identity-based policies instead.

use crate::harness::Emulator;

/// The bucket the guarded bundles live in.
const BUCKET: &str = "eb-bundle-deletion-denied";

/// The first bytes of a zip archive, which is what a source bundle is.
const ARCHIVE: &[u8] = b"PK\x03\x04";

/// The principal every refusal of this emulator names: the identity
/// `sts:GetCallerIdentity` reports for the credential a request presents, which is what
/// the in-process delete of a bundle is made under.
fn caller() -> String {
    format!(
        "arn:aws:iam::{}:user/emulator",
        crate::lifecycle::account()
    )
}

/// One guarded bundle a delete is driven over.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The key the version's bundle is stored under.
    key: &'static str,
    /// The `Resource` the bucket policy's deny names — the object itself, or every
    /// object of the bucket.
    denied_resource: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        // The shape of the recorded case: one object under a one-level prefix.
        case: "a deny of the bundle under a one-level prefix",
        key: "guarded/app.zip",
        denied_resource: "guarded/app.zip",
    },
    Row {
        case: "a deny of a flat key",
        key: "app.zip",
        denied_resource: "app.zip",
    },
    Row {
        case: "a deny of a deeply nested key",
        key: "builds/2026/06/app-1.2.3.war",
        denied_resource: "builds/2026/06/app-1.2.3.war",
    },
    Row {
        case: "a deny of every object of the bucket",
        key: "any/bundle.zip",
        denied_resource: "*",
    },
];

/// The bucket policy that explicitly denies deleting `resource` in [`BUCKET`].
fn deny_delete_policy(resource: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Sid\":\"DenyBundleDelete\",\
         \"Effect\":\"Deny\",\"Principal\":\"*\",\"Action\":\"s3:DeleteObject\",\
         \"Resource\":\"arn:aws:s3:::{BUCKET}/{resource}\"}}]}}"
    )
}

/// Store the bundle at `key`, put `policy` on its bucket, and register an application
/// version built from it.
async fn given_guarded_version(
    emulator: &Emulator,
    case: &str,
    application: &str,
    label: &str,
    key: &str,
    policy: &str,
) {
    emulator.put_object(BUCKET, key, ARCHIVE).await;
    let policied = emulator
        .s3("PUT", &format!("/{BUCKET}?policy"), policy.as_bytes())
        .await;
    assert!(
        (200..300).contains(&policied),
        "case {case:?}: expected the bucket policy to be stored, S3 answered {policied}"
    );
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", application)])
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: expected 200 from CreateApplication, got {} and body {}",
        created.status, created.body
    );
    let version = emulator
        .call(
            "CreateApplicationVersion",
            &[
                ("ApplicationName", application),
                ("VersionLabel", label),
                ("SourceBundle.S3Bucket", BUCKET),
                ("SourceBundle.S3Key", key),
            ],
        )
        .await;
    assert_eq!(
        version.status, 200,
        "case {case:?}: expected 200 from CreateApplicationVersion, got {} and body {}",
        version.status, version.body
    );
}

/// The version labels `DescribeApplicationVersions` reports for `application`.
async fn stored_labels(emulator: &Emulator, application: &str) -> Vec<String> {
    emulator
        .call(
            "DescribeApplicationVersions",
            &[("ApplicationName", application)],
        )
        .await
        .values_at("ApplicationVersions/member/VersionLabel")
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// RULE: a source-bundle delete object storage refuses is reported with the refusal that
/// service worded — the principal, the action, the object and the policy that decided it
/// — and the bundle's own bucket and key, under HTTP 400 `SourceBundleDeletionFailure`,
/// while the version record stays removed.
#[tokio::test]
async fn a_refused_bundle_delete_reports_the_refusal_object_storage_answered() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::with_object_storage();
        given_guarded_version(
            &emulator,
            case,
            "denied-bundle-app",
            "v1",
            row.key,
            &deny_delete_policy(row.denied_resource),
        )
        .await;

        let refused = emulator
            .call(
                "DeleteApplicationVersion",
                &[
                    ("ApplicationName", "denied-bundle-app"),
                    ("VersionLabel", "v1"),
                    ("DeleteSourceBundle", "true"),
                ],
            )
            .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400 from DeleteApplicationVersion, got {} and body {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            "SourceBundleDeletionFailure",
            "case {case:?}: unexpected error code in body {}",
            refused.body
        );

        let message = refused.error_message();
        let expected = format!(
            "Application version deleted but unable to delete S3 source bundle: User: {} is \
             not authorized to perform: s3:DeleteObject on resource: \
             \"arn:aws:s3:::{BUCKET}/{}\" with an explicit deny in a resource-based policy: \
             S3Bucket={BUCKET}, S3Key={}",
            caller(),
            row.key,
            row.key
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

        // "The application version was deleted successfully": the record is gone even
        // though its bundle could not be.
        let labels = stored_labels(&emulator, "denied-bundle-app").await;
        assert!(
            labels.is_empty(),
            "case {case:?}: the version record must stay removed, got {labels:?}"
        );
    }
}

/// RULE, the other half: the refusal is reported the same way wherever the deny was
/// decided — a delete the CALLER's own identity-based policies refuse is reported with
/// the statement this service's one authorization gate words, and the bundle's location
/// after it.
#[tokio::test]
async fn a_delete_the_callers_own_policies_refuse_is_reported_the_same_way() {
    let case = "an explicit deny of s3:DeleteObject in the caller's identity policies";
    let emulator = Emulator::with_identity_services();
    crate::request_authorization::given_session(
        &emulator,
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::SessionPolicies::default(
        ),
    );
    crate::request_authorization::given_role_policy(
        &emulator,
        Some(&crate::request_authorization::allow_everything_but(
            "\"s3:DeleteObject\"",
        )),
    );

    let key = "guarded/caller-denied.zip";
    emulator.put_object(BUCKET, key, ARCHIVE).await;
    for (action, params) in [
        ("CreateApplication", vec![("ApplicationName", "caller-denied-app")]),
        (
            "CreateApplicationVersion",
            vec![
                ("ApplicationName", "caller-denied-app"),
                ("VersionLabel", "v1"),
                ("SourceBundle.S3Bucket", BUCKET),
                ("SourceBundle.S3Key", key),
            ],
        ),
    ] {
        let answered = emulator
            .call_as(
                crate::request_authorization::SESSION_KEY_ID,
                crate::harness::TEST_REGION,
                action,
                &params,
            )
            .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected 200 from {action}, got {} and body {}",
            answered.status, answered.body
        );
    }

    let refused = emulator
        .call_as(
            crate::request_authorization::SESSION_KEY_ID,
            crate::harness::TEST_REGION,
            "DeleteApplicationVersion",
            &[
                ("ApplicationName", "caller-denied-app"),
                ("VersionLabel", "v1"),
                ("DeleteSourceBundle", "true"),
            ],
        )
        .await;
    assert_eq!(
        refused.status, 400,
        "case {case:?}: expected HTTP 400 from DeleteApplicationVersion, got {} and body {}",
        refused.status, refused.body
    );
    assert_eq!(
        refused.error_code(),
        "SourceBundleDeletionFailure",
        "case {case:?}: unexpected error code in body {}",
        refused.body
    );
    let message = refused.error_message();
    let expected = format!(
        "Application version deleted but unable to delete S3 source bundle: User: {} is not \
         authorized to perform: s3:DeleteObject on resource: arn:aws:s3:::{BUCKET}/{key} with an \
         explicit deny in an identity-based policy: S3Bucket={BUCKET}, S3Key={key}",
        crate::request_authorization::session_arn()
    );
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );

    // The object is still there: a delete nothing was allowed to make did not happen.
    let still_there = emulator.s3("HEAD", &format!("/{BUCKET}/{key}"), b"").await;
    assert_eq!(
        still_there, 200,
        "case {case:?}: the bundle must still be stored, HeadObject answered {still_there}"
    );
}
