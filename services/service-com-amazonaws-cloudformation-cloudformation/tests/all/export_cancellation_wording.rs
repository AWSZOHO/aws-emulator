// SPDX-License-Identifier: CC0-1.0

//! How a deployment CANCELLED by an exported output value another stack still imports is
//! WORDED, end to end over the awsQuery wire.
//!
//! The rule under test: **the `ResourceStatusReason` of a cancellation names what would have
//! happened TO THE EXPORT, not what the calling operation asked for: an export name the
//! revision no longer publishes would be DELETED, so the sentence reads `Delete canceled.
//! Cannot delete export <export> as it is in use by <importing stack>.`, while a name it goes
//! on publishing with another value would be UPDATED, so it reads `Update canceled. Cannot
//! update export <export> as it is in use by <importing stack>.`** Everything but the export
//! name and the importing stack's name is fixed text, and the sentence ends with its period.
//!
//! Why it matters: the status reason is the only machine- and human-readable explanation of
//! why the deployment rolled back. A client matching on AWS's wording to detect the "export
//! still in use" condition never matches when the verb is decided by the call rather than by
//! the export, and an operator is told the wrong thing was cancelled.
//!
//! The rows span what the rule generalises over: HOW the export stops holding (the revision
//! drops the output, renames the export so the name an importer resolved is gone, or
//! republishes the name with another value) and WHICH call asks for it (`UpdateStack`, and a
//! `DeleteStack` of the publishing stack, which withdraws every name it publishes).

use serde_json::json;

use service_com_amazonaws_cloudformation_cloudformation::state::status;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_stack, member, router, settled_stack_status, xml_blocks, xml_text, REGION,
};
use crate::stack_resources::element;

/// The export the importing stack of every row resolves, and the value it was published
/// with.
const EXPORT: &str = "cancel-wording-shared-export";
const PUBLISHED: &str = "published-first";

/// The publishing stack's template: one resource no owning service has to provision, and the
/// output that publishes `export` with `value`.
fn exporter_template(export: Option<(&str, &str)>) -> String {
    let outputs = match export {
        Some((name, value)) => json!({
            "Exported": {"Value": value, "Export": {"Name": name}}
        }),
        // A revision that publishes NO export still has an `Outputs` section, so the only
        // change is the export itself.
        None => json!({"Kept": {"Value": "kept"}}),
    };
    json!({
        "Resources": {"Handle": {"Type": "AWS::CloudFormation::WaitConditionHandle"}},
        "Outputs": outputs,
    })
    .to_string()
}

/// The importing stack's template: it resolves [`EXPORT`] into an output of its own, which is
/// what pins the publisher.
fn importer_template() -> String {
    json!({
        "Resources": {"Handle": {"Type": "AWS::CloudFormation::WaitConditionHandle"}},
        "Outputs": {"Echoed": {"Value": {"Fn::ImportValue": EXPORT}}},
    })
    .to_string()
}

/// The reason one cancellation carries, written out here rather than read off the emulator's
/// own formatter so the assertion pins the wording: the verb is what would have happened to
/// the export, in both halves of the sentence.
fn canceled_reason(deleted: bool, export_name: &str, importing_stack_name: &str) -> String {
    let (named, verb) = match deleted {
        true => ("Delete", "delete"),
        false => ("Update", "update"),
    };
    format!(
        "{named} canceled. Cannot {verb} export {export_name} as it is in use by \
         {importing_stack_name}."
    )
}

/// Every `(ResourceStatus, ResourceStatusReason)` the stack's own events report, newest
/// first.
async fn stack_own_reasons(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
) -> Vec<(String, String)> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents({stack}) must answer 200, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|entry| {
            element(entry, "LogicalResourceId").as_deref() == Some(stack)
        })
        .map(|entry| {
            (
                element(entry, "ResourceStatus").unwrap_or_default(),
                element(entry, "ResourceStatusReason").unwrap_or_default(),
            )
        })
        .collect()
}

/// What the row asks for, which is what decides the verb.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Withdrawal {
    /// The revision stops declaring the output that published the export.
    Dropped,
    /// The revision publishes the same value under ANOTHER export name, so the name the
    /// importer resolved is no longer published.
    Renamed,
    /// The revision republishes the same name with another value.
    Revalued,
    /// `DeleteStack` of the publishing stack, which withdraws every name it publishes.
    Deleted,
}

/// One row: the stack pair, what the deployment would do to the export, and the status the
/// publisher settles in.
struct Row {
    case: &'static str,
    exporter: &'static str,
    importer: &'static str,
    withdrawal: Withdrawal,
    settles_in: &'static str,
    /// Whether the sentence is worded about DELETING the export.
    deleted: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the revision drops the output that published the export",
            exporter: "cancel-wording-dropped",
            importer: "cancel-wording-dropped-importer",
            withdrawal: Withdrawal::Dropped,
            settles_in: status::UPDATE_ROLLBACK_COMPLETE,
            deleted: true,
        },
        Row {
            case: "the revision publishes the value under another export name",
            exporter: "cancel-wording-renamed",
            importer: "cancel-wording-renamed-importer",
            withdrawal: Withdrawal::Renamed,
            settles_in: status::UPDATE_ROLLBACK_COMPLETE,
            deleted: true,
        },
        Row {
            case: "the revision republishes the export with another value",
            exporter: "cancel-wording-revalued",
            importer: "cancel-wording-revalued-importer",
            withdrawal: Withdrawal::Revalued,
            settles_in: status::UPDATE_ROLLBACK_COMPLETE,
            deleted: false,
        },
        Row {
            case: "the publishing stack is deleted, which withdraws the export",
            exporter: "cancel-wording-deleted",
            importer: "cancel-wording-deleted-importer",
            withdrawal: Withdrawal::Deleted,
            // A cancelled DELETION is not rolled back: the stack goes back to the healthy
            // status it held.
            settles_in: status::CREATE_COMPLETE,
            deleted: true,
        },
    ]
}

#[tokio::test]
async fn a_cancellation_is_worded_about_what_would_have_happened_to_the_export() {
    for row in rows() {
        let case = row.case;
        let router = router();

        // The publisher publishes the value and the importer resolves it: that is the state
        // the pin is derived from.
        let (code, body) = create_stack(
            &router,
            row.exporter,
            &exporter_template(Some((EXPORT, PUBLISHED))),
            &[],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack({}) must be accepted, got {code} {body}",
            row.exporter
        );
        let settled = settled_stack_status(case, &router, REGION, row.exporter).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the publisher to be created, got {settled:?}"
        );
        let (code, body) = create_stack(&router, row.importer, &importer_template(), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack({}) must be accepted, got {code} {body}",
            row.importer
        );
        let settled = settled_stack_status(case, &router, REGION, row.importer).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the importer to be created, got {settled:?}"
        );

        // The deployment the pin cancels.
        match row.withdrawal {
            Withdrawal::Deleted => {
                let (code, body) =
                    call(&router, "DeleteStack", &[member("StackName", row.exporter)]).await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: DeleteStack must be accepted, got {code} {body}"
                );
            }
            withdrawal => {
                let revised = match withdrawal {
                    Withdrawal::Dropped => exporter_template(None),
                    Withdrawal::Renamed => {
                        exporter_template(Some(("cancel-wording-renamed-export", PUBLISHED)))
                    }
                    _ => exporter_template(Some((EXPORT, "published-second"))),
                };
                let (code, body) = call(
                    &router,
                    "UpdateStack",
                    &[
                        member("StackName", row.exporter),
                        member("TemplateBody", &revised),
                    ],
                )
                .await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: UpdateStack must be accepted, got {code} {body}"
                );
            }
        }
        let settled = settled_stack_status(case, &router, REGION, row.exporter).await;
        assert_eq!(
            settled, row.settles_in,
            "case {case:?}: expected the publisher to settle in {}, got {settled:?}",
            row.settles_in
        );

        // The wording: exactly one of the stack's own events explains the cancellation, and
        // the verb in both halves of its sentence is the EXPORT's.
        let expected = canceled_reason(row.deleted, EXPORT, row.importer);
        let reported = stack_own_reasons(case, &router, row.exporter).await;
        let carrying = reported
            .iter()
            .filter(|(_, reason)| reason == &expected)
            .count();
        assert_eq!(
            carrying, 1,
            "case {case:?}: expected exactly one of the stack's own events to carry \
             {expected:?}, got {reported:?}"
        );
        // ...and the other verb is nowhere in the stream: the sentence a client matches on
        // states one thing, not both.
        let other = canceled_reason(!row.deleted, EXPORT, row.importer);
        assert!(
            !reported.iter().any(|(_, reason)| reason == &other),
            "case {case:?}: expected no event to carry {other:?}, got {reported:?}"
        );
        // The stack reports the same sentence as its own status reason, which is where a
        // client that polls the stack rather than its events reads it.
        let (code, body) = call(
            &router,
            "DescribeStacks",
            &[member("StackName", row.exporter)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks must answer 200, got {code} {body}"
        );
        assert_eq!(
            xml_text(&body, "StackStatusReason").as_deref(),
            Some(expected.as_str()),
            "case {case:?}: expected the stack's own reason to be {expected:?}, got {body}"
        );

        // ...and nothing was withdrawn: the export goes on publishing the value the importer
        // resolved.
        let (code, body) = call(&router, "ListExports", &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: ListExports must answer 200, got {code} {body}"
        );
        let published: Vec<(String, String)> = xml_blocks(&body, "member")
            .iter()
            .map(|entry| {
                (
                    element(entry, "Name").unwrap_or_default(),
                    element(entry, "Value").unwrap_or_default(),
                )
            })
            .collect();
        assert!(
            published.contains(&(EXPORT.to_string(), PUBLISHED.to_string())),
            "case {case:?}: expected {EXPORT} to go on publishing {PUBLISHED:?}, got \
             {published:?}"
        );
    }
}
