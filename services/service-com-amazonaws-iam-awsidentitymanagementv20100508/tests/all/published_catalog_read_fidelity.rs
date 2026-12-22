// SPDX-License-Identifier: CC0-1.0

//! What a read of a policy AWS OWNS reports about it, end to end over the awsQuery wire:
//! the DESCRIPTION AWS publishes for the policy, and the policy DOCUMENT as AWS stores
//! it.
//!
//! RULE: a policy in AWS's own namespace (`arn:aws:iam::aws:policy/…`) is published by
//! AWS, so every member a read reports is that policy's own published datum — including
//! `Policy$Description`, "a friendly description of the policy", which "is included in
//! the response to the GetPolicy operation. It is not included in the response to the
//! ListPolicies operation" — and `PolicyVersion$Document` is the stored document TEXT,
//! returned URL-encoded per RFC 3986: the bytes AWS holds for THAT policy's version (one
//! member of an object per line, a space after each member's name, and the indentation
//! AWS stores that policy's text with — a tab per nesting level for the entries its policy
//! tooling wrote, two spaces for the oldest ones), not an equivalent document written out
//! again by whatever serves it. A client that hashes, diffs or displays a managed policy's
//! text compares those bytes.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over: the
//! path the policy is published under, the shape of its document (one statement, a
//! statement carrying a list of actions, several statements), which of the two stored
//! indentations the policy is held at, the length and punctuation of the published
//! description, a catalog entry whose description this project has not read, and the
//! operation doing the reading.
//!
//! The awsQuery harness (`router`, `call`, `element`, `document_element`) is the one
//! `tests/all/user_lifecycle.rs` owns and every suite in this crate shares.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;

use crate::role_lifecycle::optional;
use crate::user_lifecycle::{call, document_element, element, router};

/// The ARN AWS publishes a managed policy under: `arn:aws:iam::aws:policy<path><name>`.
fn published_arn(path: &str, policy_name: &str) -> String {
    format!("arn:aws:iam::aws:policy{path}{policy_name}")
}

/// The description AWS publishes for a policy of its catalog, written out here rather
/// than read off the catalog so that a description that drifts fails this suite.
///
/// SOURCE: the AWS Managed Policy Reference (the per-policy pages of the IAM User
/// Guide), which publishes each policy's description beside its document. The rows
/// differ in the path the policy is published under, in the length of the sentence, in
/// whether AWS closes it with a period, and in whether the policy has a published
/// description at all — and they include policies no recorded trace reads.
const DESCRIPTIONS: &[(&str, &str, Option<&str>)] = &[
    (
        "/",
        "AdministratorAccess",
        Some("Provides full access to AWS services and resources."),
    ),
    (
        "/",
        "ReadOnlyAccess",
        Some("Provides read-only access to AWS services and resources."),
    ),
    (
        "/",
        "PowerUserAccess",
        Some(
            "Provides full access to AWS services and resources, but does not allow management \
             of Users and groups.",
        ),
    ),
    (
        "/",
        "AmazonSSMManagedInstanceCore",
        Some(
            "The policy for Amazon EC2 Role to enable AWS Systems Manager service core \
             functionality.",
        ),
    ),
    (
        "/",
        "CloudWatchLambdaInsightsExecutionRolePolicy",
        Some("Policy required for the Lambda Insights Extension"),
    ),
    // Named by no recorded trace: a description AWS writes with no closing period, and
    // two the console-style families carry.
    (
        "/",
        "AWSXrayWriteOnlyAccess",
        Some("AWS X-Ray write only managed policy"),
    ),
    (
        "/",
        "AmazonSQSFullAccess",
        Some("Provides full access to Amazon SQS via the AWS Management Console."),
    ),
    (
        "/",
        "IAMReadOnlyAccess",
        Some("Provides read only access to IAM via the AWS Management Console."),
    ),
    // Published under AWS's service-role path rather than at the account root.
    (
        "/service-role/",
        "AWSLambdaBasicExecutionRole",
        Some("Provides write permissions to CloudWatch Logs."),
    ),
    // A policy AWS publishes whose description this project has not read: the member is
    // absent rather than carrying prose invented for it.
    ("/", "AmazonAPIGatewayAdministrator", None),
];

/// Catalog policies whose document the catalog carries, spanning the document shapes a
/// read has to serve and both indentations AWS stores a document at — paired with the
/// indentation of ONE nesting level of that policy's stored text.
///
/// SOURCE: `state::AWS_MANAGED_POLICIES`, read for the content each entry carries, and the
/// text AWS serves for the policy, read for the indentation it is stored at.
const DOCUMENTS: &[(&str, &str, &str)] = &[
    // One statement whose values are single strings, stored two spaces per level.
    ("/", "AdministratorAccess", "  "),
    // A statement whose `Action` is a list.
    ("/", "AmazonS3FullAccess", "  "),
    // The same family's read-only half, stored at the tab AWS's policy tooling writes.
    ("/", "AmazonS3ReadOnlyAccess", "\t"),
    // Several statements, each with a list of actions.
    ("/", "AmazonSSMManagedInstanceCore", "  "),
    // A statement whose `Resource` is an ARN pattern rather than the wildcard.
    ("/", "CloudWatchLambdaInsightsExecutionRolePolicy", "  "),
    // Published under AWS's service-role path.
    ("/service-role/", "AWSLambdaBasicExecutionRole", "  "),
];

/// The document AWS stores for the policy granting full administrative access, written
/// out as AWS publishes it — one of the two rows this suite pins byte for byte, so the
/// layout the other rows are checked structurally against is anchored to a document AWS's
/// own answer carries.
const ADMINISTRATOR_ACCESS_DOCUMENT: &str = "{\n  \"Version\": \"2012-10-17\",\n  \
                                             \"Statement\": [\n    {\n      \"Effect\": \
                                             \"Allow\",\n      \"Action\": \"*\",\n      \
                                             \"Resource\": \"*\"\n    }\n  ]\n}";

/// The document AWS stores for the read-only Amazon S3 grant, written out as AWS publishes
/// it: the second row pinned byte for byte, and the one that anchors the tab indentation
/// the rest of the catalog is stored at.
const S3_READ_ONLY_DOCUMENT: &str = "{\n\t\"Version\": \"2012-10-17\",\n\t\
                                     \"Statement\": [\n\t\t{\n\t\t\t\"Effect\": \
                                     \"Allow\",\n\t\t\t\"Action\": [\n\t\t\t\t\
                                     \"s3:Get*\",\n\t\t\t\t\"s3:List*\",\n\t\t\t\t\
                                     \"s3:Describe*\",\n\t\t\t\t\
                                     \"s3-object-lambda:Get*\",\n\t\t\t\t\
                                     \"s3-object-lambda:List*\"\n\t\t\t],\n\t\t\t\
                                     \"Resource\": \"*\"\n\t\t}\n\t]\n}";

/// The catalog entry behind `arn`, which the emulator must publish for every row here.
fn entry_of(case: &str, arn: &str) -> &'static state::AwsManagedPolicy {
    state::aws_managed_policy(arn)
        .unwrap_or_else(|| panic!("case {case:?}: the catalog must publish this policy"))
}

/// `GetPolicy` for `arn`, which must resolve.
async fn get_policy(router: &MultiServiceRouter, case: &str, arn: &str) -> String {
    let (status, body) = call(router, "GetPolicy", &[("PolicyArn", arn)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetPolicy must serve a published policy, got {status}: {body}"
    );
    body
}

/// RULE: `GetPolicy` reports the description AWS publishes for the policy — and the
/// listing of the same policy reports none, the member being published as one `GetPolicy`
/// carries and `ListPolicies` does not.
#[tokio::test]
async fn a_read_reports_the_description_aws_publishes() {
    let router = router();

    for (path, policy_name, expected) in DESCRIPTIONS {
        let arn = published_arn(path, policy_name);
        let case = arn.clone();
        // The policy has to be in the catalog for the row to say anything about a read of
        // it.
        entry_of(&case, &arn);

        let body = get_policy(&router, &case, &arn).await;
        let reported = optional(&body, "Description");
        assert_eq!(
            reported.as_deref(),
            *expected,
            "case {case:?}: expected the description AWS publishes, got {reported:?}: {body}"
        );

        // "It is not included in the response to the ListPolicies operation"
        // (`Policy$Description`): the same policy, enumerated, reports no description.
        let (status, listed) = call(
            &router,
            "ListPolicies",
            &[
                ("Scope", "AWS"),
                ("PathPrefix", path),
                ("MaxItems", "1000"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListPolicies must succeed, got {status}: {listed}"
        );
        assert!(
            listed.contains(&arn),
            "case {case:?}: the enumeration of this policy's family must report it"
        );
        if let Some(description) = expected {
            assert!(
                !listed.contains(description),
                "case {case:?}: a listing reports no Description, but it carries {description:?}"
            );
        }
    }

    // The rows are not one sentence repeated: each described policy carries its own.
    let described: ::std::collections::BTreeSet<&str> = DESCRIPTIONS
        .iter()
        .filter_map(|(_, _, description)| *description)
        .collect();
    assert!(
        described.len() > 1,
        "expected each policy's own description, got one shared sentence"
    );
}

/// RULE: the document a read serves for a published policy's version is the text AWS
/// STORES — the catalog's own content, in the layout AWS holds THAT policy's text in (a
/// member of an object per line, a space after each member's name, and that policy's own
/// indentation per nesting level), URL-encoded on the wire — and never that content
/// re-written compactly.
#[tokio::test]
async fn a_served_version_document_is_the_text_as_it_is_stored() {
    let router = router();

    for (path, policy_name, indent) in DOCUMENTS {
        let arn = published_arn(path, policy_name);
        let case = arn.clone();
        let entry = entry_of(&case, &arn);
        let carried = entry
            .document
            .unwrap_or_else(|| panic!("case {case:?}: this row needs a policy whose text the catalog carries"));

        let read = get_policy(&router, &case, &arn).await;
        let default_version = element(&read, "DefaultVersionId");
        let (status, body) = call(
            &router,
            "GetPolicyVersion",
            &[
                ("PolicyArn", arn.as_str()),
                ("VersionId", default_version.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetPolicyVersion must serve {default_version:?}, got {status}: {body}"
        );

        // The wire form first: the layout is what is being asserted, so the ENCODED text
        // has to carry the encoding of a newline and of this policy's own indentation —
        // %09 for the tab, %20 for the space.
        let encoded = element(&body, "Document");
        let encoded_indent = if *indent == "\t" { "%09" } else { "%20%20" };
        assert!(
            encoded.contains("%0A") && encoded.contains(encoded_indent),
            "case {case:?}: a stored document is laid out across lines, so its RFC 3986 form \
             carries %0A and {encoded_indent}, got {encoded:?}"
        );

        let document = document_element(&body, "Document");
        // The content is the catalog's: the same policy, member order included.
        let served: ::serde_json::Value = ::serde_json::from_str(&document).unwrap_or_else(|error| {
            panic!("case {case:?}: the served document must be JSON: {error}: {document:?}")
        });
        let held: ::serde_json::Value = ::serde_json::from_str(carried)
            .unwrap_or_else(|error| panic!("case {case:?}: the carried document must be JSON: {error}"));
        assert_eq!(
            served, held,
            "case {case:?}: the served document must say what the catalog carries, got \
             {document:?}"
        );

        // The layout: every line of the document is indented by a whole number of this
        // policy's indentation units, the opening brace stands alone, and each member's
        // name is followed by a space.
        let lines: Vec<&str> = document.lines().collect();
        assert!(
            lines.len() > 1,
            "case {case:?}: a stored document is written one member per line, got {document:?}"
        );
        assert_eq!(
            lines.first().copied(),
            Some("{"),
            "case {case:?}: the document opens with its brace alone on the first line, got \
             {document:?}"
        );
        assert_eq!(
            lines.last().copied(),
            Some("}"),
            "case {case:?}: the document closes with its brace alone on the last line, got \
             {document:?}"
        );
        for line in &lines {
            let leading = line.len() - line.trim_start_matches([' ', '\t']).len();
            assert!(
                line.as_bytes()[..leading]
                    .chunks(indent.len())
                    .all(|unit| unit == indent.as_bytes()),
                "case {case:?}: every line is indented {indent:?} per nesting level, got \
                 {line:?}"
            );
            assert!(
                !line.ends_with([' ', '\t']),
                "case {case:?}: no line of the layout ends in whitespace, got {line:?}"
            );
        }
        assert!(
            document.contains("\": "),
            "case {case:?}: a member's name is followed by a space, got {document:?}"
        );
        // And it is NOT the compact writing of the same policy, which is what a reader
        // that re-serialized the document would answer with.
        let compact = ::serde_json::to_string(&served).expect("a JSON value writes back");
        assert_ne!(
            document, compact,
            "case {case:?}: the stored text is the published layout, not the compact writing \
             of it"
        );

        if let Some(pinned) = match *policy_name {
            "AdministratorAccess" => Some(ADMINISTRATOR_ACCESS_DOCUMENT),
            "AmazonS3ReadOnlyAccess" => Some(S3_READ_ONLY_DOCUMENT),
            _ => None,
        } {
            assert_eq!(
                document, pinned,
                "case {case:?}: expected the document AWS stores for this policy"
            );
        }
    }
}
