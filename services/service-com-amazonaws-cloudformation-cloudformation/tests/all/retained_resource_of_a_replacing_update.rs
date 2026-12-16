// SPDX-License-Identifier: CC0-1.0

//! What a REPLACING update does with the OLD physical resource, read off the stack's own event
//! stream and off the service that owns the resource.
//!
//! RULE under test: **the fate of the old physical resource of a replacement is the
//! `UpdateReplacePolicy` the template being deployed declares for that logical resource — a
//! `Retain` asks the owning service for nothing at all, so the stack records exactly one
//! `DELETE_*` event for the old physical id, `DELETE_SKIPPED`, and the resource goes on existing
//! with its contents; any other value (the documented default included) has the owning service
//! delete it, which the stack reports as `DELETE_IN_PROGRESS` followed by the outcome that
//! service answered.** Nothing about the OLD resource decides this: a retained resource is left
//! alone whether or not a delete of it would have been refused, and whether or not the template
//! it was created under declared the attribute.
//!
//! That is the attribute's own documentation ("with the `UpdateReplacePolicy` attribute you can
//! specify how CloudFormation handles the old physical resource … `Retain` — CloudFormation keeps
//! the resource without deleting the resource or its contents"), and it is what a toolkit
//! bootstrap's staging bucket relies on when a redeploy renames it: the assets the earlier deploy
//! published stay readable from the bucket the rename left behind.
//!
//! The rows differ along what the rule generalises over: the policy the deployed template states
//! (`Retain`, `Delete`, and no attribute at all, which is the documented default), whether the
//! template the OLD resource was created under stated the attribute (the upgrade case states it
//! only in the new template), whether the old physical resource would REFUSE its own delete
//! (a bucket holding objects does, an empty one does not), and the TYPE of the resource being
//! replaced — an `AWS::S3::Bucket` renamed, and an `AWS::SSM::Parameter` renamed, which is the
//! same replacement over a service with nothing to hold — and how the replacing deployment
//! reaches the service (`UpdateStack`, and a change set executed on the same stack, which is how
//! a toolkit deploys), and the SPELLING of the property that forces the replacement (a literal
//! name, and one an intrinsic composes).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::{create_change_set, execute_change_set};
use crate::stack_lifecycle::{
    call, create_stack, member, router, settled_stack, xml_blocks, xml_text,
};
use crate::stack_resource_provisioning::s3;
use crate::update_rollback_recovery::parameter_value;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The logical id every template here declares the replaced resource under.
const LOGICAL_ID: &str = "Staging";

/// The object a non-empty bucket holds, in the shape a toolkit publishes its assets under — the
/// content that must survive a retained replacement, and that makes a `DeleteBucket` of the old
/// bucket refusable.
const ASSET_KEY: &str = "assets/0123456789abcdef.zip";
const ASSET_BODY: &[u8] = b"a published asset";

/// Which resource type a row replaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `AWS::S3::Bucket`, renamed — the type whose contents the attribute exists to carry across
    /// a rename.
    Bucket,
    /// `AWS::SSM::Parameter`, renamed — the same replacement over a type that holds a value.
    Parameter,
}

/// What a row's declaration states for `UpdateReplacePolicy`: one of the attribute's documented
/// values, or nothing at all.
///
/// Source: the resource attribute's own published values, which the crate spells in
/// `state::deletion_policy` (`Retain`, `Delete`, `Snapshot`); `Snapshot` is not read here because
/// neither type under test has a snapshot call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Policy {
    Retain,
    Delete,
    Unstated,
}

impl Policy {
    /// The attribute's value as a template spells it, or `None` where the declaration states none.
    fn declared(self) -> Option<&'static str> {
        match self {
            Self::Retain => Some(
                service_com_amazonaws_cloudformation_cloudformation::state::deletion_policy::RETAIN,
            ),
            Self::Delete => Some(
                service_com_amazonaws_cloudformation_cloudformation::state::deletion_policy::DELETE,
            ),
            Self::Unstated => None,
        }
    }

    /// Whether the old physical resource is kept — which is what `Retain` alone asks for, the
    /// documented default being to delete it.
    fn keeps_the_old_resource(self) -> bool {
        self == Self::Retain
    }
}

/// How the replacing deployment reaches the service.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Deployment {
    /// `UpdateStack` with the new template body.
    UpdateStack,
    /// A change set created against the live stack and then executed, which is how a toolkit
    /// deploys a revision of its own stack.
    ChangeSet,
}

/// One row: what the stack deploys first and what the replacing update deploys.
struct Row {
    case: &'static str,
    stack: &'static str,
    kind: Kind,
    /// The physical name the first deployment asks for.
    before: &'static str,
    /// The physical name the replacing update asks for.
    after: &'static str,
    /// The `UpdateReplacePolicy` the FIRST template states.
    policy_before: Policy,
    /// The `UpdateReplacePolicy` the template being DEPLOYED states — the one that governs.
    policy_after: Policy,
    /// Whether the old physical resource is left holding content, so a delete of it would be
    /// refused by the service that owns it.
    non_empty: bool,
    /// How the replacing deployment is submitted.
    deployment: Deployment,
    /// Whether the name-bearing property is written as an INTRINSIC rather than as a literal —
    /// which is how a toolkit template composes its staging bucket's name.
    composed_name: bool,
}

const ROWS: &[Row] = &[
    Row {
        // The toolkit upgrade: the old template stated no attribute, the new one states
        // `Retain`, and the bucket being replaced still holds what an earlier deploy published.
        case: "a rename that adds UpdateReplacePolicy: Retain, with the old bucket non-empty",
        stack: "retained-replacement-upgrade",
        kind: Kind::Bucket,
        before: "retained-replacement-upgrade-a",
        after: "retained-replacement-upgrade-b",
        policy_before: Policy::Unstated,
        policy_after: Policy::Retain,
        non_empty: true,
        deployment: Deployment::UpdateStack,
        composed_name: false,
    },
    Row {
        // The name written as an INTRINSIC, the way a toolkit composes its staging bucket's
        // name: the SPELLING of the property that forces the replacement changes nothing about
        // what becomes of the resource being replaced.
        case: "a rename whose bucket name is composed by an intrinsic, retained",
        stack: "retained-replacement-composed",
        kind: Kind::Bucket,
        before: "retained-replacement-composed-a",
        after: "retained-replacement-composed-b",
        policy_before: Policy::Unstated,
        policy_after: Policy::Retain,
        non_empty: true,
        deployment: Deployment::UpdateStack,
        composed_name: true,
    },
    Row {
        // The same upgrade deployed through a CHANGE SET, which is how a toolkit submits its own
        // revision: the plan is executed on the live stack, and the cleanup it leaves behind is
        // the same one.
        case: "the same rename deployed through a change set",
        stack: "retained-replacement-change-set",
        kind: Kind::Bucket,
        before: "retained-replacement-change-set-a",
        after: "retained-replacement-change-set-b",
        policy_before: Policy::Unstated,
        policy_after: Policy::Retain,
        non_empty: true,
        deployment: Deployment::ChangeSet,
        composed_name: false,
    },
    Row {
        // The same policy over an EMPTY bucket: a delete would have gone through, and still
        // nothing is asked of Amazon S3.
        case: "a rename retaining an empty bucket",
        stack: "retained-replacement-empty",
        kind: Kind::Bucket,
        before: "retained-replacement-empty-a",
        after: "retained-replacement-empty-b",
        policy_before: Policy::Retain,
        policy_after: Policy::Retain,
        non_empty: false,
        deployment: Deployment::UpdateStack,
        composed_name: false,
    },
    Row {
        // The documented DEFAULT: no attribute at all, so the old bucket is deleted.
        case: "a rename stating no UpdateReplacePolicy, so the old bucket is deleted",
        stack: "retained-replacement-default",
        kind: Kind::Bucket,
        before: "retained-replacement-default-a",
        after: "retained-replacement-default-b",
        policy_before: Policy::Retain,
        policy_after: Policy::Unstated,
        non_empty: false,
        deployment: Deployment::UpdateStack,
        composed_name: false,
    },
    Row {
        // `Delete` stated outright, over the same empty bucket.
        case: "a rename stating UpdateReplacePolicy: Delete",
        stack: "retained-replacement-deleted",
        kind: Kind::Bucket,
        before: "retained-replacement-deleted-a",
        after: "retained-replacement-deleted-b",
        policy_before: Policy::Retain,
        policy_after: Policy::Delete,
        non_empty: false,
        deployment: Deployment::UpdateStack,
        composed_name: false,
    },
    Row {
        // Another TYPE under the same attribute: the parameter the rename leaves behind keeps
        // the value it held.
        case: "a renamed parameter retained by the deployed template",
        stack: "retained-replacement-parameter",
        kind: Kind::Parameter,
        before: "/retained/replacement/a",
        after: "/retained/replacement/b",
        policy_before: Policy::Unstated,
        policy_after: Policy::Retain,
        non_empty: false,
        deployment: Deployment::UpdateStack,
        composed_name: false,
    },
    Row {
        case: "a renamed parameter the deployed template states no policy for",
        stack: "retained-replacement-parameter-default",
        kind: Kind::Parameter,
        before: "/retained/replacement/default/a",
        after: "/retained/replacement/default/b",
        policy_before: Policy::Retain,
        policy_after: Policy::Unstated,
        non_empty: false,
        deployment: Deployment::ChangeSet,
        composed_name: false,
    },
];

/// The value every deployed parameter carries, so a retained one is read back by its content.
const PARAMETER_VALUE: &str = "a staged value";

/// The name-bearing property as the row spells it: the literal name, or the same name composed
/// by an intrinsic out of its last segment — which is the shape a toolkit template writes.
fn declared_name(row: &Row, name: &str) -> Value {
    if !row.composed_name {
        return json!(name);
    }
    let (head, tail) = name
        .rsplit_once('-')
        .unwrap_or_else(|| panic!("a composed name must carry a segment to compose, got {name:?}"));
    json!({"Fn::Join": ["-", [head, {"Fn::Sub": tail}]]})
}

/// The template one half of a row deploys: the single resource, named `name`, carrying the
/// row's attribute where it states one.
fn template(row: &Row, name: &str, policy: Policy) -> String {
    let declared = declared_name(row, name);
    let mut resource = match row.kind {
        Kind::Bucket => json!({
            "Type": "AWS::S3::Bucket",
            "Properties": {"BucketName": declared},
        }),
        Kind::Parameter => json!({
            "Type": "AWS::SSM::Parameter",
            "Properties": {"Name": declared, "Type": "String", "Value": PARAMETER_VALUE},
        }),
    };
    if let Some(stated) = policy.declared() {
        resource["UpdateReplacePolicy"] = json!(stated);
    }
    json!({
        "Resources": {LOGICAL_ID: resource},
        "Outputs": {"Name": {"Value": {"Ref": LOGICAL_ID}}},
    })
    .to_string()
}

/// Submit the replacing revision the way the row asks for, asserted ACCEPTED — what the
/// deployment then did is read off the status the stack settles on and off its events.
async fn deploy_the_revision(case: &str, router: &MultiServiceRouter, row: &Row, body: &str) {
    match row.deployment {
        Deployment::UpdateStack => {
            let (code, answered) = call(
                router,
                "UpdateStack",
                &[
                    member("StackName", row.stack),
                    member("TemplateBody", body),
                ],
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: UpdateStack must be accepted, got {code} {answered}"
            );
        }
        Deployment::ChangeSet => {
            let change_set = "retained-replacement-plan";
            let (code, created) = create_change_set(
                router,
                row.stack,
                change_set,
                &[
                    member("ChangeSetType", "UPDATE"),
                    member("TemplateBody", body),
                ],
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: CreateChangeSet must answer 200, got {code} {created}"
            );
            // The plan is executable once the change set has been computed, which is the stack's
            // own clock: poll for that CONDITION rather than for an interval.
            let deadline = std::time::Instant::now() + COMPUTED_DEADLINE;
            let executed = loop {
                let (code, answered) =
                    execute_change_set(router, change_set, Some(row.stack)).await;
                if code == 200 {
                    break answered;
                }
                assert!(
                    answered.contains("InvalidChangeSetStatus")
                        && std::time::Instant::now() < deadline,
                    "case {case:?}: ExecuteChangeSet must be accepted, got {code} {answered}"
                );
                tokio::time::sleep(POLL_INTERVAL).await;
            };
            assert!(
                !executed.is_empty(),
                "case {case:?}: ExecuteChangeSet must answer an envelope"
            );
        }
    }
}

/// How long a poll waits before asking again, while a change set is still being computed.
///
/// Chosen: short beside the span the stack's own clock gives that computation, so the first
/// look after it concludes carries the execution through.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

/// How long the poll above keeps looking before it reports the refusal it kept being answered —
/// generous, because the only thing it bounds is a computation that never concluded.
const COMPUTED_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);

/// The `ResourceStatus` values the stack's event stream carries for the resource `LOGICAL_ID`
/// under the physical id `physical_id`, oldest first — `DescribeStackEvents` reports them "in
/// reverse chronological order", so the log is reversed to read as the operation ran.
async fn statuses_of(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    physical_id: &str,
) -> Vec<String> {
    let (code, body) = call(
        router,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents({stack}) must answer 200, got {code} {body}"
    );
    let mut statuses: Vec<String> = xml_blocks(&body, "member")
        .iter()
        .filter(|entry| xml_text(entry, "LogicalResourceId").as_deref() == Some(LOGICAL_ID))
        .filter(|entry| xml_text(entry, "PhysicalResourceId").as_deref() == Some(physical_id))
        .filter_map(|entry| xml_text(entry, "ResourceStatus"))
        .collect();
    statuses.reverse();
    statuses
}

/// Whether the service that owns the row's type still holds the resource `name`.
async fn still_exists(router: &MultiServiceRouter, row: &Row, name: &str) -> bool {
    match row.kind {
        Kind::Bucket => s3(router, "HEAD", &format!("/{name}"), b"").await.status == 200,
        Kind::Parameter => parameter_value(router, name).await.is_some(),
    }
}

/// The object the row's old bucket holds, read back as a client reads it — `None` where the
/// bucket itself is gone or holds no such object.
async fn asset_body(router: &MultiServiceRouter, bucket: &str) -> Option<String> {
    let read = s3(router, "GET", &format!("/{bucket}/{ASSET_KEY}"), b"").await;
    (read.status == 200).then_some(read.body)
}

#[tokio::test]
async fn a_replacing_update_keeps_the_old_resource_its_template_declares_retain_for() {
    for row in ROWS {
        let case = row.case;
        let router = router();

        let (code, created) = create_stack(
            &router,
            row.stack,
            &template(row, row.before, row.policy_before),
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
            "case {case:?}: expected the create to settle complete, got {described}"
        );
        assert!(
            still_exists(&router, row, row.before).await,
            "case {case:?}: the create must have provisioned {:?}",
            row.before
        );

        // What a client published into the resource before the rename, which is what a retained
        // resource must still hold afterwards.
        if row.non_empty {
            let written = s3(
                &router,
                "PUT",
                &format!("/{}/{ASSET_KEY}", row.before),
                ASSET_BODY,
            )
            .await;
            assert_eq!(
                written.status, 200,
                "case {case:?}: the asset must be published into {:?} first, got {} {}",
                row.before, written.status, written.body
            );
        }

        deploy_the_revision(
            case,
            &router,
            row,
            &template(row, row.after, row.policy_after),
        )
        .await;
        let redescribed = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&redescribed, "StackStatus").as_deref(),
            Some(status::UPDATE_COMPLETE),
            "case {case:?}: expected the update to settle complete, got {redescribed}"
        );

        // The replacement really is in force: the stack now tracks the new physical resource and
        // the owning service holds it.
        assert_eq!(
            crate::stack_resource_provisioning::output_value(&redescribed, "Name"),
            row.after,
            "case {case:?}: expected the stack to publish the replacement {:?}, got {redescribed}",
            row.after
        );
        assert!(
            still_exists(&router, row, row.after).await,
            "case {case:?}: the update must have provisioned {:?}",
            row.after
        );

        // ...and what became of the OLD physical resource is what the deployed template's
        // attribute asked for, in the events the stack recorded for that id and in the owning
        // service.
        let recorded = statuses_of(&router, case, row.stack, row.before).await;
        let teardown: Vec<&str> = recorded
            .iter()
            .map(String::as_str)
            .filter(|status| status.starts_with("DELETE_"))
            .collect();
        let kept = row.policy_after.keeps_the_old_resource();
        if kept {
            assert_eq!(
                teardown,
                vec![resource_status::DELETE_SKIPPED],
                "case {case:?}: expected the retained {:?} to record exactly one \
                 {} row and no delete at all, got {recorded:?}",
                row.before,
                resource_status::DELETE_SKIPPED,
            );
        } else {
            assert_eq!(
                teardown,
                vec![
                    resource_status::DELETE_IN_PROGRESS,
                    resource_status::DELETE_COMPLETE,
                ],
                "case {case:?}: expected the replaced {:?} to be deleted, got {recorded:?}",
                row.before,
            );
        }
        assert_eq!(
            still_exists(&router, row, row.before).await,
            kept,
            "case {case:?}: expected the old resource {:?} to be {} the update, got the opposite",
            row.before,
            if kept { "kept by" } else { "deleted by" },
        );

        // A retained resource keeps its CONTENTS, which is the whole point of the attribute: the
        // asset an earlier deploy published is still readable from the bucket the rename left
        // behind, and the retained parameter still carries its value.
        if row.non_empty {
            assert_eq!(
                asset_body(&router, row.before).await.as_deref(),
                Some(String::from_utf8_lossy(ASSET_BODY).as_ref()),
                "case {case:?}: expected the retained {:?} to still hold {ASSET_KEY:?}",
                row.before,
            );
        }
        if kept && row.kind == Kind::Parameter {
            assert_eq!(
                parameter_value(&router, row.before).await.as_deref(),
                Some(PARAMETER_VALUE),
                "case {case:?}: expected the retained parameter {:?} to still carry its value",
                row.before,
            );
        }
    }
}
