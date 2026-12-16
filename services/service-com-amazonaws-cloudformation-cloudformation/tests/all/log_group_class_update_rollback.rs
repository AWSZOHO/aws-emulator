// SPDX-License-Identifier: CC0-1.0

//! What a stack does with a declared change NO CALL of the owning service can make, over the
//! awsQuery wire with Amazon CloudWatch Logs mounted beside CloudFormation on one engine.
//!
//! RULE under test: **a property the service that owns a resource publishes no call to change
//! on the resource that exists cannot be applied by an update the plan classified as in-place:
//! the resource's update FAILS with nothing changed anywhere, and the ROLLBACK of that update
//! fails too — putting the property back is the same change in the other direction, which that
//! service has no call for either — so the stack settles in `UPDATE_ROLLBACK_FAILED`, the state
//! a continued rollback resumes from, rather than reporting a rollback nothing performed as
//! complete.**
//!
//! A log group's class is exactly such a property: "the value of `logGroupClass` can't be
//! changed after a log group is created" (`CreateLogGroup$logGroupClass`), and no call of that
//! service states it for a group that already exists.
//!
//! Why it matters: a client told the stack is back in a good state stops looking — automation
//! that branches on `UPDATE_ROLLBACK_FAILED`, and the operator who would have to resolve the
//! stack by hand, never fire — while the group goes on carrying the class the template no
//! longer declares.
//!
//! The rows differ along what the rule generalises over: WHICH value the unappliable property
//! is moved to (each of the other classes the member's value set carries, from
//! `smithy_query(query="operation",operation="CreateLogGroup")`), and whether the class was
//! stated explicitly on the create or left to the default the member documents. The POSITIVE
//! CONTROL is a row of its own: the same group, updated in a property the service DOES publish
//! a call for, which is applied in place and completes.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::quoted_and_class;
use crate::logs_group_children_resources::logs;
use crate::stack_lifecycle::{
    call, create_stack, member, resource_event_reason, resource_event_statuses, router,
    settled_stack, xml_text,
};

/// The logical id of the group every row declares.
const GROUP: &str = "Group";

const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";
const UPDATE_FAILED: &str = "UPDATE_FAILED";
const UPDATE_ROLLBACK_FAILED: &str = "UPDATE_ROLLBACK_FAILED";
const UPDATE_ROLLBACK_COMPLETE: &str = "UPDATE_ROLLBACK_COMPLETE";

/// The `HandlerErrorCode` class a refused REQUEST is reported under, one of the model's own
/// `HandlerErrorCode` values.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The whole message the provider of `AWS::Logs::LogGroup` refuses a class change with: the
/// resource-provider plugin's invalid-request wording stating the type that provider manages.
/// That provider refused the REQUEST itself — "the value of `logGroupClass` can't be changed
/// after a log group is created" (`smithy_query(query="operation",operation="CreateLogGroup")`),
/// so no call of the owning service was made and there is no answer of its to quote.
const CLASS_IS_FIXED: &str = "Invalid request provided: AWS::Logs::LogGroup";

/// The template one row deploys: the group, with the class it states and whatever other
/// property the row changes.
fn template(group: &str, class: Option<&str>, retention: Option<i64>) -> String {
    let mut properties = json!({"LogGroupName": group});
    if let Some(class) = class {
        properties["LogGroupClass"] = json!(class);
    }
    if let Some(retention) = retention {
        properties["RetentionInDays"] = json!(retention);
    }
    json!({"Resources": {GROUP: {
        "Type": "AWS::Logs::LogGroup",
        "Properties": properties
    }}})
    .to_string()
}

/// The `logGroupClass` Amazon CloudWatch Logs itself reports for `group`, read over that
/// service's own wire — the one reading of what is really in force.
async fn held_class(router: &MultiServiceRouter, case: &str, group: &str) -> Option<String> {
    let (status, answered) = logs(
        router,
        "DescribeLogGroups",
        &json!({"logGroupNamePrefix": group}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeLogGroups must answer 200, got {status} {answered}"
    );
    answered
        .get("logGroups")
        .and_then(Value::as_array)
        .and_then(|groups| {
            groups
                .iter()
                .find(|held| held.get("logGroupName").and_then(Value::as_str) == Some(group))
        })
        .and_then(|held| held.get("logGroupClass").and_then(Value::as_str))
        .map(ToString::to_string)
}

/// `UpdateStack` with a template body, asserted to be ACCEPTED: the verdict on the new
/// declaration is reached on the stack's own timeline, so an update that cannot be applied is
/// answered 200 all the same.
async fn update_stack(router: &MultiServiceRouter, case: &str, stack: &str, body: &str) {
    let (status, answered) = call(
        router,
        "UpdateStack",
        &[member("StackName", stack), member("TemplateBody", body)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected UpdateStack to be accepted, got {status} {answered}"
    );
}

/// One row: the group a stack deploys, the declaration an update submits for it, and whether
/// the owning service has a call that could apply it.
struct Row {
    case: &'static str,
    stack: &'static str,
    group: &'static str,
    /// The class the create declares, or `None` to leave it to the service's own default.
    created_class: Option<&'static str>,
    /// The class the update declares.
    updated_class: Option<&'static str>,
    /// The retention the update declares, which is the property the owning service DOES
    /// publish a call for.
    updated_retention: Option<i64>,
    /// The class the group really carries once the update has been through, which no failed
    /// update and no failed rollback changes.
    in_force: &'static str,
    /// Whether the owning service can apply the change this row's update asks for.
    appliable: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded shape of the defect: a class change the plan classifies as in-place.
            case: "a class change away from the default",
            stack: "logs-class-to-infrequent",
            group: "logs-class-to-infrequent-group",
            created_class: Some("STANDARD"),
            updated_class: Some("INFREQUENT_ACCESS"),
            updated_retention: None,
            in_force: "STANDARD",
            appliable: false,
        },
        Row {
            // The same change in the other direction, which is also the change a rollback of
            // the row above would have to make.
            case: "a class change back towards the default",
            stack: "logs-class-to-standard",
            group: "logs-class-to-standard-group",
            created_class: Some("INFREQUENT_ACCESS"),
            updated_class: Some("STANDARD"),
            updated_retention: None,
            in_force: "INFREQUENT_ACCESS",
            appliable: false,
        },
        Row {
            // A third value of the member's own set, stated over a group created with the
            // default the member documents ("if you omit this parameter, the default of
            // STANDARD is used").
            case: "a class stated for the first time over a defaulted group",
            stack: "logs-class-to-delivery",
            group: "logs-class-to-delivery-group",
            created_class: None,
            updated_class: Some("DELIVERY"),
            updated_retention: None,
            in_force: "STANDARD",
            appliable: false,
        },
        Row {
            // The POSITIVE CONTROL: a property that service publishes a call for
            // (`PutRetentionPolicy`), applied in place on the group that exists.
            case: "a retention change, which that service has a call for",
            stack: "logs-class-retention-control",
            group: "logs-class-retention-control-group",
            created_class: Some("STANDARD"),
            updated_class: Some("STANDARD"),
            updated_retention: Some(14),
            in_force: "STANDARD",
            appliable: true,
        },
    ]
}

#[tokio::test]
async fn a_change_no_call_can_make_fails_the_update_and_its_rollback() {
    for row in rows() {
        let case = row.case;
        let router = router();

        let (status, created) = create_stack(
            &router,
            row.stack,
            &template(row.group, row.created_class, None),
            &[],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200, got {status} {created}"
        );
        let body = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some(CREATE_COMPLETE),
            "case {case:?}: expected the group to be created, got {body}"
        );

        update_stack(
            &router,
            case,
            row.stack,
            &template(row.group, row.updated_class, row.updated_retention),
        )
        .await;
        let body = settled_stack(&router, case, row.stack).await;
        let settled = xml_text(&body, "StackStatus");
        let statuses = resource_event_statuses(&router, case, row.stack, GROUP).await;
        if row.appliable {
            assert_eq!(
                settled.as_deref(),
                Some(UPDATE_COMPLETE),
                "case {case:?}: expected the change that service has a call for to be applied, \
                 got {body}"
            );
            assert_eq!(
                statuses.first().map(String::as_str),
                Some(UPDATE_COMPLETE),
                "case {case:?}: expected the resource's own update to complete, got {statuses:?}"
            );
        } else {
            assert_eq!(
                settled.as_deref(),
                Some(UPDATE_ROLLBACK_FAILED),
                "case {case:?}: expected a change no call can make to leave the stack in \
                 {UPDATE_ROLLBACK_FAILED}, got {body}"
            );
            assert_ne!(
                settled.as_deref(),
                Some(UPDATE_ROLLBACK_COMPLETE),
                "case {case:?}: a rollback that put nothing back must not report as complete, \
                 got {body}"
            );
            // The resource's own stream says both halves: the update failed, and so did the
            // rollback of it (newest first).
            assert_eq!(
                statuses.first().map(String::as_str),
                Some(UPDATE_ROLLBACK_FAILED),
                "case {case:?}: expected the resource's own rollback to be reported failed, got \
                 {statuses:?}"
            );
            assert!(
                statuses.contains(&UPDATE_FAILED.to_string()),
                "case {case:?}: expected the resource's own update to be reported failed, got \
                 {statuses:?}"
            );
            // ...and both of them carry the provider's refusal, which is the rule that service
            // documents for the property.
            for status in [UPDATE_FAILED, UPDATE_ROLLBACK_FAILED] {
                let reason = resource_event_reason(&router, row.stack, GROUP, status).await;
                let (quoted, class) = quoted_and_class(case, &reason);
                assert_eq!(
                    class, INVALID_REQUEST,
                    "case {case:?}: expected the {status} event to report the \
                     {INVALID_REQUEST} class, got {class:?} in {reason:?}"
                );
                assert_eq!(
                    quoted, CLASS_IS_FIXED,
                    "case {case:?}: expected the {status} event to carry the documented rule, \
                     got {quoted:?}"
                );
            }
        }

        // Either way the group carries the class it was created under: nothing in that service
        // can change it, so nothing did.
        let in_force = held_class(&router, case, row.group).await;
        assert_eq!(
            in_force.as_deref(),
            Some(row.in_force),
            "case {case:?}: expected the group to carry the class it was created under, got \
             {in_force:?}"
        );
    }
}
