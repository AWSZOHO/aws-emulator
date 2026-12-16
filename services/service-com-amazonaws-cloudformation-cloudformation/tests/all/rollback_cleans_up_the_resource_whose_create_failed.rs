// SPDX-License-Identifier: CC0-1.0

//! What a ROLLBACK reports for the resource whose CREATE failed.
//!
//! The rule under test:
//!
//! > **CloudFormation stays responsible for every resource it reported a status for: a
//! > resource whose create it reported `CREATE_FAILED` is taken through the rollback's delete
//! > like any other resource the operation acted on, so the stack's event stream carries that
//! > logical id's terminal `DELETE_COMPLETE` beside the one of every resource that did come
//! > up.** A client reading `DescribeStackEvents` to decide whether a rolled-back stack was
//! > fully cleaned can then tell a cleaned-up failed resource from one still left behind, and
//! > a waiter that waits for each logical id's terminal delete event terminates.
//!
//! The rows differ along what the rule generalises over: WHY the create of the second resource
//! failed — a property that reads an attribute its sibling's type does not publish, and one
//! that reads an attribute of a resource the stack holds no record for — and, within each row,
//! the resource that DID come up beside it, which is the control: its own pair of events is
//! what the failed resource's pair is compared with.

use crate::harness::{
    call, create_stack, member, settled_stack_status, xml_blocks, xml_text, REGION,
};

/// The status a stack that rolled a failed create back reports.
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The resource statuses this suite reads off the stream: the decisive ones, which is what a
/// client's own gate filters for.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const CREATE_FAILED: &str = "CREATE_FAILED";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The logical ids of the two resources every row declares: one that comes up, and one whose
/// own declaration cannot be resolved.
const COMES_UP: &str = "SiteApi";
const FAILS: &str = "BackendApi";

/// One row: why the second resource's create could not be made at all.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `Fn::GetAtt` the failing resource's `CorsConfiguration` reads its one allowed origin
    /// from — an attribute that can never resolve.
    reads: [&'static str; 2],
}

const ROWS: &[Row] = &[
    Row {
        case: "an attribute the sibling's own type does not publish",
        stack: "rollback-cleanup-unpublished-attribute",
        reads: [COMES_UP, "ApiUrl"],
    },
    Row {
        case: "an attribute read off the failing resource's own type",
        stack: "rollback-cleanup-own-unpublished-attribute",
        reads: [COMES_UP, "Endpoint"],
    },
];

/// The template one row deploys: one HTTP api that comes up, and a second whose
/// `CorsConfiguration` allows exactly one origin, read from an attribute nothing publishes.
fn template(row: &Row) -> String {
    ::serde_json::json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            COMES_UP: {
                "Type": "AWS::ApiGatewayV2::Api",
                "Properties": { "Name": row.stack, "ProtocolType": "HTTP" }
            },
            FAILS: {
                "Type": "AWS::ApiGatewayV2::Api",
                "Properties": {
                    "Name": format!("{}-backend", row.stack),
                    "ProtocolType": "HTTP",
                    "CorsConfiguration": {
                        "AllowOrigins": [{ "Fn::GetAtt": [row.reads[0], row.reads[1]] }],
                        "AllowMethods": ["GET"]
                    }
                }
            }
        }
    })
    .to_string()
}

/// The `(LogicalResourceId, ResourceStatus)` pair of every event the stack recorded, oldest
/// first — the order a client reading the stream builds its own gate from.
async fn recorded_events(
    case: &str,
    router: &::smithy_server_runtime::MultiServiceRouter,
    stack: &str,
) -> Vec<(String, String)> {
    let (code, body) = call(
        router,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents must answer 200, got {code} {body}"
    );
    let mut rows: Vec<(String, String)> = xml_blocks(&body, "member")
        .iter()
        .filter_map(|event| {
            Some((
                xml_text(event, "LogicalResourceId")?,
                xml_text(event, "ResourceStatus")?,
            ))
        })
        .collect();
    // "Returns all stack related events" newest first, and what this suite reads is the order
    // the deployment made them in.
    rows.reverse();
    rows
}

/// The decisive statuses the stream carries for `logical_id`, in order.
fn decisive(events: &[(String, String)], logical_id: &str) -> Vec<String> {
    events
        .iter()
        .filter(|(named, status)| {
            named == logical_id
                && [CREATE_COMPLETE, CREATE_FAILED, DELETE_COMPLETE]
                    .contains(&status.as_str())
        })
        .map(|(_named, status)| status.clone())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rollback_reports_the_terminal_delete_of_the_resource_whose_create_failed() {
    for row in ROWS {
        let router = crate::harness::router();
        let (code, body) = create_stack(&router, row.stack, &template(row), &[]).await;
        assert_eq!(
            code, 200,
            "case {:?}: CreateStack must answer 200, got {code} {body}",
            row.case
        );
        let status = settled_stack_status(row.case, &router, REGION, row.stack).await;
        assert_eq!(
            status, ROLLBACK_COMPLETE,
            "case {:?}: expected the stack to roll the failed create back, got {status:?}",
            row.case
        );

        let events = recorded_events(row.case, &router, row.stack).await;
        // The CONTROL: a resource that came up is created and then removed again by the
        // rollback, which is the pair every resource the operation acted on carries.
        assert_eq!(
            decisive(&events, COMES_UP),
            vec![CREATE_COMPLETE.to_string(), DELETE_COMPLETE.to_string()],
            "case {:?}: expected the resource that came up created and then removed, got \
             {events:?}",
            row.case
        );
        // And the resource whose create FAILED carries the same terminal removal event: the
        // rollback cleaned it up, and the stream says so.
        assert_eq!(
            decisive(&events, FAILS),
            vec![CREATE_FAILED.to_string(), DELETE_COMPLETE.to_string()],
            "case {:?}: expected the failed resource's terminal delete event, got {events:?}",
            row.case
        );
    }
}
