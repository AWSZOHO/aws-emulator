// SPDX-License-Identifier: CC0-1.0

//! The probe a client makes to decide that the role a bucket's replication configuration will
//! name is USABLE — `sts:AssumeRole` on the role IAM has just created, then a bucket-level read
//! of the source with the credentials that assume minted.
//!
//! The rule under test: **a role is usable the moment IAM creates it, and what the first call
//! made with a session of it is answered is decided by that role's own grants and nothing
//! else.** There is no settling span between `CreateRole`/`PutRolePolicy` and the mint, and
//! none between the mint and the call: "the temporary security credentials ... can be used to
//! make API calls to any Amazon Web Services service with the following exception"
//! (`AssumeRole`) says what a session may do, not when it starts being able to do it. So a
//! bucket-level read the role's own document allows is served on that FIRST call, and one it
//! does not allow is refused HTTP 403 `AccessDenied` carrying IAM's sentence for a request no
//! readable grant reaches — never a refusal that would make a client back off and try again.
//!
//! Why this crate owns it: the sequence the Amazon S3 User Guide prescribes for replication
//! (*Setting up permissions for replication*) is to create the role with the replication
//! grants, confirm it is usable, and only then `PutBucketReplication`. The confirmation step
//! is a read of the SOURCE BUCKET — `s3:GetBucketVersioning`, `s3:ListBucket` and
//! `s3:GetReplicationConfiguration` are the bucket-level actions that policy names — so it is
//! Amazon S3 that has to answer it, and a client that pays a retry for it pays that retry once
//! per bucket it sets up. The SIGNED form of the same readiness rule, over IAM's own surface,
//! is `service-com-amazonaws-sts-awssecuritytokenservicev20110615`'s
//! `just_created_role_is_usable_at_once`; what is this suite's own is the Amazon S3
//! bucket-level leg of the probe and the role's own grants deciding it.
//!
//! The rows differ along what the rule generalises over: WHICH bucket-level action the probe
//! makes, whether the role's own document names that action, and whether the bucket the call
//! addresses is the one the document names — so a row that is served is served because of the
//! grant and not because the call is a read. Each row makes exactly ONE call with the minted
//! session, so nothing here loops and a row that needed a second attempt could not be written
//! without changing the suite.
//!
//! Every call goes through the harness the session suites of this crate share
//! ([`super::role_session_object_authorization::Emulator`]): a router holding S3 beside the two
//! services a decision about a session's call reads from, over one shared engine, so the role,
//! its inline policy and the session are made with those services' own operations (`CreateRole`,
//! `PutRolePolicy` and `AssumeRole`) and each S3 request is presented with the session's own
//! access key id, which is where this emulator reads who is calling.

use serde_json::json;

use super::role_session_object_authorization::{
    body_text, denial_message, identity_document, no_grant, xml_element, Emulator,
};

/// The access-key id standing for the account's own published credential, which writes the
/// fixtures: neither STS nor IAM holds a record of it, so it resolves to the account's ambient
/// identity.
const ACCOUNT_KEY: &str = "AKIDEMULATOR";

/// The role the probe is made for, and the session name the mint carries.
const ROLE_NAME: &str = "s3-replication-readiness-role";
/// See [`ROLE_NAME`].
const SESSION_NAME: &str = "readiness";

/// The source bucket the replication grant names at the bucket level, and the destination,
/// which that grant names only at the OBJECT level.
const SOURCE: &str = "replication-readiness-source";
/// See [`SOURCE`].
const DESTINATION: &str = "replication-readiness-destination";

/// The code S3 answers an authorization refusal with, and the status it carries (Amazon S3
/// "Error responses": `AccessDenied`, HTTP 403).
const ACCESS_DENIED: &str = "AccessDenied";

/// The bucket-level actions the Amazon S3 User Guide's replication role policy names on the
/// SOURCE bucket (*Setting up permissions for replication*) — the reads a readiness probe can
/// be made of.
const GET_REPLICATION_CONFIGURATION: &str = "s3:GetReplicationConfiguration";
/// See [`GET_REPLICATION_CONFIGURATION`].
const LIST_BUCKET: &str = "s3:ListBucket";
/// See [`GET_REPLICATION_CONFIGURATION`].
const GET_BUCKET_VERSIONING: &str = "s3:GetBucketVersioning";

/// A bucket-level read that policy does NOT name, which is the boundary of the grant.
const GET_BUCKET_TAGGING: &str = "s3:GetBucketTagging";

/// The id of the rule the configuration under test installs, which the configuration read must
/// report back.
const RULE_ID: &str = "readiness";

/// The `VersioningConfiguration$Status` the two buckets are created with, which the versioning
/// read must report back.
const VERSIONING_ENABLED: &str = "Enabled";

/// `PUT /<bucket>` then `PUT /<bucket>?versioning` with `Enabled`, through the shared harness's
/// own two set-up calls — the state a replication configuration requires of a source and of a
/// destination.
async fn versioned_bucket(emulator: &Emulator, bucket: &str) {
    emulator.create_bucket(bucket).await;
    emulator.enable_versioning(bucket).await;
}

/// The ARN of a bucket — S3's own form, which carries neither a Region nor an account, and the
/// resource a BUCKET-level action is authorized against.
fn bucket_arn(bucket: &str) -> String {
    format!("arn:aws:s3:::{bucket}")
}

/// The grant the Amazon S3 User Guide puts on a replication role: the bucket-level reads on the
/// SOURCE itself, the version-level reads on its objects, and the replica writes at the
/// destination's objects. Nothing in it names the DESTINATION bucket itself, which is what makes
/// a bucket-level read of the destination a row of its own.
fn replication_grant() -> String {
    identity_document(vec![
        json!({
            "Effect": "Allow",
            "Action": [
                GET_REPLICATION_CONFIGURATION,
                LIST_BUCKET,
                GET_BUCKET_VERSIONING,
            ],
            "Resource": bucket_arn(SOURCE),
        }),
        json!({
            "Effect": "Allow",
            "Action": ["s3:GetObjectVersionForReplication", "s3:GetObjectVersionAcl"],
            "Resource": format!("{}/*", bucket_arn(SOURCE)),
        }),
        json!({
            "Effect": "Allow",
            "Action": ["s3:ReplicateObject", "s3:ReplicateDelete"],
            "Resource": format!("{}/*", bucket_arn(DESTINATION)),
        }),
    ])
}

/// One probe a client can make with the minted session: the sub-resource it addresses, the IAM
/// action that request is authorized under, the bucket it is about, whether the role's own
/// document reaches it, and — for a row that is served — one element of the state the read must
/// answer, so a served row proves the read reported the bucket's own state rather than only
/// that it was not refused.
struct Row {
    case: &'static str,
    /// The addressed sub-resource, appended to `/<bucket>`.
    query: &'static str,
    action: &'static str,
    bucket: &'static str,
    served: bool,
    /// `(element, text)` the served answer's document must carry, or `None` for a refused row.
    reads: Option<(&'static str, &'static str)>,
}

/// The table: each bucket-level action the replication grant names on the source, the same
/// action on a bucket it does not name, and an action it does not name at all.
const ROWS: &[Row] = &[
    Row {
        case: "the configuration read the grant names on the source",
        query: "?replication",
        action: GET_REPLICATION_CONFIGURATION,
        bucket: SOURCE,
        served: true,
        // The id of the rule the configuration below installs.
        reads: Some(("ID", RULE_ID)),
    },
    Row {
        case: "the listing the grant names on the source",
        query: "?list-type=2",
        action: LIST_BUCKET,
        bucket: SOURCE,
        served: true,
        // `ListBucketResult$Name` is the bucket the listing was taken over.
        reads: Some(("Name", SOURCE)),
    },
    Row {
        case: "the versioning read the grant names on the source",
        query: "?versioning",
        action: GET_BUCKET_VERSIONING,
        bucket: SOURCE,
        served: true,
        // The state `PutBucketVersioning` recorded on the bucket.
        reads: Some(("Status", VERSIONING_ENABLED)),
    },
    Row {
        case: "the same listing on a bucket the grant does not name",
        query: "?list-type=2",
        action: LIST_BUCKET,
        bucket: DESTINATION,
        served: false,
        reads: None,
    },
    Row {
        case: "a bucket-level read the grant does not name at all",
        query: "?tagging",
        action: GET_BUCKET_TAGGING,
        bucket: SOURCE,
        served: false,
        reads: None,
    },
];

/// RULE: the session `sts:AssumeRole` mints from a role IAM created a moment ago has its FIRST
/// bucket-level call answered by that role's own grants — served where the grant reaches it,
/// refused 403 `AccessDenied` where it does not — with no propagation wait and no retry
/// anywhere in the sequence.
#[tokio::test]
async fn a_just_created_replication_roles_session_is_answered_by_its_grants_on_the_first_call() {
    let emulator = Emulator::new();
    versioned_bucket(&emulator, SOURCE).await;
    versioned_bucket(&emulator, DESTINATION).await;

    // A configuration on the source, so the read the grant names has something to answer. The
    // role it names is this very role, which is the state a client reaches this probe from.
    let account = engine::emulator_account_id();
    let role_arn = format!("arn:aws:iam::{account}:role/{ROLE_NAME}");
    let configuration = format!(
        "<ReplicationConfiguration><Role>{role_arn}</Role>\
         <Rule><ID>{RULE_ID}</ID><Status>Enabled</Status>\
         <DeleteMarkerReplication><Status>Disabled</Status></DeleteMarkerReplication>\
         <Destination><Bucket>{}</Bucket></Destination></Rule>\
         </ReplicationConfiguration>",
        bucket_arn(DESTINATION)
    );
    let configured = emulator
        .s3(
            ACCOUNT_KEY,
            "PUT",
            &format!("/{SOURCE}?replication"),
            configuration.as_bytes(),
        )
        .await;
    assert_eq!(
        configured.status,
        200,
        "setup: the replication configuration must be accepted, got {} with {}",
        configured.status,
        body_text(&configured)
    );

    // The role and its grant — then the mint, with nothing in between.
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {
                "Service": "s3.amazonaws.com",
                "AWS": format!("arn:aws:iam::{account}:root"),
            },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, body) = emulator
        .query(
            "iam",
            "2010-05-08",
            "CreateRole",
            &[
                ("RoleName", ROLE_NAME.to_string()),
                ("AssumeRolePolicyDocument", trust),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: creating the replication role must succeed, got {status} with {body}"
    );
    let (status, body) = emulator
        .query(
            "iam",
            "2010-05-08",
            "PutRolePolicy",
            &[
                ("RoleName", ROLE_NAME.to_string()),
                ("PolicyName", "replication".to_string()),
                ("PolicyDocument", replication_grant()),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "setup: embedding the replication grant must succeed, got {status} with {body}"
    );

    let (status, body) = emulator
        .query(
            "sts",
            "2011-06-15",
            "AssumeRole",
            &[
                ("RoleArn", role_arn.clone()),
                ("RoleSessionName", SESSION_NAME.to_string()),
            ],
        )
        .await;
    assert_eq!(
        status, 200,
        "a role that exists must be assumable at once, got {status}"
    );
    // Read out of the mint only the two values this suite calls with and asserts on. The rest
    // of that answer is the credential's secret half, which is never put in a message.
    let access_key_id =
        xml_element(&body, "AccessKeyId").expect("AssumeRole must answer an AccessKeyId");
    let session_arn = xml_element(&body, "Arn").expect("AssumeRole must answer the session Arn");

    for row in ROWS {
        let case = row.case;
        let answer = emulator
            .s3(
                &access_key_id,
                "GET",
                &format!("/{}{}", row.bucket, row.query),
                b"",
            )
            .await;
        let answered = body_text(&answer);
        if row.served {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: a read the role's own grant reaches must be served on the \
                 session's first call, got {} with {answered}",
                answer.status
            );
            if let Some((element, expected)) = row.reads {
                assert_eq!(
                    answer.element(element).as_deref(),
                    Some(expected),
                    "case {case:?}: the served read must report the bucket's own state in \
                     <{element}>, got {answered}"
                );
            }
        } else {
            assert_eq!(
                answer.status, 403,
                "case {case:?}: a read no grant of the role reaches must be refused, got {} \
                 with {answered}",
                answer.status
            );
            assert_eq!(
                answer.error_code(),
                ACCESS_DENIED,
                "case {case:?}: expected the {ACCESS_DENIED} code, got {answered}"
            );
            assert_eq!(
                answer.error_message(),
                denial_message(
                    &session_arn,
                    row.action,
                    &bucket_arn(row.bucket),
                    &no_grant(row.action),
                ),
                "case {case:?}: expected the refusal to name the session, the action and the \
                 resource, got {answered}"
            );
        }
    }
}
