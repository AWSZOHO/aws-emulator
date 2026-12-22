// SPDX-License-Identifier: CC0-1.0

//! The IDENTITY and the NAME of the `AWS::AutoScaling::*` resources a stack declares ON one of
//! its Auto Scaling groups — the lifecycle hook, the scheduled action and the scaling policy —
//! end to end: the CloudFormation calls over its awsQuery wire, the resources over Amazon EC2
//! Auto Scaling's own.
//!
//! Four rules, one per test below.
//!
//! 1. **The property that names the PARENT such a resource lives inside is create-only**: the
//!    owning service addresses a hook, an action and a policy by its group — every call on one
//!    takes `AutoScalingGroupName` beside the resource's own name, and the group it was on
//!    would keep the resource this stack put there — so a revision naming another group asks
//!    for a resource the one that exists cannot become. A change set therefore stages it as a
//!    `Modify` with `Replacement` `True` and that property's own `RequiresRecreation`
//!    `Always`, while a property the owning service's own upsert WRITES stages as an in-place
//!    `Modify` (`Replacement` `False`, `RequiresRecreation` `Never`).
//! 2. **A member a resource type's schema states no property for is refused before anything is
//!    deployed**: Amazon EC2 Auto Scaling reports a `GlobalTimeout` for a hook — a value it
//!    DERIVES — and `AWS::AutoScaling::LifecycleHook` publishes no property for it, so a
//!    template that sets one fails the pre-deployment property validation, exactly as a
//!    misspelled member does, and a declaration every member of which the type HAS is deployed.
//! 3. **A name the template states in a property the type publishes is the name the resource
//!    carries, and the identity the owning service MINTED survives an in-place edit**: a
//!    scaling policy is created under the `PolicyName` the declaration states (and under
//!    CloudFormation's generated name only where it states none), and an edit of a property
//!    `PutScalingPolicy` writes leaves the `PolicyARN` that service minted — which is what the
//!    type's `Ref` returns — exactly as it was.
//! 4. **A name property the type's schema marks READ-ONLY is not settable**: an
//!    `AWS::AutoScaling::ScheduledAction` publishes `ScheduledActionName` as a return value
//!    alone, so CloudFormation mints the name whatever the template asks for.
//!
//! Why it matters: the change set is the contract a client reviews before executing, so a plan
//! that calls a create-only change an in-place modify hides a recreation from a
//! replacement-blocking review; a validation that never fires leaves a client with a failed
//! stack and no machine-readable reason; and a client that names a policy to reference it from
//! elsewhere — or reads the ARN of one into an alarm, an export or another stack — finds every
//! such reference broken when the emulator renames or recreates the resource.
//!
//! Nothing here waits out a span: every case looks AGAIN for the condition it is about — the
//! stack's own settled status, the owning service's answer — never for how fast the host runs.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::change_set_lifecycle::settle_the_store;
use crate::harness::{
    call, create_stack, member, router, router_with_engine, settled_stack, stack_event_reasons,
    xml_blocks, xml_text, REGION,
};
use crate::stack_lifecycle::{autoscaling, list_members, output_value};
use service_com_amazonaws_cloudformation_cloudformation::state::change_action;
use service_com_amazonaws_cloudformation_cloudformation::state::change_plan::{
    replacement, requires_recreation,
};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The logical ids the templates below declare.
const LAUNCH_TEMPLATE: &str = "Lt";
const GROUP_A: &str = "AsgA";
const GROUP_B: &str = "AsgB";
const HOOK: &str = "Hook";
const ACTION: &str = "Action";
const POLICY: &str = "Policy";

/// The resource types they are declared under.
const LIFECYCLE_HOOK_TYPE: &str = "AWS::AutoScaling::LifecycleHook";
const SCHEDULED_ACTION_TYPE: &str = "AWS::AutoScaling::ScheduledAction";
const SCALING_POLICY_TYPE: &str = "AWS::AutoScaling::ScalingPolicy";

/// The property each of the three declares the GROUP it belongs to in — "the name of the Auto
/// Scaling group", which every call of that service on one of them takes beside the resource's
/// own name.
const GROUP_PROPERTY: &str = "AutoScalingGroupName";

/// The AMI the launch template names, in Amazon EC2's own id form (`ami-` plus 17 hexadecimal
/// characters), and the Availability Zone the groups place instances in.
const IMAGE_ID: &str = "ami-00000000000000001";
const ZONE: &str = "us-east-1a";

/// The transition the hooks below act on, from the member's own documentation: "to create a
/// lifecycle hook for scale-out events, specify `autoscaling:EC2_INSTANCE_LAUNCHING`"
/// (`PutLifecycleHookType$LifecycleTransition`).
const LAUNCHING: &str = "autoscaling:EC2_INSTANCE_LAUNCHING";

/// The validation CloudFormation names for the check that holds a declaration's properties to
/// its type's contract, and the `EventType` its result is reported under ("Validation errors -
/// Failures from CloudFormation Early Validations"). Source:
/// `state::property_validation::PROPERTY_VALIDATION`.
const PROPERTY_VALIDATION: &str = "PROPERTY_VALIDATION";
const VALIDATION_ERROR: &str = "VALIDATION_ERROR";

/// How many characters the unique segment of a name CloudFormation generates carries, and the
/// alphabet it is drawn from. Source: `state::template`'s naming rules
/// (`GENERATED_NAME_DIGEST_CHARS`, upper-case alphanumerics).
const GENERATED_SUFFIX_CHARACTERS: usize = 12;


/// One launch template and one Auto Scaling group that launches from it, under `logical_id`.
///
/// The group launches nothing (`MinSize`/`MaxSize`/`DesiredCapacity` are zero), because what
/// every case here is about is the resources declared ON it.
fn group(logical_id: &str) -> (String, Value) {
    (
        logical_id.to_string(),
        json!({
            "Type": "AWS::AutoScaling::AutoScalingGroup",
            "Properties": {
                "MinSize": "0",
                "MaxSize": "0",
                "DesiredCapacity": "0",
                "AvailabilityZones": [ZONE],
                "LaunchTemplate": {
                    "LaunchTemplateId": {"Ref": LAUNCH_TEMPLATE},
                    "Version": {"Fn::GetAtt": [LAUNCH_TEMPLATE, "LatestVersionNumber"]},
                },
            },
        }),
    )
}

/// The launch template every group below launches from.
fn launch_template() -> (String, Value) {
    (
        LAUNCH_TEMPLATE.to_string(),
        json!({
            "Type": "AWS::EC2::LaunchTemplate",
            "Properties": {
                "LaunchTemplateData": {"ImageId": IMAGE_ID, "InstanceType": "t3.micro"},
            },
        }),
    )
}

/// One template out of the resources and the outputs a case declares.
fn template(resources: Vec<(String, Value)>, outputs: &[(&str, Value)]) -> String {
    let mut declared = serde_json::Map::new();
    for (logical_id, resource) in resources {
        declared.insert(logical_id, resource);
    }
    let mut published = serde_json::Map::new();
    for (key, value) in outputs {
        published.insert((*key).to_string(), json!({"Value": value.clone()}));
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(declared),
        "Outputs": Value::Object(published),
    })
    .to_string()
}

/// Deploy `stack` and assert it reached `CREATE_COMPLETE`, answering its settled
/// `DescribeStacks` body.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    body: &str,
) -> String {
    let (code, answered) = create_stack(router, stack, body, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack({stack}) must answer 200, got {code} {answered}"
    );
    let described = settled_stack(case, router, REGION, stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: expected {stack} to deploy, got {described} with reasons {:?}",
        stack_event_reasons(router, REGION, stack).await
    );
    described
}

/// One output of a settled stack, asserted PRESENT: an output reported with a key and no value
/// is one a client cannot use at all.
fn output(case: &str, described: &str, key: &str) -> String {
    output_value(described, key)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| panic!("case {case:?}: no value for the output {key:?} in {described}"))
}

// ---------------------------------------------------------------------------
// 1. What a change set STAGES for a change of the group a child lives on
// ---------------------------------------------------------------------------

/// The stack the staging cases plan over, and the values its first revision states.
const PLAN_STACK: &str = "asg-child-plan";
const PLANNED_HEARTBEAT: u64 = 300;
const PLANNED_RECURRENCE: &str = "0 1 * * *";
const PLANNED_ADJUSTMENT: i64 = 1;

/// One revision of [`PLAN_STACK`]: which group each child is declared on, and the one value of
/// each the rows restate.
#[derive(Clone, Copy, Debug)]
struct Shape {
    hook_group: &'static str,
    hook_heartbeat: u64,
    action_group: &'static str,
    action_recurrence: &'static str,
    policy_group: &'static str,
    policy_adjustment: i64,
}

/// The revision every row is deployed from, and the one each row restates ONE value of.
const PLANNED: Shape = Shape {
    hook_group: GROUP_A,
    hook_heartbeat: PLANNED_HEARTBEAT,
    action_group: GROUP_A,
    action_recurrence: PLANNED_RECURRENCE,
    policy_group: GROUP_A,
    policy_adjustment: PLANNED_ADJUSTMENT,
};

/// The template one revision of [`PLAN_STACK`] deploys: two groups, and one child of each type
/// on the group the shape names.
fn plan_template(shape: &Shape) -> String {
    template(
        vec![
            launch_template(),
            group(GROUP_A),
            group(GROUP_B),
            (
                HOOK.to_string(),
                json!({
                    "Type": LIFECYCLE_HOOK_TYPE,
                    "Properties": {
                        GROUP_PROPERTY: {"Ref": shape.hook_group},
                        "LifecycleHookName": "asg-child-plan-at-launch",
                        "LifecycleTransition": LAUNCHING,
                        "HeartbeatTimeout": shape.hook_heartbeat,
                    },
                }),
            ),
            (
                ACTION.to_string(),
                json!({
                    "Type": SCHEDULED_ACTION_TYPE,
                    "Properties": {
                        GROUP_PROPERTY: {"Ref": shape.action_group},
                        "Recurrence": shape.action_recurrence,
                        "MinSize": 0,
                        "MaxSize": 0,
                    },
                }),
            ),
            (
                POLICY.to_string(),
                json!({
                    "Type": SCALING_POLICY_TYPE,
                    "Properties": {
                        GROUP_PROPERTY: {"Ref": shape.policy_group},
                        "AdjustmentType": "ChangeInCapacity",
                        "ScalingAdjustment": shape.policy_adjustment,
                    },
                }),
            ),
        ],
        &[("GroupA", json!({"Ref": GROUP_A}))],
    )
}

/// One row of the staging table: the revision the change set is for, and what the plan must say
/// about the one resource that revision changes.
struct PlanRow {
    case: &'static str,
    change_set: &'static str,
    revised: Shape,
    logical_resource_id: &'static str,
    replacement: &'static str,
    /// The `(Target.Name, Target.RequiresRecreation)` pairs its `Details` must carry.
    details: &'static [(&'static str, &'static str)],
}

fn plan_rows() -> Vec<PlanRow> {
    vec![
        PlanRow {
            case: "a lifecycle hook moved to the other group",
            change_set: "hook-moved",
            revised: Shape {
                hook_group: GROUP_B,
                ..PLANNED
            },
            logical_resource_id: HOOK,
            replacement: replacement::TRUE,
            details: &[(GROUP_PROPERTY, requires_recreation::ALWAYS)],
        },
        PlanRow {
            case: "a scheduled action moved to the other group",
            change_set: "action-moved",
            revised: Shape {
                action_group: GROUP_B,
                ..PLANNED
            },
            logical_resource_id: ACTION,
            replacement: replacement::TRUE,
            details: &[(GROUP_PROPERTY, requires_recreation::ALWAYS)],
        },
        PlanRow {
            case: "a scaling policy moved to the other group",
            change_set: "policy-moved",
            revised: Shape {
                policy_group: GROUP_B,
                ..PLANNED
            },
            logical_resource_id: POLICY,
            replacement: replacement::TRUE,
            details: &[(GROUP_PROPERTY, requires_recreation::ALWAYS)],
        },
        // The other side of the rule: a property the owning service's own upsert WRITES
        // recreates nothing, so the plan promises an in-place modify.
        PlanRow {
            case: "a hook's heartbeat, which the put writes",
            change_set: "hook-heartbeat",
            revised: Shape {
                hook_heartbeat: 600,
                ..PLANNED
            },
            logical_resource_id: HOOK,
            replacement: replacement::FALSE,
            details: &[("HeartbeatTimeout", requires_recreation::NEVER)],
        },
        PlanRow {
            case: "an action's recurrence, which the put writes",
            change_set: "action-recurrence",
            revised: Shape {
                action_recurrence: "30 2 * * *",
                ..PLANNED
            },
            logical_resource_id: ACTION,
            replacement: replacement::FALSE,
            details: &[("Recurrence", requires_recreation::NEVER)],
        },
        PlanRow {
            case: "a policy's adjustment, which the put writes",
            change_set: "policy-adjustment",
            revised: Shape {
                policy_adjustment: 2,
                ..PLANNED
            },
            logical_resource_id: POLICY,
            replacement: replacement::FALSE,
            details: &[("ScalingAdjustment", requires_recreation::NEVER)],
        },
    ]
}

/// One `ResourceChange` a `DescribeChangeSet` response carries, as the plan reports it.
#[derive(Debug, PartialEq, Eq)]
struct PlannedChange {
    logical_resource_id: String,
    action: String,
    replacement: String,
    details: Vec<(String, String)>,
}

/// Every `ResourceChange` the response carries, in response order.
fn planned_changes(xml: &str) -> Vec<PlannedChange> {
    xml_blocks(xml, "ResourceChange")
        .iter()
        .map(|change| PlannedChange {
            logical_resource_id: xml_text(change, "LogicalResourceId").unwrap_or_default(),
            action: xml_text(change, "Action").unwrap_or_default(),
            replacement: xml_text(change, "Replacement").unwrap_or_default(),
            details: xml_blocks(change, "Details")
                .first()
                .map(|details| {
                    xml_blocks(details, "member")
                        .iter()
                        .map(|entry| {
                            (
                                xml_text(entry, "Name").unwrap_or_default(),
                                xml_text(entry, "RequiresRecreation").unwrap_or_default(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect()
}

#[tokio::test]
async fn a_change_that_moves_a_child_to_another_group_is_staged_as_a_replacement() {
    let (router, engine) = router_with_engine();
    deployed(&router, "the first revision", PLAN_STACK, &plan_template(&PLANNED)).await;

    for row in plan_rows() {
        let case = row.case;
        let (code, body) = call(
            &router,
            "CreateChangeSet",
            &[
                member("StackName", PLAN_STACK),
                member("ChangeSetName", row.change_set),
                member("TemplateBody", &plan_template(&row.revised)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateChangeSet must answer 200, got {code} {body}"
        );
        settle_the_store(&router, &engine).await;

        let (code, body) = call(
            &router,
            "DescribeChangeSet",
            &[
                member("ChangeSetName", row.change_set),
                member("StackName", PLAN_STACK),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeChangeSet must answer 200, got {code} {body}"
        );

        let planned = planned_changes(&body);
        let expected = PlannedChange {
            logical_resource_id: row.logical_resource_id.to_string(),
            action: change_action::MODIFY.to_string(),
            replacement: row.replacement.to_string(),
            details: row
                .details
                .iter()
                .map(|(name, recreation)| ((*name).to_string(), (*recreation).to_string()))
                .collect(),
        };
        assert_eq!(
            planned.len(),
            1,
            "case {case:?}: expected the one edit to stage one change, got {planned:?}"
        );
        assert_eq!(
            planned[0], expected,
            "case {case:?}: expected the plan to report {expected:?}, got {:?}",
            planned[0]
        );
    }
}

// ---------------------------------------------------------------------------
// 2. What the pre-deployment validation does with a member the hook does not have
// ---------------------------------------------------------------------------

/// One row of the validation table: the hook's property document, and the member the stage must
/// refuse it for — `None` for a declaration every member of which the type HAS.
struct ValidationRow {
    case: &'static str,
    stack: &'static str,
    hook: fn() -> Value,
    unsupported: Option<&'static str>,
}

fn validation_rows() -> Vec<ValidationRow> {
    vec![
        ValidationRow {
            case: "a hook setting the timeout Amazon EC2 Auto Scaling derives for it",
            stack: "asg-hook-global-timeout",
            hook: || {
                json!({
                    GROUP_PROPERTY: {"Ref": GROUP_A},
                    "LifecycleTransition": LAUNCHING,
                    "GlobalTimeout": 172_800,
                })
            },
            unsupported: Some("GlobalTimeout"),
        },
        ValidationRow {
            case: "a hook misspelling the heartbeat it does have",
            stack: "asg-hook-misspelled-member",
            hook: || {
                json!({
                    GROUP_PROPERTY: {"Ref": GROUP_A},
                    "LifecycleTransition": LAUNCHING,
                    "HeartbeatTimeOut": 300,
                })
            },
            unsupported: Some("HeartbeatTimeOut"),
        },
        ValidationRow {
            // Every member of the type the hook can be written with here: the two that name a
            // NOTIFICATION TARGET are left out, since a target and the role to publish under it
            // have to really exist for that service to take the hook.
            case: "a hook carrying only members its type publishes",
            stack: "asg-hook-supported-members",
            hook: || {
                json!({
                    GROUP_PROPERTY: {"Ref": GROUP_A},
                    "LifecycleHookName": "asg-hook-supported-members-at-launch",
                    "LifecycleTransition": LAUNCHING,
                    "HeartbeatTimeout": 300,
                    "DefaultResult": "CONTINUE",
                    "NotificationMetadata": "declared at create",
                })
            },
            unsupported: None,
        },
    ]
}

/// Every `(LogicalResourceId, ResourceType, EventType, ValidationName, ValidationStatus,
/// ValidationFailureMode, ValidationStatusReason, ValidationPath)` the operation recorded a
/// validation result for.
async fn validation_results(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
) -> Vec<Vec<String>> {
    let (code, events) = call(router, "DescribeEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the operation's events must be readable, got {code} {events}"
    );
    xml_blocks(&events, "member")
        .iter()
        .filter(|event| xml_text(event, "ValidationName").is_some())
        .map(|event| {
            [
                "LogicalResourceId",
                "ResourceType",
                "EventType",
                "ValidationName",
                "ValidationStatus",
                "ValidationFailureMode",
                "ValidationStatusReason",
                "ValidationPath",
            ]
            .iter()
            .map(|field| xml_text(event, field).unwrap_or_default())
            .collect()
        })
        .collect()
}

#[tokio::test]
async fn a_hook_member_the_type_does_not_publish_is_refused_before_anything_is_deployed() {
    for row in validation_rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();
        let body = template(
            vec![
                launch_template(),
                group(GROUP_A),
                (
                    HOOK.to_string(),
                    json!({"Type": LIFECYCLE_HOOK_TYPE, "Properties": (row.hook)()}),
                ),
            ],
            &[
                ("GroupA", json!({"Ref": GROUP_A})),
                ("HookName", json!({"Ref": HOOK})),
            ],
        );

        let (code, created) = create_stack(&router, row.stack, &body, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200 — the request is valid and the stack \
             exists — got {code} {created}"
        );
        let described = settled_stack(case, &router, REGION, row.stack).await;
        let expected_status = match row.unsupported {
            Some(_) => status::ROLLBACK_COMPLETE,
            None => status::CREATE_COMPLETE,
        };
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(expected_status),
            "case {case:?}: expected {expected_status}, got {described} with reasons {:?}",
            stack_event_reasons(&router, REGION, row.stack).await
        );

        // The detail of the failure: an event about the resource NOTHING was done to, naming the
        // validation, its status, how its failure was handled, the member the type does not have
        // and the path that member was carried at.
        let expected_results: Vec<Vec<String>> = row
            .unsupported
            .map(|property| {
                vec![vec![
                    HOOK.to_string(),
                    LIFECYCLE_HOOK_TYPE.to_string(),
                    VALIDATION_ERROR.to_string(),
                    PROPERTY_VALIDATION.to_string(),
                    "FAILED".to_string(),
                    "FAIL".to_string(),
                    format!("Unsupported property [{property}]"),
                    format!("/Resources/{HOOK}/Properties/{property}"),
                ]]
            })
            .unwrap_or_default();
        let results = validation_results(case, &router, row.stack).await;
        assert_eq!(
            results, expected_results,
            "case {case:?}: expected the validation results {expected_results:?}, got {results:?}"
        );

        // ...and what the owning service holds: nothing at all for a refused declaration — the
        // group the hook hangs off was never created either — and the declared hook for the one
        // every member of which the type publishes.
        if row.unsupported.is_none() {
            let group_name = output(case, &described, "GroupA");
            let hook_name = output(case, &described, "HookName");
            assert_eq!(
                reported_hooks(case, &router, &group_name).await,
                vec![hook_name],
                "case {case:?}: expected the group to carry the declared hook"
            );
        }
    }
}

/// Every lifecycle hook Amazon EC2 Auto Scaling reports for `group` right now, by name.
async fn reported_hooks(case: &str, router: &MultiServiceRouter, group: &str) -> Vec<String> {
    let (code, body) = autoscaling(
        router,
        "DescribeLifecycleHooks",
        &[(GROUP_PROPERTY, group)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeLifecycleHooks({group}) must answer 200, got {code} {body}"
    );
    let mut reported: Vec<String> = xml_blocks(&body, "member")
        .iter()
        .map(|entry| xml_text(entry, "LifecycleHookName").unwrap_or_default())
        .collect();
    reported.sort();
    reported
}

// ---------------------------------------------------------------------------
// 3. The NAME a scaling policy is created under, and the ARN an edit leaves standing
// ---------------------------------------------------------------------------

/// One row of the policy table: the `PolicyName` its template states — `None` for a declaration
/// that leaves the name to CloudFormation.
struct PolicyRow {
    case: &'static str,
    stack: &'static str,
    declared_name: Option<&'static str>,
}

fn policy_rows() -> Vec<PolicyRow> {
    vec![
        PolicyRow {
            case: "a policy the template names itself",
            stack: "asg-policy-named",
            declared_name: Some("asg-policy-named-scale-out"),
        },
        PolicyRow {
            case: "a policy whose name the template leaves to CloudFormation",
            stack: "asg-policy-unnamed",
            declared_name: None,
        },
    ]
}

/// The template one policy row deploys, with the policy's adjustment as its one varying value.
fn policy_template(row: &PolicyRow, adjustment: i64) -> String {
    let mut properties = serde_json::Map::new();
    properties.insert(GROUP_PROPERTY.to_string(), json!({"Ref": GROUP_A}));
    properties.insert("AdjustmentType".to_string(), json!("ChangeInCapacity"));
    properties.insert("ScalingAdjustment".to_string(), json!(adjustment));
    if let Some(name) = row.declared_name {
        properties.insert("PolicyName".to_string(), json!(name));
    }
    template(
        vec![
            launch_template(),
            group(GROUP_A),
            (
                POLICY.to_string(),
                json!({"Type": SCALING_POLICY_TYPE, "Properties": Value::Object(properties)}),
            ),
        ],
        &[
            ("GroupA", json!({"Ref": GROUP_A})),
            ("PolicyArn", json!({"Ref": POLICY})),
            ("PolicyName", json!({"Fn::GetAtt": [POLICY, "PolicyName"]})),
        ],
    )
}

#[tokio::test]
async fn a_scaling_policy_keeps_its_declared_name_and_its_minted_arn_through_an_edit() {
    for row in policy_rows() {
        let case = row.case;
        let (router, engine) = router_with_engine();
        let described = deployed(&router, case, row.stack, &policy_template(&row, 1)).await;
        let group_name = output(case, &described, "GroupA");
        let arn = output(case, &described, "PolicyArn");
        let name = output(case, &described, "PolicyName");

        // The name the policy carries: the one the template stated, or CloudFormation's own
        // generated `<stack>-<logical id>-<unique id>` where it stated none.
        match row.declared_name {
            Some(declared) => assert_eq!(
                name, declared,
                "case {case:?}: expected the policy to keep the declared name, got {name:?}"
            ),
            None => assert_generated(case, &name, row.stack, POLICY),
        }
        // ...which is the name the owning service really holds it under, and the name the ARN
        // that service minted carries.
        assert_eq!(
            reported_policies(case, &router, &group_name).await,
            vec![(name.clone(), "1".to_string())],
            "case {case:?}: expected the group to carry the declared policy"
        );
        assert!(
            arn.ends_with(&format!(
                ":{GROUP_PROPERTY_PATH}/{group_name}:policyName/{name}"
            )),
            "case {case:?}: expected the policy's identity to name the group and the policy, \
             got {arn:?}"
        );
        assert_eq!(
            physical_id(case, &router, row.stack, POLICY).await,
            arn,
            "case {case:?}: expected the stack to report the policy's ARN as its physical id"
        );

        // An edit of a property `PutScalingPolicy` writes is applied IN PLACE: the policy keeps
        // the name it was created under and the ARN that service minted for it, so everything
        // holding that ARN goes on resolving to this policy.
        let change_set = "adjustment";
        let (code, body) = call(
            &router,
            "CreateChangeSet",
            &[
                member("StackName", row.stack),
                member("ChangeSetName", change_set),
                member("TemplateBody", &policy_template(&row, 3)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateChangeSet must answer 200, got {code} {body}"
        );
        settle_the_store(&router, &engine).await;
        let (code, body) = call(
            &router,
            "ExecuteChangeSet",
            &[
                member("StackName", row.stack),
                member("ChangeSetName", change_set),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: ExecuteChangeSet must answer 200, got {code} {body}"
        );
        let settled = settled_stack(case, &router, REGION, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(status::UPDATE_COMPLETE),
            "case {case:?}: expected the edit to deploy, got {settled} with reasons {:?}",
            stack_event_reasons(&router, REGION, row.stack).await
        );
        assert_eq!(
            (
                output(case, &settled, "PolicyArn"),
                output(case, &settled, "PolicyName"),
            ),
            (arn.clone(), name.clone()),
            "case {case:?}: expected the in-place edit to leave the policy's identity standing"
        );
        assert_eq!(
            reported_policies(case, &router, &group_name).await,
            vec![(name.clone(), "3".to_string())],
            "case {case:?}: expected the one policy, carrying what the edit declared"
        );
    }
}

/// The resource path an Auto Scaling policy's ARN names its group in, from that service's own
/// ARN form (`scalingPolicy:<id>:autoScalingGroupName/<group>:policyName/<policy>`).
const GROUP_PROPERTY_PATH: &str = "autoScalingGroupName";

/// Every scaling policy Amazon EC2 Auto Scaling reports for `group` right now, as
/// `(name, adjustment)`, sorted by name.
async fn reported_policies(
    case: &str,
    router: &MultiServiceRouter,
    group: &str,
) -> Vec<(String, String)> {
    let (code, body) = autoscaling(router, "DescribePolicies", &[(GROUP_PROPERTY, group)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribePolicies({group}) must answer 200, got {code} {body}"
    );
    let mut reported: Vec<(String, String)> = list_members(&body, "ScalingPolicies")
        .iter()
        .map(|entry| {
            (
                xml_text(entry, "PolicyName").unwrap_or_default(),
                xml_text(entry, "ScalingAdjustment").unwrap_or_default(),
            )
        })
        .collect();
    reported.sort();
    reported
}

/// The `PhysicalResourceId` the stack reports for one of its logical resources.
async fn physical_id(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
) -> String {
    let (code, body) = call(
        router,
        "DescribeStackResources",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResources({logical_id}) must answer 200, got {code} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_else(|| {
        panic!("case {case:?}: {logical_id} must report a PhysicalResourceId, got {body}")
    })
}

/// Assert `name` is the name CloudFormation GENERATES for a resource the template does not name:
/// the stack name, the logical id and a unique segment of [`GENERATED_SUFFIX_CHARACTERS`]
/// upper-case alphanumerics.
fn assert_generated(case: &str, name: &str, stack: &str, logical_id: &str) {
    let prefix = format!("{stack}-{logical_id}-");
    let suffix = name.strip_prefix(&prefix).unwrap_or_else(|| {
        panic!("case {case:?}: expected a generated name starting {prefix:?}, got {name:?}")
    });
    assert_unique_segment(case, suffix, name);
}

/// Assert `segment` is a unique segment of a generated name: exactly
/// [`GENERATED_SUFFIX_CHARACTERS`] upper-case letters and digits.
fn assert_unique_segment(case: &str, segment: &str, name: &str) {
    assert_eq!(
        segment.chars().count(),
        GENERATED_SUFFIX_CHARACTERS,
        "case {case:?}: expected a {GENERATED_SUFFIX_CHARACTERS}-character unique segment in \
         {name:?}, got {segment:?}"
    );
    assert!(
        segment
            .chars()
            .all(|character| character.is_ascii_uppercase() || character.is_ascii_digit()),
        "case {case:?}: expected the unique segment of {name:?} to be upper-case alphanumerics, \
         got {segment:?}"
    );
}

// ---------------------------------------------------------------------------
// 4. The NAME a scheduled action is held under, which the template cannot state
// ---------------------------------------------------------------------------

/// One row of the minted-name table: the stack the action is declared in, whether its
/// declaration asks for a name of its own, and the minted name it must carry, up to the unique
/// segment.
///
/// The stack name and the logical id share 11 characters between them in such a name (source:
/// `state::template`'s naming rules, `minted_name_budget`, read off the name such an action is
/// recorded under); each row states the stem that leaves LITERALLY, so a wrong split fails the
/// table rather than being recomputed into it.
struct ActionRow {
    case: &'static str,
    stack: &'static str,
    logical_id: &'static str,
    /// The `ScheduledActionName` the declaration states, which reaches nothing.
    requested: Option<&'static str>,
    /// The minted name without its unique segment, stated LITERALLY: the stack name and the
    /// logical id fitted to the characters they share.
    minted_prefix: &'static str,
}

/// The two stacks the rows below are declared in: one whose name is longer than a minted name
/// carries of it, and one that is shorter — the two sides of the shortening.
const LONG_ACTION_STACK: &str = "asg-scheduled-action-minted-names";
const SHORT_ACTION_STACK: &str = "asg4";

/// The logical ids the two actions of each stack are declared under, and the recurrence each
/// states: two actions of ONE group cannot share a start time, so each has its own.
const REQUESTING_ACTION: &str = "Action";
const SILENT_ACTION: &str = "Sched";
const REQUESTING_RECURRENCE: &str = "0 1 * * *";
const SILENT_RECURRENCE: &str = "30 2 * * *";

fn action_rows() -> Vec<ActionRow> {
    vec![
        // A long-named stack is past the budget, so both segments are cut to their share of it:
        // six characters of the stack name, five of the logical id.
        ActionRow {
            case: "an action asking for a name of its own, in a long-named stack",
            stack: LONG_ACTION_STACK,
            logical_id: REQUESTING_ACTION,
            requested: Some("asg-scheduled-action-nightly"),
            minted_prefix: "asg-sc-Actio-",
        },
        // ...and a logical id already inside its share is carried whole.
        ActionRow {
            case: "an action asking for none, in a long-named stack",
            stack: LONG_ACTION_STACK,
            logical_id: SILENT_ACTION,
            requested: None,
            minted_prefix: "asg-sc-Sched-",
        },
        // A short-named stack needs no fitting at all: the two are inside the budget together,
        // so the minted name carries both in full.
        ActionRow {
            case: "an action asking for a name of its own, in a short-named stack",
            stack: SHORT_ACTION_STACK,
            logical_id: REQUESTING_ACTION,
            requested: Some("asg4-nightly"),
            minted_prefix: "asg4-Action-",
        },
        ActionRow {
            case: "an action asking for none, in a short-named stack",
            stack: SHORT_ACTION_STACK,
            logical_id: SILENT_ACTION,
            requested: None,
            minted_prefix: "asg4-Sched-",
        },
    ]
}

/// The template one of those stacks deploys: the group, and the two actions on it.
fn action_template(stack: &str) -> String {
    let declared = |logical_id: &str| {
        let recurrence = match logical_id == REQUESTING_ACTION {
            true => REQUESTING_RECURRENCE,
            false => SILENT_RECURRENCE,
        };
        let mut properties = serde_json::Map::new();
        properties.insert(GROUP_PROPERTY.to_string(), json!({"Ref": GROUP_A}));
        properties.insert("Recurrence".to_string(), json!(recurrence));
        properties.insert("MinSize".to_string(), json!(0));
        properties.insert("MaxSize".to_string(), json!(0));
        if let Some(requested) = action_rows()
            .iter()
            .find(|row| row.stack == stack && row.logical_id == logical_id)
            .and_then(|row| row.requested)
        {
            properties.insert("ScheduledActionName".to_string(), json!(requested));
        }
        (
            logical_id.to_string(),
            json!({
                "Type": SCHEDULED_ACTION_TYPE,
                "Properties": Value::Object(properties),
            }),
        )
    };
    template(
        vec![
            launch_template(),
            group(GROUP_A),
            declared(REQUESTING_ACTION),
            declared(SILENT_ACTION),
        ],
        &[
            ("GroupA", json!({"Ref": GROUP_A})),
            (REQUESTING_ACTION, json!({"Ref": REQUESTING_ACTION})),
            (
                SILENT_ACTION,
                json!({"Fn::GetAtt": [SILENT_ACTION, "ScheduledActionName"]}),
            ),
        ],
    )
}

#[tokio::test]
async fn a_scheduled_action_is_held_under_a_minted_name_whatever_the_template_asks_for() {
    for stack in [LONG_ACTION_STACK, SHORT_ACTION_STACK] {
        let router = router();
        let described = deployed(&router, stack, stack, &action_template(stack)).await;
        let group_name = output(stack, &described, "GroupA");
        let mut minted: Vec<String> = Vec::new();

        for row in action_rows().iter().filter(|row| row.stack == stack) {
            let case = row.case;
            let name = output(case, &described, row.logical_id);
            // The name CloudFormation minted: the stack name and the logical id fitted to the
            // budget the two share, and a unique segment — never the name the declaration
            // asked for. The row states that fitted stem literally.
            let prefix = row.minted_prefix;
            let suffix = name.strip_prefix(prefix).unwrap_or_else(|| {
                panic!("case {case:?}: expected a minted name starting {prefix:?}, got {name:?}")
            });
            assert_unique_segment(case, suffix, &name);
            if let Some(requested) = row.requested {
                assert_ne!(
                    name, requested,
                    "case {case:?}: expected the requested name to reach nothing, got {name:?}"
                );
            }
            minted.push(name);
        }

        // ...and the minted names are what the owning service really holds the actions under.
        minted.sort();
        assert_eq!(
            reported_actions(stack, &router, &group_name).await,
            minted,
            "case {stack:?}: expected the group to carry both actions under their minted names"
        );
    }
}

/// Every scheduled action Amazon EC2 Auto Scaling reports for `group` right now, by name.
async fn reported_actions(case: &str, router: &MultiServiceRouter, group: &str) -> Vec<String> {
    let (code, body) = autoscaling(
        router,
        "DescribeScheduledActions",
        &[(GROUP_PROPERTY, group)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeScheduledActions({group}) must answer 200, got {code} {body}"
    );
    let mut reported: Vec<String> = xml_blocks(&body, "member")
        .iter()
        .map(|entry| xml_text(entry, "ScheduledActionName").unwrap_or_default())
        .collect();
    reported.sort();
    reported
}
