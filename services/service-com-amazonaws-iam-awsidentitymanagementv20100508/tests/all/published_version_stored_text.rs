// SPDX-License-Identifier: CC0-1.0

//! What `GetPolicyVersion` serves for a policy AWS OWNS: the version AWS publishes as that
//! policy's default, that version's own instant, and the document TEXT as AWS stores it.
//!
//! RULE: a read of an AWS-managed policy's version answers from that policy's published
//! catalog data, so
//!
//! * the version `GetPolicy` names as the default resolves with HTTP 200 and
//!   `IsDefaultVersion` set, whatever number AWS has revised the policy up to \u2014 a 404
//!   `NoSuchEntity` is right only for a version AWS does not publish;
//! * `PolicyVersion$CreateDate` is the instant that version came into being, which for the
//!   default version is the instant the policy was last revised \u2014 `Policy$UpdateDate`, "the
//!   date and time when the policy was last updated" \u2014 and not some other instant of the
//!   policy's history;
//! * `PolicyVersion$Document` is the stored TEXT of that version: the bytes AWS holds,
//!   which belong to the POLICY \u2014 one member of an object per line, a space after each
//!   member's name, and the indentation AWS stores that policy's text with \u2014 and never an
//!   equivalent document re-serialized by whatever serves it, since a client that hashes,
//!   diffs or byte-compares a managed policy's document compares those bytes.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the path
//! the policy is published under, how far AWS has revised it (a policy still at its first
//! version, and ones revised into the single and the double digits), whether its document
//! has one statement or several, which of the two indentations AWS stores its text at, and
//! whether its text is carried here at all.
//!
//! The awsQuery harness (`router`, `call`, `element`, `document_element`, `error_code`) is
//! the one `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::user_lifecycle::{call, document_element, element, error_code, router};

/// One row: a policy of AWS's catalog, the version AWS publishes as its default, and the
/// instant that version came into being.
///
/// SOURCE: the published data of these policies \u2014 the version each is currently published
/// at and the instant of that revision \u2014 written out here rather than read off the catalog,
/// so a catalog entry that falls behind the version AWS publishes fails this suite instead
/// of agreeing with itself.
struct Published {
    path: &'static str,
    policy_name: &'static str,
    /// `Policy$DefaultVersionId`: the version AWS marks as the policy's default.
    default_version_id: &'static str,
    /// `PolicyVersion$CreateDate` of that version, which is also `Policy$UpdateDate`.
    created: &'static str,
}

/// The rows. They differ in the path AWS files the policy under, in how far AWS has revised
/// it (a first version, a mid single digit, and three well into the double digits), and in
/// whether this project carries the policy's text.
const PUBLISHED: &[Published] = &[
    // Never revised: the default is its first version, and the version's instant is the
    // instant the policy was published.
    Published {
        path: "/",
        policy_name: "AdministratorAccess",
        default_version_id: "v1",
        created: "2015-02-06T18:39:46Z",
    },
    Published {
        path: "/service-role/",
        policy_name: "AWSLambdaSQSQueueExecutionRole",
        default_version_id: "v1",
        created: "2018-06-14T21:50:45Z",
    },
    // Revised a few times.
    Published {
        path: "/",
        policy_name: "AmazonS3ReadOnlyAccess",
        default_version_id: "v3",
        created: "2023-08-10T21:31:39Z",
    },
    Published {
        path: "/",
        policy_name: "AmazonEKSWorkerNodePolicy",
        default_version_id: "v3",
        created: "2023-11-27T00:06:13Z",
    },
    // Revised well past a single digit: the version number a stale catalog is behind on.
    Published {
        path: "/",
        policy_name: "PowerUserAccess",
        default_version_id: "v12",
        created: "2026-02-12T17:59:14Z",
    },
    Published {
        path: "/",
        policy_name: "AmazonEKSClusterPolicy",
        default_version_id: "v10",
        created: "2026-02-12T17:58:15Z",
    },
    Published {
        path: "/",
        policy_name: "CloudWatchLogsFullAccess",
        default_version_id: "v8",
        created: "2026-02-12T18:00:33Z",
    },
    // A policy whose text this project has not read: its version still resolves, carrying
    // no document rather than one invented for it.
    Published {
        path: "/",
        policy_name: "AmazonSageMakerFullAccess",
        default_version_id: "v29",
        created: "2026-02-12T17:58:32Z",
    },
];

/// The ARN AWS publishes a managed policy under: `arn:aws:iam::aws:policy<path><name>`.
fn published_arn(path: &str, policy_name: &str) -> String {
    format!("arn:aws:iam::aws:policy{path}{policy_name}")
}

/// `GetPolicyVersion` for one version of `arn`.
async fn get_policy_version(
    router: &MultiServiceRouter,
    arn: &str,
    version_id: &str,
) -> (u16, String) {
    call(
        router,
        "GetPolicyVersion",
        &[("PolicyArn", arn), ("VersionId", version_id)],
    )
    .await
}

/// RULE: the version AWS publishes as a policy's default resolves with 200, flagged as the
/// default, carrying that version's own instant — and `GetPolicy` names the same version.
#[tokio::test]
async fn the_published_default_version_resolves_with_its_own_instant() {
    let router = router();

    for row in PUBLISHED {
        let arn = published_arn(row.path, row.policy_name);
        let case = arn.clone();

        let (status, read) = call(&router, "GetPolicy", &[("PolicyArn", arn.as_str())]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicy must serve a published policy, got {status}: {read}"
        );
        let named = element(&read, "DefaultVersionId");
        assert_eq!(
            named, row.default_version_id,
            "case {case:?}: expected the version AWS publishes as the default, got {named:?}"
        );
        let updated = element(&read, "UpdateDate");
        assert_eq!(
            updated, row.created,
            "case {case:?}: expected the instant of the published revision, got {updated:?}"
        );

        let (status, body) = get_policy_version(&router, &arn, row.default_version_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the version AWS publishes must resolve, got {status}: {body}"
        );
        let served = element(&body, "VersionId");
        assert_eq!(
            served, row.default_version_id,
            "case {case:?}: expected the version asked for, got {served:?}"
        );
        let is_default = element(&body, "IsDefaultVersion");
        assert_eq!(
            is_default, "true",
            "case {case:?}: the policy's default version reports itself as the default, got \
             {is_default:?}"
        );
        let created = element(&body, "CreateDate");
        assert_eq!(
            created, row.created,
            "case {case:?}: expected the instant this version came into being, got {created:?}"
        );
    }

    // The rows are not one version repeated: the catalog publishes policies at different
    // version numbers, as AWS's own catalog does.
    let numbers: ::std::collections::BTreeSet<&str> = PUBLISHED
        .iter()
        .map(|row| row.default_version_id)
        .collect();
    assert!(
        numbers.len() > 3,
        "expected each policy's own published version, got {numbers:?}"
    );
}

/// RULE: a version AWS does not publish for the policy is the one case `NoSuchEntity`
/// answers — the version just past the published default, and one far past it.
#[tokio::test]
async fn only_a_version_aws_does_not_publish_is_refused() {
    let router = router();

    for row in PUBLISHED {
        let arn = published_arn(row.path, row.policy_name);
        let published = row
            .default_version_id
            .trim_start_matches('v')
            .parse::<u32>()
            .unwrap_or_else(|error| {
                panic!("case {arn:?}: a version id is v followed by a number: {error}")
            });

        for unpublished in [published + 1, published + 97] {
            let version_id = format!("v{unpublished}");
            let case = format!("{arn} {version_id}");
            let (status, body) = get_policy_version(&router, &arn, &version_id).await;
            assert_eq!(
                status, 404,
                "case {case:?}: a version AWS does not publish is refused, got {status}: {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, "NoSuchEntity",
                "case {case:?}: expected the modelled missing-entity code, got {code:?}"
            );
        }
    }
}

/// The text AWS stores for two policies of its catalog, written out byte for byte: one
/// held at the tab indentation AWS's policy tooling writes, one at the two spaces the
/// oldest entries are held at.
///
/// SOURCE: the document AWS serves for these policies. The rows anchor BOTH stored
/// layouts, so a reader that imposed one of them on the whole catalog fails here.
const STORED_TEXT: &[(&str, &str, &str)] = &[
    (
        "/",
        "AmazonS3ReadOnlyAccess",
        "{\n\t\"Version\": \"2012-10-17\",\n\t\"Statement\": [\n\t\t{\n\t\t\t\"Effect\": \
         \"Allow\",\n\t\t\t\"Action\": [\n\t\t\t\t\"s3:Get*\",\n\t\t\t\t\"s3:List*\",\n\t\t\t\t\
         \"s3:Describe*\",\n\t\t\t\t\"s3-object-lambda:Get*\",\n\t\t\t\t\
         \"s3-object-lambda:List*\"\n\t\t\t],\n\t\t\t\"Resource\": \"*\"\n\t\t}\n\t]\n}",
    ),
    (
        "/service-role/",
        "AWSLambdaSQSQueueExecutionRole",
        "{\n  \"Version\": \"2012-10-17\",\n  \"Statement\": [\n    {\n      \"Effect\": \
         \"Allow\",\n      \"Action\": [\n        \"sqs:ReceiveMessage\",\n        \
         \"sqs:DeleteMessage\",\n        \"sqs:GetQueueAttributes\",\n        \
         \"logs:CreateLogGroup\",\n        \"logs:CreateLogStream\",\n        \
         \"logs:PutLogEvents\"\n      ],\n      \"Resource\": \"*\"\n    }\n  ]\n}",
    ),
];

/// RULE: the document served for a published version is that policy's stored TEXT, the
/// bytes AWS holds — so two policies stored at different indentations are served at their
/// own, and neither is the compact writing of the same statements.
#[tokio::test]
async fn a_served_document_is_the_text_aws_stores_for_that_policy() {
    let router = router();

    for (path, policy_name, stored) in STORED_TEXT {
        let arn = published_arn(path, policy_name);
        let case = arn.clone();
        let entry = state::aws_managed_policy(&arn)
            .unwrap_or_else(|| panic!("case {case:?}: the catalog must publish this policy"));

        let (status, body) = get_policy_version(&router, &arn, entry.default_version_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the published version must resolve, got {status}: {body}"
        );
        let document = document_element(&body, "Document");
        assert_eq!(
            &document, stored,
            "case {case:?}: expected the text AWS stores for this policy, got {document:?}"
        );

        // And the wire form carries that indentation encoded, which is what a client
        // comparing the document AWS returns reads.
        let encoded = element(&body, "Document");
        let encoded_indent = if stored.contains('\t') { "%09" } else { "%20%20" };
        assert!(
            encoded.contains("%0A") && encoded.contains(encoded_indent),
            "case {case:?}: the RFC 3986 form carries %0A and {encoded_indent}, got {encoded:?}"
        );
    }

    // The two rows really are stored differently: one tab-indented, one two-space
    // indented, so the suite is not asserting one layout twice.
    let tabbed = STORED_TEXT
        .iter()
        .filter(|(_, _, stored)| stored.contains('\t'))
        .count();
    assert_eq!(
        tabbed,
        1,
        "expected one tab-stored row and one two-space-stored row, got {tabbed} tab-stored"
    );
}
