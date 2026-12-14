// SPDX-License-Identifier: CC0-1.0

//! What `AWS::SSM::Document`'s `UpdateMethod` decides when a declaration's content changes, end
//! to end over the awsQuery wire with AWS Systems Manager answering on its own awsJson1_1 wire.
//!
//! RULE under test: **a property that says HOW an update is applied decides whether a changed
//! declaration is a change to the resource the stack has or a REPLACEMENT of it — so a document
//! declared `UpdateMethod: Replace` is recreated under a newly generated physical id when its
//! content changes, with the document the stack published before taken down, while one declared
//! `NewVersion` (the default, and so also a declaration stating no method at all) keeps its
//! physical id and gains a version of the new content.** Either way the content a client
//! resolves by the name the stack publishes afterwards is the content the template now states.
//!
//! Why it matters: a template chooses `Replace` precisely because mutating the document in place
//! is unsafe — it is pinned by name to associations and automations that must go on running the
//! content they were set up with. A deployment that mutates it anyway gives the client the
//! behaviour it asked the service to avoid, and anything holding the old physical id sees no
//! change where AWS shows a new resource.
//!
//! The rows differ along what the rule generalises over: which value of the method the
//! declaration states — including stating none, which is the documented default — against the
//! same content change.
//!
//! Nothing here waits out a span: every case waits for the CONDITION — the stack settled, the
//! document gone — so what it observes never depends on how fast the host runs.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::dynamic_references::ssm;
use crate::harness::physical_resource_id;
use crate::stack_lifecycle::{
    call, create_stack, member, router, settled_stack, xml_text,
};

/// The logical id of the declared document, which the generated physical name is built from.
const LOGICAL_ID: &str = "Doc";

/// How long a case waits for the replaced document to be taken down, and how often it looks
/// again.
///
/// Generous on purpose: the old half of a replacement is removed in the deployment's own cleanup
/// phase, which is work on the stack's clock that nothing here sleeps for — so the case LOOKS
/// AGAIN until the condition holds rather than waiting a fixed time.
const CLEANUP_DEADLINE: Duration = Duration::from_secs(60);
/// See [`CLEANUP_DEADLINE`].
const POLL_PAUSE: Duration = Duration::from_millis(100);

/// A command document body carrying `description`, which is the content a case changes.
fn body(description: &str) -> Value {
    json!({
        "schemaVersion": "2.2",
        "description": description,
        "mainSteps": [{
            "name": "runShell",
            "action": "aws:runShellScript",
            "inputs": {"runCommand": [format!("echo {description}")]},
        }],
    })
}

/// A template declaring ONE document with no `Name` of its own — so CloudFormation generates the
/// physical name, which is what a replacement is free to move — carrying `description` as its
/// content and the `UpdateMethod` the row states.
fn template(update_method: Option<&str>, description: &str) -> String {
    let mut properties = json!({"DocumentType": "Command", "Content": body(description)});
    if let Some(method) = update_method {
        properties["UpdateMethod"] = json!(method);
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {LOGICAL_ID: {"Type": "AWS::SSM::Document", "Properties": properties}},
    })
    .to_string()
}

/// What Systems Manager answers for a document of that name, or `None` where it holds none.
async fn held_document(router: &MultiServiceRouter, name: &str) -> Option<Value> {
    let (status, document) = ssm(router, "GetDocument", &json!({"Name": name})).await;
    (status == 200).then_some(document)
}

/// The `DocumentDescription` Systems Manager reports for a document of that name.
async fn described_document(router: &MultiServiceRouter, name: &str) -> Option<Value> {
    let (status, answered) = ssm(router, "DescribeDocument", &json!({"Name": name})).await;
    (status == 200).then(|| answered["Document"].clone())
}

/// One row: the method the declaration states, and whether a content change then recreates the
/// document.
struct Row {
    case: &'static str,
    stack: &'static str,
    update_method: Option<&'static str>,
    replaced: bool,
}

/// How many characters the unique segment of a generated name carries. Source: the
/// cloudformation crate's `state::template::naming_rules`
/// (`GENERATED_NAME_DIGEST_CHARS`).
const UNIQUE_SEGMENT_CHARS: usize = 12;

/// One generated name split into the stem CloudFormation builds from the stack and the logical
/// id and the unique segment after it, which is what tells a name of that form from any other.
fn split_generated<'name>(case: &str, name: &'name str) -> (&'name str, &'name str) {
    let (stem, segment) = name.rsplit_once('-').unwrap_or_else(|| {
        panic!("case {case:?}: expected a generated <stem>-<unique> name, got {name:?}")
    });
    assert_eq!(
        segment.chars().count(),
        UNIQUE_SEGMENT_CHARS,
        "case {case:?}: expected a {UNIQUE_SEGMENT_CHARS}-character unique segment, got {name:?}"
    );
    assert!(
        segment.chars().all(|held| held.is_ascii_alphanumeric()),
        "case {case:?}: expected an alphanumeric unique segment, got {name:?}"
    );
    (stem, segment)
}

const ROWS: &[Row] = &[
    Row {
        case: "the declaration asks for the change to be a replacement",
        stack: "ssm-document-update-method-replace",
        update_method: Some("Replace"),
        replaced: true,
    },
    Row {
        case: "the declaration asks for a new version of the document that exists",
        stack: "ssm-document-update-method-new-version",
        update_method: Some("NewVersion"),
        replaced: false,
    },
    Row {
        case: "the declaration states no method, so the default applies",
        stack: "ssm-document-update-method-default",
        update_method: None,
        replaced: false,
    },
];

#[tokio::test]
async fn the_update_method_decides_whether_a_changed_document_is_replaced() {
    for row in ROWS {
        let case = row.case;
        let router = router();

        let (code, created) = create_stack(
            &router,
            row.stack,
            &template(row.update_method, "first"),
            &[],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let described = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: expected the stack to deploy, got {described}"
        );
        let before = physical_resource_id(&router, case, row.stack, LOGICAL_ID).await;
        assert!(
            held_document(&router, &before).await.is_some(),
            "case {case:?}: expected Systems Manager to hold the created document {before:?}"
        );

        let (code, body) = call(
            &router,
            "UpdateStack",
            &[
                member("StackName", row.stack),
                member("TemplateBody", &template(row.update_method, "second")),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must answer 200, got {code} {body}"
        );
        let described = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::UPDATE_COMPLETE),
            "case {case:?}: expected the update to complete, got {described}"
        );
        let after = physical_resource_id(&router, case, row.stack, LOGICAL_ID).await;

        if row.replaced {
            assert_ne!(
                after, before,
                "case {case:?}: expected the replacement to carry a physical id of its own"
            );
            // ...and a name of the same GENERATED form: the stem CloudFormation builds from the
            // stack and the logical id, with a unique segment of its own after it — not the old
            // name with another segment appended.
            let (stem_before, segment_before) = split_generated(case, &before);
            let (stem_after, segment_after) = split_generated(case, &after);
            assert_eq!(
                stem_after, stem_before,
                "case {case:?}: expected the replacement to keep the generated stem, got \
                 {after:?} after {before:?}"
            );
            assert_ne!(
                segment_after, segment_before,
                "case {case:?}: expected the replacement's own unique segment, got {after:?}"
            );
            // The old half of the replacement is taken down with the rest of it, which the
            // deployment's cleanup phase carries out.
            let deadline = tokio::time::Instant::now() + CLEANUP_DEADLINE;
            loop {
                if held_document(&router, &before).await.is_none() {
                    break;
                }
                assert!(
                    tokio::time::Instant::now() < deadline,
                    "case {case:?}: expected the replaced document {before:?} to be taken down"
                );
                tokio::time::sleep(POLL_PAUSE).await;
            }
        } else {
            assert_eq!(
                after, before,
                "case {case:?}: expected the document to keep the id it was created under"
            );
        }

        // Either way, the name the stack publishes now resolves to the content the template
        // states: a replacement's new document carries it, and a new version of the document
        // that exists is the version a client running it by name resolves.
        let document = held_document(&router, &after).await.unwrap_or_else(|| {
            panic!("case {case:?}: expected Systems Manager to hold the document {after:?}")
        });
        let content = document["Content"].as_str().unwrap_or_default();
        assert!(
            content.contains("second"),
            "case {case:?}: expected the name to resolve to the restated content, got {content:?}"
        );
        let reported = described_document(&router, &after).await.unwrap_or_else(|| {
            panic!("case {case:?}: expected Systems Manager to describe the document {after:?}")
        });
        let versions = reported["LatestVersion"].as_str().unwrap_or_default();
        let expected_versions = if row.replaced { "1" } else { "2" };
        assert_eq!(
            versions, expected_versions,
            "case {case:?}: expected the document to hold {expected_versions} version(s), got \
             {reported}"
        );
    }
}
