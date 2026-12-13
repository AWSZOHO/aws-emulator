// SPDX-License-Identifier: CC0-1.0

//! What a stack RECORDS once the rollback of a failed update has settled, driven end to end
//! over CloudFormation's own wire.
//!
//! RULE under test: "if the stack update fails, CloudFormation rolls back the stack to the
//! previous stack configuration" — so once the rollback has settled, the stack records exactly
//! the resources that configuration declares: a resource only the FAILED update's template
//! declared is one the rolled-back stack no longer holds, whatever became of the resource in
//! the service that owns it, and a resource the previous configuration declares is still
//! reported. The resources the failed update added are removed in the rollback's own CLEANUP
//! phase ("UPDATE_ROLLBACK_COMPLETE_CLEANUP_IN_PROGRESS — CloudFormation is cleaning up the
//! resources after the rollback"), so a client reading the stack back after the rollback sees
//! the shape it had before the update.
//!
//! The rows differ along what the rule generalises over: how many resources only the failed
//! update declared (one, two) and which TYPE they are — a type an owning service provisions
//! (`AWS::SSM::Parameter`) and the two types CloudFormation itself holds
//! (`AWS::CloudFormation::WaitConditionHandle` and the `AWS::CloudFormation::WaitCondition`
//! whose expiry is what fails the update).
//!
//! Every wait is a poll for the CONDITION the stack settles into, under a generous deadline:
//! nothing sleeps for a span and nothing asserts on elapsed time.

use serde_json::{json, Value};

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{call, create_stack, member, settled_stack_status, xml_texts, REGION};
use crate::stack_lifecycle::{acknowledging_iam, iam, router};
use crate::update_rollback_recovery::{parameter, template, template_with_an_unsignalled_gate};

/// Every `LogicalResourceId` a stack reports right now.
async fn recorded_resources(stack: &str, router: &smithy_server_runtime::MultiServiceRouter) -> Vec<String> {
    let (http_status, body) = call(
        router,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "DescribeStackResources {stack:?}: expected 200, got {http_status} {body}"
    );
    let mut reported = xml_texts(&body, "LogicalResourceId");
    reported.sort();
    reported
}

#[tokio::test]
async fn a_rolled_back_update_leaves_the_stack_recording_the_previous_configuration() {
    // (case, stack, the resources in force, the resources the failed update adds beside the
    //  wait that fails it, the logical ids the rolled-back stack must record)
    let rows: Vec<(&str, &str, Value, Value, Vec<&str>)> = vec![
        (
            "a failed update that added nothing but the wait it was held at",
            "rollback-drops-wait",
            json!({"Keep": parameter("/rollback-drops-wait/p", "before")}),
            json!({}),
            vec!["Keep"],
        ),
        (
            "a failed update that added a resource of an owning service",
            "rollback-drops-added",
            json!({"Keep": parameter("/rollback-drops-added/p", "before")}),
            json!({"Added": parameter("/rollback-drops-added/added", "added")}),
            vec!["Keep"],
        ),
        (
            "a failed update that added two resources",
            "rollback-drops-both",
            json!({"Keep": parameter("/rollback-drops-both/p", "before")}),
            json!({
                "Added": parameter("/rollback-drops-both/added", "added"),
                "Second": parameter("/rollback-drops-both/second", "second"),
            }),
            vec!["Keep"],
        ),
    ];

    for (case, stack, in_force, added, expected) in rows {
        let router = router();
        let created = template(in_force.clone());
        let (http_status, body) = create_stack(&router, stack, &created, &[]).await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: expected CreateStack to succeed, got {http_status} {body}"
        );
        let settled = settled_stack_status("the create settles", &router, REGION, stack).await;
        assert_eq!(
            settled,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the create to complete, got {settled:?}"
        );

        // The failed update: everything in force, plus what this row adds, plus the wait
        // condition nothing signals — which is what fails the update with no call of a
        // client's.
        let mut updated = match in_force {
            Value::Object(members) => members,
            other => panic!("case {case:?}: a Resources section must be an object, got {other:?}"),
        };
        if let Value::Object(members) = added {
            for (logical_id, declaration) in members {
                updated.insert(logical_id, declaration);
            }
        }
        let revised = template_with_an_unsignalled_gate(Value::Object(updated));
        let (http_status, body) = call(
            &router,
            "UpdateStack",
            &[member("StackName", stack), member("TemplateBody", &revised)],
        )
        .await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: expected UpdateStack to succeed, got {http_status} {body}"
        );

        // The wait runs out, the update fails and the rollback it owes settles the stack: the
        // status is polled for rather than waited out.
        let settled = settled_stack_status("the rollback settles", &router, REGION, stack).await;
        assert_eq!(
            settled,
            status::UPDATE_ROLLBACK_COMPLETE,
            "case {case:?}: expected the stack to settle rolled back, got {settled:?}"
        );

        let reported = recorded_resources(stack, &router).await;
        let mut wanted: Vec<String> = expected.iter().map(|id| (*id).to_string()).collect();
        wanted.sort();
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected the rolled-back stack to record {wanted:?}, got {reported:?}"
        );
    }
}

/// The same rule where the rollback had to be RESUMED: a rollback the owning service refused
/// leaves the stack in `UPDATE_ROLLBACK_FAILED`, and the `ContinueUpdateRollback` that gets it
/// out — "CloudFormation sets the status of the specified resources to UPDATE_COMPLETE and
/// continues to roll back the stack" — removes the resources only the failed update declared
/// just as the rollback it resumes would have. The resource `ResourcesToSkip` names is the one
/// exception: it is "left exactly as the failed update made them", so the stack goes on
/// recording it.
#[tokio::test]
async fn a_resumed_rollback_drops_the_resources_only_the_failed_update_declared() {
    let router = router();
    let stack = "resumed-rollback-drops-added";
    let role_name = "resumed-rollback-drops-added-role";
    let parameter_name = "/resumed-rollback-drops-added/p";
    // The role the rollback will not be able to put back, deleted outside CloudFormation —
    // "this might occur when a stack attempts to roll back to an old database that was
    // deleted outside of CloudFormation".
    let role = |description: &str| {
        json!({
            "Type": "AWS::IAM::Role",
            "Properties": {
                "RoleName": role_name,
                "AssumeRolePolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [{
                        "Effect": "Allow",
                        "Principal": {"Service": "ec2.amazonaws.com"},
                        "Action": "sts:AssumeRole",
                    }],
                },
                "Description": description,
            },
        })
    };

    let created = template(json!({"TheRole": role("before")}));
    let (http_status, body) = create_stack(&router, stack, &created, &acknowledging_iam(&[])).await;
    assert_eq!(
        http_status, 200,
        "expected CreateStack to succeed, got {http_status} {body}"
    );
    let settled = settled_stack_status("the create settles", &router, REGION, stack).await;
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "expected the create to complete, got {settled:?}"
    );

    // The failed update changes the role AND adds a resource of its own beside the wait
    // nothing signals.
    let updated = template_with_an_unsignalled_gate(json!({
        "TheRole": role("after"),
        "Added": parameter(parameter_name, "added"),
    }));
    let mut members = vec![
        member("StackName", stack),
        member("TemplateBody", &updated),
    ];
    members.extend(acknowledging_iam(&[]));
    let (http_status, body) = call(&router, "UpdateStack", &members).await;
    assert_eq!(
        http_status, 200,
        "expected UpdateStack to succeed, got {http_status} {body}"
    );
    let (http_status, body) = iam(&router, "DeleteRole", &[("RoleName", role_name)]).await;
    assert_eq!(
        http_status, 200,
        "expected the role to be deleted outside CloudFormation, got {http_status} {body}"
    );

    let failed = settled_stack_status("the rollback settles", &router, REGION, stack).await;
    assert_eq!(
        failed,
        status::UPDATE_ROLLBACK_FAILED,
        "expected the rollback the owning service refused to fail, got {failed:?}"
    );

    let (http_status, body) = call(
        &router,
        "ContinueUpdateRollback",
        &[
            member("StackName", stack),
            member("ResourcesToSkip.member.1", "TheRole"),
        ],
    )
    .await;
    assert_eq!(
        http_status, 200,
        "expected ContinueUpdateRollback to be accepted, got {http_status} {body}"
    );
    let completed = settled_stack_status("the resumption settles", &router, REGION, stack).await;
    assert_eq!(
        completed,
        status::UPDATE_ROLLBACK_COMPLETE,
        "expected the resumed rollback to complete, got {completed:?}"
    );

    // Only the skipped resource is left: everything the failed update added — its own
    // resource and the wait it was held at — is gone from the stack's record.
    let reported = recorded_resources(stack, &router).await;
    assert_eq!(
        reported,
        vec!["TheRole".to_string()],
        "expected the resumed rollback to leave only the skipped resource recorded, got \
         {reported:?}"
    );
}
