// SPDX-License-Identifier: CC0-1.0

//! An `AWS::Logs::LogGroup` that declares `DeletionProtectionEnabled`, end to end over the
//! awsQuery wire with Amazon CloudWatch Logs mounted beside CloudFormation on one engine.
//!
//! RULE under test: **a property the owning service carries on its create and publishes a call
//! of its own to change on the live resource is applied both ways — the group is created with
//! the protection its declaration states and an update flips it on the group that exists — and
//! while that protection is ON, that service refuses to remove the group, so the stack's
//! deletion ends `DELETE_FAILED` carrying the exception its provider raises for a refused
//! request, the group stays where it is, and the stack in that state takes no update until the
//! protection is lifted.**
//!
//! Why it matters: deletion protection is the documented way to keep a log group from being
//! destroyed, and a stack is how it is normally declared ("when enabled on a log group,
//! deletion protection blocks all deletion operations until it is explicitly disabled"). A
//! deployment that cannot carry the property at all leaves the template undeployable; one that
//! reported the group created without it would hand a client a group that a later
//! `DeleteStack` silently destroys; and a deletion reported complete while the protected group
//! is still there would hide the one thing the protection exists to say.
//!
//! The rows differ along what the rule generalises over: the VALUE the declaration states
//! (true, false), WHERE it is stated (on the create, on a later update, withdrawn by an update
//! so the group goes back to the default a create without it has), and therefore which way the
//! stack's own deletion ends. The recorded instance that led here is the first row; the rest
//! are rows it did not cite.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{quoted_and_class, refusal};
use crate::logs_group_children_resources::logs;
use crate::stack_lifecycle::{
    call, create_stack, member, resource_event_reason, router, settled_stack, xml_text,
};

/// The logical id of the group every row declares.
const GROUP: &str = "Group";

/// The statuses these rows hold the stack to.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";
const DELETE_FAILED: &str = "DELETE_FAILED";

/// The `HandlerErrorCode` class a refused REQUEST is reported under, one of the model's own
/// `HandlerErrorCode` values.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The whole message the `AWS::Logs::LogGroup` provider's refusal of a removal carries: the
/// resource-provider plugin's invalid-request wording stating the type that provider manages,
/// and nothing else.
const REFUSED_REMOVAL: &str = "Invalid request provided: AWS::Logs::LogGroup";

/// The template one row deploys: the group, with `DeletionProtectionEnabled` declared where the
/// row states one at all.
fn template(group: &str, protection: Option<bool>) -> String {
    let mut properties = json!({"LogGroupName": group});
    if let Some(protection) = protection {
        properties["DeletionProtectionEnabled"] = json!(protection);
    }
    json!({"Resources": {GROUP: {
        "Type": "AWS::Logs::LogGroup",
        "Properties": properties
    }}})
    .to_string()
}

/// The `deletionProtectionEnabled` Amazon CloudWatch Logs itself reports for `group`, read over
/// that service's own wire — the one reading of what is really in force.
///
/// `None` is a group that service no longer holds at all.
async fn held_protection(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> Option<bool> {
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
        .map(|held| {
            held.get("deletionProtectionEnabled")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        })
}

/// `UpdateStack` with a template body, asserted to be ACCEPTED: the verdict on the new
/// declaration is reached on the stack's own timeline.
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

/// `DeleteStack`, asserted to be ACCEPTED: whether the resources really go is reached on the
/// stack's own timeline, so a deletion its owning service refuses is answered 200 all the same.
async fn delete_stack(router: &MultiServiceRouter, case: &str, stack: &str) {
    let (status, answered) = call(router, "DeleteStack", &[member("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DeleteStack to be accepted, got {status} {answered}"
    );
}

/// One row: what the create declares, what an update re-declares, and the protection the group
/// then really carries.
struct Row {
    case: &'static str,
    stack: &'static str,
    group: &'static str,
    /// The value the create declares, or `None` where it declares no such property at all.
    created_with: Option<bool>,
    /// The value an update re-declares — `Some(None)` being an update that drops the property —
    /// or `None` for a row that never updates the stack.
    updated_to: Option<Option<bool>>,
    /// The protection the group carries when the stack's deletion is asked for.
    protected: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded shape of the defect: a template declaring the protection, whose
            // group the deployment could not create at all.
            case: "the protection declared on the create",
            stack: "logs-protection-created-on",
            group: "logs-protection-created-on-group",
            created_with: Some(true),
            updated_to: None,
            protected: true,
        },
        Row {
            case: "the protection declared OFF on the create",
            stack: "logs-protection-created-off",
            group: "logs-protection-created-off-group",
            created_with: Some(false),
            updated_to: None,
            protected: false,
        },
        Row {
            case: "the protection turned on by an update of an unprotected group",
            stack: "logs-protection-update-on",
            group: "logs-protection-update-on-group",
            created_with: None,
            updated_to: Some(Some(true)),
            protected: true,
        },
        Row {
            case: "the protection turned off by an update of a protected group",
            stack: "logs-protection-update-off",
            group: "logs-protection-update-off-group",
            created_with: Some(true),
            updated_to: Some(Some(false)),
            protected: false,
        },
        Row {
            case: "the protection dropped from the declaration by an update",
            stack: "logs-protection-update-dropped",
            group: "logs-protection-update-dropped-group",
            created_with: Some(true),
            updated_to: Some(None),
            protected: false,
        },
    ]
}

#[tokio::test]
async fn a_declared_deletion_protection_is_in_force_and_blocks_the_stacks_own_deletion() {
    for row in rows() {
        let case = row.case;
        let router = router();

        let (status, created) = create_stack(
            &router,
            row.stack,
            &template(row.group, row.created_with),
            &[],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200, got {status} {created}"
        );
        let stack_id = xml_text(&created, "StackId").unwrap_or_default();
        let body = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&body, "StackStatus").as_deref(),
            Some(CREATE_COMPLETE),
            "case {case:?}: expected the declared group to be created, got {body}"
        );
        // What the create itself put in force, read through that service's own wire.
        let after_create = held_protection(&router, case, row.group).await;
        assert_eq!(
            after_create,
            Some(row.created_with.unwrap_or(false)),
            "case {case:?}: expected the create to put the declared protection in force, got \
             {after_create:?}"
        );

        if let Some(updated_to) = row.updated_to {
            update_stack(&router, case, row.stack, &template(row.group, updated_to)).await;
            let body = settled_stack(&router, case, row.stack).await;
            assert_eq!(
                xml_text(&body, "StackStatus").as_deref(),
                Some(UPDATE_COMPLETE),
                "case {case:?}: expected the re-declared protection to be applied in place, got \
                 {body}"
            );
        }
        let in_force = held_protection(&router, case, row.group).await;
        assert_eq!(
            in_force,
            Some(row.protected),
            "case {case:?}: expected the group to carry the protection {:?}, got {in_force:?}",
            row.protected
        );

        // ...and what the protection DOES: the stack's own deletion is refused while it is on,
        // and carried out once it is not.
        delete_stack(&router, case, row.stack).await;
        let body = settled_stack(&router, case, &stack_id).await;
        let settled = xml_text(&body, "StackStatus");
        if row.protected {
            assert_eq!(
                settled.as_deref(),
                Some(DELETE_FAILED),
                "case {case:?}: expected the protected group to fail the stack's deletion, got \
                 {body}"
            );
            let reason =
                resource_event_reason(&router, &stack_id, GROUP, DELETE_FAILED).await;
            let (quoted, class) = quoted_and_class(case, &reason);
            assert_eq!(
                class, INVALID_REQUEST,
                "case {case:?}: expected the {INVALID_REQUEST} class, got {class:?} in {reason:?}"
            );
            assert_eq!(
                quoted, REFUSED_REMOVAL,
                "case {case:?}: expected the provider's own wording of the refused removal, got \
                 {quoted:?}"
            );
            let still = held_protection(&router, case, row.group).await;
            assert_eq!(
                still,
                Some(true),
                "case {case:?}: expected the refused deletion to leave the group where it was, \
                 got {still:?}"
            );
        } else {
            assert_eq!(
                settled.as_deref(),
                Some(DELETE_COMPLETE),
                "case {case:?}: expected the unprotected group's stack to be deleted, got {body}"
            );
            let gone = held_protection(&router, case, row.group).await;
            assert_eq!(
                gone, None,
                "case {case:?}: expected the group to be gone from the owning service, got \
                 {gone:?}"
            );
        }
    }
}

/// What a stack whose deletion the protection refused will and will not do next: it takes no
/// update at all while it is `DELETE_FAILED`, and once the protection is lifted on the live
/// group — through the owning service's own call for exactly that — the deletion goes through.
#[tokio::test]
async fn a_delete_failed_stack_takes_no_update_and_deletes_once_the_protection_is_lifted() {
    let case = "a stack left DELETE_FAILED by a protected group";
    let stack = "logs-protection-delete-failed";
    let group = "logs-protection-delete-failed-group";
    let router = router();

    let (status, created) =
        create_stack(&router, stack, &template(group, Some(true)), &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must answer 200, got {status} {created}"
    );
    let stack_id = xml_text(&created, "StackId").unwrap_or_default();
    let body = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&body, "StackStatus").as_deref(),
        Some(CREATE_COMPLETE),
        "case {case:?}: expected the declared group to be created, got {body}"
    );

    delete_stack(&router, case, stack).await;
    let body = settled_stack(&router, case, &stack_id).await;
    assert_eq!(
        xml_text(&body, "StackStatus").as_deref(),
        Some(DELETE_FAILED),
        "case {case:?}: expected the protected group to fail the stack's deletion, got {body}"
    );

    // An update of a stack in that state is refused before anything is deployed: the stack's
    // own failure is what a client has to resolve first.
    let (status, answered) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", &stack_id),
            member("TemplateBody", &template(group, Some(false))),
        ],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the update of a DELETE_FAILED stack to be refused, got {status} \
         {answered}"
    );
    let (code, message) = refusal(&answered);
    assert_eq!(
        code, "ValidationError",
        "case {case:?}: expected a ValidationError, got {code:?} with {message:?}"
    );
    assert_eq!(
        message,
        format!("Stack:{stack_id} is in {DELETE_FAILED} state and can not be updated."),
        "case {case:?}: expected the refusal to name the stack and the state it is in, got \
         {message:?}"
    );

    // The protection lifted on the LIVE group, which is the one thing that unblocks the
    // deletion: the same call that service publishes for turning it off.
    let (status, answered) = logs(
        &router,
        "PutLogGroupDeletionProtection",
        &json!({"logGroupIdentifier": group, "deletionProtectionEnabled": false}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutLogGroupDeletionProtection must answer 200, got {status} {answered}"
    );

    delete_stack(&router, case, &stack_id).await;
    let body = settled_stack(&router, case, &stack_id).await;
    assert_eq!(
        xml_text(&body, "StackStatus").as_deref(),
        Some(DELETE_COMPLETE),
        "case {case:?}: expected the retried deletion to go through once the protection was \
         lifted, got {body}"
    );
    let gone = held_protection(&router, case, group).await;
    assert_eq!(
        gone, None,
        "case {case:?}: expected the group to be gone from the owning service, got {gone:?}"
    );
}
