// SPDX-License-Identifier: CC0-1.0

//! What a stack reports for a REPLACEMENT the owning service refuses — the rename of an
//! `AWS::Logs::LogGroup` onto a name CloudWatch Logs already holds — end to end over the
//! awsQuery wire, with the CloudWatch Logs calls over that service's own awsJson1_1 wire.
//!
//! RULE under test: an update whose replacement the owning service refuses is ROLLED BACK to
//! the previous stack configuration, and the logical resource's own event stream reports the
//! whole of it in order: the replacement it opened, the refusal that failed it, and then the
//! completion naming the PHYSICAL RESOURCE the stack had before the update — nothing of that
//! resource was touched, so the rollback has nothing to put back and makes no call, and the
//! event is what says it survived. That id is the one `DescribeStackResources` reports once the
//! stack settles `UPDATE_ROLLBACK_COMPLETE`, and the resource the update could not replace is
//! left exactly as it was.
//!
//! Why it matters: a client that watches a failed rename through the stack's events has to be
//! able to see that the original resource is the one still in force — without that row the
//! stream stops at the failure and the fate of the resource it was replacing is unreported.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::logs_group_children_resources::{group_exists, logs};
use crate::stack_lifecycle::{call, create_stack, member, router, xml_blocks, xml_text, REGION};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The logical id the template declares its group under.
const GROUP_LOGICAL_ID: &str = "Group";

/// How CloudWatch Logs refuses a create of a group whose name it already holds, and the class
/// CloudFormation files that refusal under. Source: `CreateLogGroup`'s modelled
/// `ResourceAlreadyExistsException` and its message.
const ALREADY_EXISTS_MESSAGE: &str = "The specified log group already exists";
const ALREADY_EXISTS_CLASS: &str = "AlreadyExists";

/// A template declaring one log group under `name`, with the retention this suite keeps across
/// the rename so the resource has a configuration to be put back.
fn template(name: &str) -> String {
    json!({
        "Resources": {
            GROUP_LOGICAL_ID: {
                "Type": "AWS::Logs::LogGroup",
                "Properties": {"LogGroupName": name, "RetentionInDays": 7},
            },
        }
    })
    .to_string()
}

/// Every `(ResourceStatus, ResourceStatusReason, PhysicalResourceId)` the stack's event stream
/// carries for the group, OLDEST first — `DescribeStackEvents` reports them newest first.
async fn group_rows(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> Vec<(String, String, String)> {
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
    let mut rows: Vec<(String, String, String)> = xml_blocks(&body, "member")
        .iter()
        .filter(|event| {
            xml_text(event, "LogicalResourceId").as_deref() == Some(GROUP_LOGICAL_ID)
        })
        .map(|event| {
            (
                xml_text(event, "ResourceStatus").unwrap_or_default(),
                xml_text(event, "ResourceStatusReason").unwrap_or_default(),
                xml_text(event, "PhysicalResourceId").unwrap_or_default(),
            )
        })
        .collect();
    rows.reverse();
    rows
}

/// Whether `rows` carries `wanted` as a SUBSEQUENCE, which is what "in that order" means for an
/// event stream a deployment may put other rows into.
fn in_order(rows: &[(String, String, String)], wanted: &[(&str, &str)]) -> bool {
    let mut looking = wanted.iter();
    let mut next = looking.next();
    for (status, reason, physical_id) in rows {
        let Some((wanted_status, wanted_id)) = next else {
            return true;
        };
        let _ = reason;
        if status == wanted_status && physical_id == wanted_id {
            next = looking.next();
        }
    }
    next.is_none()
}

/// RULE: a replacement the owning service refuses fails the update, and the rollback puts the
/// logical resource back on the physical resource the stack had before it — reported on that
/// resource's own rows, in order, and left untouched in the service that owns it.
#[tokio::test]
async fn a_refused_replacement_rolls_the_group_back_to_the_original() {
    let case = "a rename onto a log group name the owning service already holds";
    let router = router();
    let stack = "logs-group-rename-collision";
    let original = format!("{stack}-original");
    let taken = format!("{stack}-taken");

    // The name the rename asks for is already held OUTSIDE CloudFormation, so the replacement's
    // create is refused by the service that owns it rather than by CloudFormation's own record.
    let (code, created) = logs(
        &router,
        "CreateLogGroup",
        &json!({"logGroupName": taken.clone()}),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the setup CreateLogGroup must succeed, got {code} {created}"
    );

    let (code, body) = create_stack(&router, stack, &template(&original), &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {body}"
    );
    let settled = crate::harness::settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: the stack must deploy before the rename, got {settled:?}"
    );

    // The rename: a changed `LogGroupName` is a create-only property, so the update REPLACES
    // the group — and the create of the replacement is refused.
    let (code, updated) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", &template(&taken)),
            // The pre-deployment existence check would refuse this update before anything is
            // provisioned; what this suite is about is the refusal the owning service answers
            // when the create is made, so the check is turned off exactly as the suites about
            // a service's own collision wording turn it off.
            member("DisableValidation", "true"),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: UpdateStack must answer 200, got {code} {updated}"
    );
    let settled = crate::harness::settled_stack_status(case, &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::UPDATE_ROLLBACK_COMPLETE,
        "case {case:?}: expected the refused replacement to roll the update back, got \
         {settled:?}"
    );

    let rows = group_rows(&router, case, stack).await;
    // The replacement, the refusal, and the resource reported back the way it was: the rows of
    // the replacement carry no physical resource for the group the create never made, and the
    // completion the rollback records names the instance the stack had before the update —
    // nothing of it was touched, so there was nothing to put back and no call to make
    // (`ecr_repository_rename_collision_rollback.rs` is the home of that rule; what this suite
    // adds is the CloudWatch Logs refusal it is reached through).
    assert!(
        in_order(
            &rows,
            &[
                (resource_status::UPDATE_IN_PROGRESS, ""),
                (resource_status::UPDATE_FAILED, ""),
                (resource_status::UPDATE_COMPLETE, original.as_str()),
            ],
        ),
        "case {case:?}: expected the replacement, its refusal and the rollback to the original \
         id, in that order, got {rows:?}"
    );
    let failure = rows
        .iter()
        .find(|(status, _, _)| status == resource_status::UPDATE_FAILED)
        .map(|(_, reason, _)| reason.clone())
        .unwrap_or_default();
    let (quoted, class) = crate::harness::quoted_and_class(case, &failure);
    assert_eq!(
        quoted, ALREADY_EXISTS_MESSAGE,
        "case {case:?}: expected the owning service's own refusal, got {failure:?}"
    );
    assert_eq!(
        class, ALREADY_EXISTS_CLASS,
        "case {case:?}: expected the refusal filed under {ALREADY_EXISTS_CLASS}, got {failure:?}"
    );

    // ...and what the stack REPORTS for the resource afterwards is the original group, which is
    // still there with the retention it was created with, beside the group the rename could not
    // take over.
    let reported = described_physical_id(&router, case, stack).await;
    assert_eq!(
        reported, original,
        "case {case:?}: expected the stack to go on reporting the original group, got \
         {reported:?}"
    );
    assert!(
        group_exists(&router, &original).await,
        "case {case:?}: expected the original group to be left exactly as it was"
    );
    assert_eq!(
        retention_of(&router, &original).await,
        Some(7),
        "case {case:?}: expected the original group to keep its retention"
    );
}

/// The `PhysicalResourceId` `DescribeStackResources` reports for the group.
async fn described_physical_id(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
) -> String {
    let (code, body) = call(
        router,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResources must answer 200, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .find(|entry| {
            xml_text(entry, "LogicalResourceId").as_deref() == Some(GROUP_LOGICAL_ID)
        })
        .and_then(|entry| xml_text(entry, "PhysicalResourceId"))
        .unwrap_or_default()
}

/// The retention CloudWatch Logs reports for the group `name`.
async fn retention_of(router: &MultiServiceRouter, name: &str) -> Option<i64> {
    let (status, document) = logs(
        router,
        "DescribeLogGroups",
        &json!({"logGroupNamePrefix": name}),
    )
    .await;
    if status != 200 {
        return None;
    }
    document
        .get("logGroups")
        .and_then(Value::as_array)?
        .iter()
        .find(|group| group.get("logGroupName").and_then(Value::as_str) == Some(name))
        .and_then(|group| group.get("retentionInDays"))
        .and_then(Value::as_i64)
}
