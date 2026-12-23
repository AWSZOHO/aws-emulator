// SPDX-License-Identifier: CC0-1.0

//! `AWS::ApplicationAutoScaling::ScalableTarget` and `AWS::ApplicationAutoScaling::ScalingPolicy`:
//! the scalable target a stack declares and the policy that steers it, registered in
//! Application Auto Scaling itself.
//!
//! This is the per-type half of provisioning for two resource types, the half
//! [`super::super::provisioner`] holds for every other type this emulator creates; it lives
//! in its own module beside [`super::lambda_function`] for the reason that module records —
//! that file is far past the length a change to this repository may touch — and is reached
//! through the same seam ([`super::Owner`]).
//!
//! ## Why they are really registered
//!
//! A stack that declares autoscaling for a table has to leave autoscaling BEHIND it: the
//! whole point of the declaration is that `DescribeScalableTargets` and
//! `DescribeScalingPolicies` report the target and the policy afterwards, and that the policy
//! moves the resource's capacity. So each type's create is the owning service's own call —
//! `RegisterScalableTarget` for the target, `PutScalingPolicy` for the policy — and a
//! declaration that service REFUSES (a capacity window whose minimum is above its maximum, a
//! resource that does not exist) fails the resource, and with it the stack, rather than being
//! reported as deployed.
//!
//! ## The properties
//!
//! `AWS::ApplicationAutoScaling::ScalableTarget`'s properties are `RegisterScalableTarget`'s
//! own members under the same names, with two exceptions:
//!
//! * `ScheduledActions` is a LIST of the scheduled actions on the target, which that service
//!   takes one `PutScheduledAction` call per — each entry's members being that call's own,
//!   under the same names;
//! * `SuspendedState` is that call's own member and travels as written.
//!
//! `Tags` is the one property whose value does NOT travel with every call: the target IS
//! taggable — `RegisterScalableTarget$Tags` "assigns one or more tags to the scalable target",
//! and `ListTagsForResource` reports them off the `ScalableTargetARN` the register answered — so
//! a declaration's own tags and the ones CloudFormation propagates to the resource travel with
//! the CREATE's register. They travel with no LATER call of it: "use this parameter to tag the
//! scalable target when it is created. To tag an existing scalable target, use the TagResource
//! operation." So the set a target that already exists is to carry is reconciled through that
//! service's own `TagResource` and `UntagResource` instead ([`retag`]), which is what a
//! deployment that restates a tag differently — the resource's own or the stack's — asks of it.
//!
//! A scaling POLICY is not taggable at all: that service's tagging calls address a scalable
//! target, so there is no call that could carry a tag to a policy and CloudFormation propagates
//! none to one.
//!
//! `AWS::ApplicationAutoScaling::ScalingPolicy`'s properties are `PutScalingPolicy`'s own
//! members under the same names, plus `ScalingTargetId`: "the CloudFormation-generated ID of
//! an Application Auto Scaling scalable target", which is the physical id of the
//! `ScalableTarget` resource the policy is attached to and carries the target's whole identity
//! ([`split_scaling_target_id`]) — so a declaration states either that id or the three
//! identity members, and both reach the same call.
//!
//! ## The identity of each
//!
//! A scalable target's physical id is the `<ResourceId>|<ScalableDimension>|<ServiceNamespace>`
//! composite the target is identified by, which no naming rule could compute from the
//! declaration's name (the type declares none), and a scaling policy's is the `PolicyARN` its
//! own put answers. Both are adopted from the create
//! ([`super::super::template::identity_is_service_assigned`] names the two types), so a
//! policy whose `ScalingTargetId` is a `Ref` of the target resource is re-pointed at that
//! composite before its own create is made.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::{applicable_tags, call_json_rpc, Created, Refusal, AWS_JSON_1_1};
use crate::state::provisioner::{reported_tag_map, tag_delta, tags_as_map, tags_of};
use crate::state::StoredResource;

/// The resource types this module provisions. Visible to the rest of this service's state
/// because more than one module answers about them: the identity of each is the one its
/// create answers ([`crate::state::template::identity_is_service_assigned`]).
pub(in crate::state) const APPLICATION_AUTO_SCALING_SCALABLE_TARGET: &str =
    "AWS::ApplicationAutoScaling::ScalableTarget";
/// See [`APPLICATION_AUTO_SCALING_SCALABLE_TARGET`].
pub(in crate::state) const APPLICATION_AUTO_SCALING_SCALING_POLICY: &str =
    "AWS::ApplicationAutoScaling::ScalingPolicy";

/// Application Auto Scaling's signing name, which is what routes the in-process call to its
/// own handlers, and the service shape an awsJson `X-Amz-Target` names an operation under
/// (that model's `sigv4Name: application-autoscaling` and service shape
/// `AnyScaleFrontendService`, `smithy_query(query="service_info")`). It speaks `awsJson1_1`.
const APPLICATION_AUTO_SCALING_SIGNING_NAME: &str = "application-autoscaling";
/// See [`APPLICATION_AUTO_SCALING_SIGNING_NAME`].
const APPLICATION_AUTO_SCALING_TARGET_PREFIX: &str = "AnyScaleFrontendService";

/// The error code Application Auto Scaling answers for a target, a policy or a scheduled
/// action it does not hold (`ObjectNotFoundException`, the modelled 404 of its deletes),
/// which is what says a delete has nothing left to remove.
const OBJECT_NOT_FOUND: &str = "ObjectNotFoundException";

/// The code a refusal of this module's own carries for a declaration it cannot act on: the
/// same one the catalogue's arms use for a property this emulator does not apply.
const NOT_IMPLEMENTED: &str = "NotImplemented";

/// The code a refusal carries for a declaration that states none of a required property.
const MISSING_PROPERTY: &str = "InvalidRequest";

/// The separator the composite identity of a scalable target is written with: "the
/// CloudFormation-generated ID of an Application Auto Scaling scalable target" is the
/// resource id, the scalable dimension and the service namespace joined by it.
const IDENTITY_SEPARATOR: char = '|';

/// Which of the two types one resource is.
///
/// Visible to the whole of this service's state module, because it travels with
/// [`super::Owner`]: the algorithm resolves a type's owner once and passes it back here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::state) enum Kind {
    /// `AWS::ApplicationAutoScaling::ScalableTarget`.
    ScalableTarget,
    /// `AWS::ApplicationAutoScaling::ScalingPolicy`.
    ScalingPolicy,
}

/// The kind `resource_type` names, or `None` for a type this module does not own.
pub(super) fn kind_of(resource_type: &str) -> Option<Kind> {
    match resource_type {
        APPLICATION_AUTO_SCALING_SCALABLE_TARGET => Some(Kind::ScalableTarget),
        APPLICATION_AUTO_SCALING_SCALING_POLICY => Some(Kind::ScalingPolicy),
        _ => None,
    }
}

/// The three members that identify a scalable target, which both types declare and every
/// call of the owning service takes.
const IDENTITY_MEMBERS: [&str; 3] = ["ResourceId", "ScalableDimension", "ServiceNamespace"];

/// The members of `RegisterScalableTarget` an `AWS::ApplicationAutoScaling::ScalableTarget`
/// declares under the same names.
///
/// Source: `RegisterScalableTarget`'s member list
/// (`smithy_query(query="operation",operation="RegisterScalableTarget")`), intersected with
/// the properties the type publishes. `Tags` is NOT one of them: that member is create-time
/// only, so it travels with the register this module makes for a target it is CREATING
/// ([`create_target`]) and with no later one, the set of a target that already exists being
/// reconciled through that service's tagging calls ([`retag`]).
const TARGET_MEMBERS: &[&str] = &[
    "MaxCapacity",
    "MinCapacity",
    "ResourceId",
    "RoleARN",
    "ScalableDimension",
    "ServiceNamespace",
    "SuspendedState",
];

/// Every property `AWS::ApplicationAutoScaling::ScalableTarget` publishes. A declared
/// property this list does not carry belongs to no such resource and is refused rather than
/// dropped.
const TARGET_PROPERTIES: &[&str] = &[
    "MaxCapacity",
    "MinCapacity",
    "ResourceId",
    "RoleARN",
    "ScalableDimension",
    "ScheduledActions",
    "ServiceNamespace",
    "SuspendedState",
    TAGS,
];

/// The property carrying the tags the target is to hold, which is `RegisterScalableTarget`'s
/// own `Tags` member — the one property of this type that reaches the owning service through
/// more than one call ([`retag`]).
const TAGS: &str = "Tags";

/// The property carrying the scheduled actions on a target, one `PutScheduledAction` each.
const SCHEDULED_ACTIONS: &str = "ScheduledActions";

/// The members of `PutScheduledAction` one `ScheduledActions` entry states under the same
/// names, beside the target identity the call is addressed by.
///
/// Source: `PutScheduledAction`'s member list, intersected with the properties the type's
/// `ScheduledAction` holds.
const SCHEDULED_ACTION_MEMBERS: &[&str] = &[
    "EndTime",
    "ScalableTargetAction",
    "Schedule",
    "ScheduledActionName",
    "StartTime",
    "Timezone",
];

/// The members of `PutScalingPolicy` an `AWS::ApplicationAutoScaling::ScalingPolicy`
/// declares under the same names.
const POLICY_MEMBERS: &[&str] = &[
    "PolicyName",
    "PolicyType",
    "PredictiveScalingPolicyConfiguration",
    "ResourceId",
    "ScalableDimension",
    "ServiceNamespace",
    "StepScalingPolicyConfiguration",
    "TargetTrackingScalingPolicyConfiguration",
];

/// Every property `AWS::ApplicationAutoScaling::ScalingPolicy` publishes: the call's own
/// members above, plus the id of the scalable target the policy is attached to.
const POLICY_PROPERTIES: &[&str] = &[
    "PolicyName",
    "PolicyType",
    "PredictiveScalingPolicyConfiguration",
    "ResourceId",
    "ScalableDimension",
    "ScalingTargetId",
    "ServiceNamespace",
    "StepScalingPolicyConfiguration",
    "TargetTrackingScalingPolicyConfiguration",
];

/// The property naming the scalable target a policy is attached to.
const SCALING_TARGET_ID: &str = "ScalingTargetId";

/// The member `PutScalingPolicy` answers the policy's ARN under, which is this resource's
/// physical id and the `Arn` attribute the type publishes.
const POLICY_ARN_MEMBER: &str = "PolicyARN";

/// The attribute `AWS::ApplicationAutoScaling::ScalingPolicy` publishes through `Fn::GetAtt`
/// ("Arn: returns the ARN of a scaling policy").
const ARN_ATTRIBUTE: &str = "Arn";

/// The resource id, scalable dimension and service namespace a `ScalingTargetId` carries.
///
/// A scalable target "is uniquely identified by the combination of resource ID, scalable
/// dimension, and namespace", and the composite the id is written as states them in that
/// order. `None` for a value that is no such composite, which names no target.
fn split_scaling_target_id(scaling_target_id: &str) -> Option<[&str; 3]> {
    let mut fields = scaling_target_id.split(IDENTITY_SEPARATOR);
    let (Some(resource_id), Some(scalable_dimension), Some(service_namespace), None) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) else {
        return None;
    };
    (!resource_id.is_empty() && !scalable_dimension.is_empty() && !service_namespace.is_empty())
        .then_some([resource_id, scalable_dimension, service_namespace])
}

/// The composite id a scalable target is identified by, built from the identity its
/// declaration states.
fn scaling_target_id(identity: &Map<String, Value>) -> String {
    IDENTITY_MEMBERS
        .iter()
        .map(|member| {
            identity
                .get(*member)
                .and_then(Value::as_str)
                .unwrap_or_default()
        })
        .collect::<Vec<&str>>()
        .join(&IDENTITY_SEPARATOR.to_string())
}

/// Create the resource one of these types declares, in Application Auto Scaling itself — so
/// a client that deployed the stack reads the target back with `DescribeScalableTargets` and
/// the policy with `DescribeScalingPolicies`, and the policy really steers the resource.
///
/// A TARGET carries the tags its declaration asks for and the ones CloudFormation propagates
/// to the resource, through the register's own `Tags` member. A POLICY is not taggable, so
/// CloudFormation propagates no tag to one: there is no call that could carry one.
pub(super) async fn create(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    match kind {
        Kind::ScalableTarget => create_target(ctx, region, resource, propagated).await,
        Kind::ScalingPolicy => put_policy(ctx, region, &resource.properties, resource).await,
    }
}

/// Register the target an `AWS::ApplicationAutoScaling::ScalableTarget` declares, and put
/// every scheduled action its declaration carries.
async fn create_target(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let tags = target_tags(&resource.properties, propagated);
    register_target(ctx, region, &resource.properties, resource, &tags).await?;
    for action in declared_scheduled_actions(&resource.properties) {
        put_scheduled_action(ctx, region, &resource.properties, resource, &action).await?;
    }
    Ok(Created {
        // The identity in force is the composite the target is identified by, which no
        // naming rule computes from the declaration.
        physical_resource_id: Some(scaling_target_id(&target_identity(
            &resource.properties,
            resource,
        )?)),
        attributes: BTreeMap::new(),
    })
}

/// Register the target one declaration states.
///
/// `tags` is the set the target is to be CREATED with, which travels with this call and with no
/// later one ([`TARGET_MEMBERS`]): a register that re-states a target that already exists
/// carries none, and the set such a target is to end up with is reconciled through that
/// service's own tagging calls ([`retag`]).
async fn register_target(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    declared: &Value,
    resource: &StoredResource,
    tags: &[(String, String)],
) -> Result<(), Refusal> {
    refuse_unapplied_properties(declared, &resource.resource_type, TARGET_PROPERTIES)?;
    let mut request = declared_members(declared, TARGET_MEMBERS);
    for (member, value) in target_identity(declared, resource)? {
        request.insert(member, value);
    }
    if !tags.is_empty() {
        request.insert(TAGS.to_string(), Value::Object(tags_as_map(tags)));
    }
    call_application_auto_scaling(ctx, region, "RegisterScalableTarget", &Value::Object(request))
        .await
        .map(|_| ())
}

/// Put one scheduled action on the target `declared` states.
async fn put_scheduled_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    declared: &Value,
    resource: &StoredResource,
    action: &Value,
) -> Result<(), Refusal> {
    let mut request = declared_members(action, SCHEDULED_ACTION_MEMBERS);
    for (member, value) in target_identity(declared, resource)? {
        request.insert(member, value);
    }
    call_application_auto_scaling(ctx, region, "PutScheduledAction", &Value::Object(request))
        .await
        .map(|_| ())
}

/// Put the policy an `AWS::ApplicationAutoScaling::ScalingPolicy` declares, and report the
/// ARN the owning service answered as the resource's identity and its `Arn` attribute.
async fn put_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    declared: &Value,
    resource: &StoredResource,
) -> Result<Created, Refusal> {
    refuse_unapplied_properties(declared, &resource.resource_type, POLICY_PROPERTIES)?;
    let mut request = declared_members(declared, POLICY_MEMBERS);
    for (member, value) in policy_identity(declared, resource)? {
        request.insert(member, value);
    }
    let answered =
        call_application_auto_scaling(ctx, region, "PutScalingPolicy", &Value::Object(request))
            .await?;
    let policy_arn = answered
        .get(POLICY_ARN_MEMBER)
        .and_then(Value::as_str)
        .filter(|arn| !arn.is_empty())
        .ok_or_else(|| Refusal {
            code: MISSING_PROPERTY.to_string(),
            message: format!(
                "Application Auto Scaling reported no {POLICY_ARN_MEMBER} for the scaling policy \
                 it created, which is what a reference to this resource resolves to"
            ),
        })?
        .to_string();
    Ok(Created {
        physical_resource_id: Some(policy_arn.clone()),
        attributes: BTreeMap::from([(ARN_ATTRIBUTE.to_string(), policy_arn)]),
    })
}

/// Whether the owning service reports the resource ready.
///
/// Nothing is asked, and nothing waits: a scalable target is registered the moment
/// `RegisterScalableTarget` answers — `DescribeScalableTargets` reports it and a policy may
/// be attached to it — and a policy is in force the moment `PutScalingPolicy` answers.
/// Neither call reports a non-terminal state for the resource to settle out of.
pub(super) fn ready() -> super::Readiness {
    super::Readiness::Ready
}

/// Apply a CHANGED declaration to the resource the stack already has, through the owning
/// service's own call.
///
/// For a target that is `RegisterScalableTarget` again, which "registers OR UPDATES a
/// scalable target" under the same identity — so the target keeps its identity and nothing is
/// replaced — plus the scheduled actions the new declaration states, and the delete of every
/// action it no longer names. For a policy it is `PutScalingPolicy` again, the one call that
/// states a policy's configuration, which replaces the one in force.
///
/// `Ok(None)` is a change neither call can make: a resource moved to a DIFFERENT scalable
/// target is a different resource, and the target it was on would keep what this resource put
/// there, so the deployment reports the change as not applied rather than as a success that
/// left the old target configured.
pub(super) async fn update(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    // The DECLARED document, not the record's: by the time this is reached the resource
    // carries the properties it was CREATED with, so a property the new declaration
    // introduces is only in `declared`.
    if moved_to_another_target(kind, resource, declared) {
        return Ok(None);
    }
    match kind {
        Kind::ScalableTarget => {
            // No tag travels with THIS register: the target already exists, and the set it is
            // to end up carrying — the declaration's own tags among it — is reconciled through
            // that service's tagging calls after the configuration change ([`retag`]).
            register_target(ctx, region, declared, resource, &[]).await?;
            let declared_actions = declared_scheduled_actions(declared);
            for action in &declared_actions {
                put_scheduled_action(ctx, region, declared, resource, action).await?;
            }
            // An action the declaration DROPPED is one this resource put there and no longer
            // asks for, so it is deleted rather than left behind.
            let wanted: Vec<String> = declared_actions
                .iter()
                .filter_map(scheduled_action_name)
                .collect();
            for name in declared_scheduled_actions(&resource.properties)
                .iter()
                .filter_map(scheduled_action_name)
            {
                if !wanted.contains(&name) {
                    delete_scheduled_action(ctx, region, resource, &name).await?;
                }
            }
            Ok(Some(Created::attributes(BTreeMap::new())))
        }
        Kind::ScalingPolicy => put_policy(ctx, region, declared, resource).await.map(Some),
    }
}

/// The tags CloudFormation gives a scalable target: the ones its own declaration asks for,
/// then the ones the stack propagates to the resource ([`tags_of`]), less every key in AWS's
/// reserved namespace ([`applicable_tags`]).
///
/// Application Auto Scaling refuses a reserved key on every call that takes a CALLER's tag set,
/// and this module reaches it over the same path a caller's request takes — so the records
/// CloudFormation keeps of its own are left off rather than sent to be refused, which is the
/// position that helper states for such a service. The set is the same on the create's own
/// register and on the reconciliation of a target that already exists, so one deployment cannot
/// put a key there that the next takes away.
fn target_tags(declared: &Value, propagated: &[(String, String)]) -> Vec<(String, String)> {
    applicable_tags(&tags_of(declared, propagated))
}

/// Bring the tags of a scalable target that ALREADY EXISTS to the set this deployment gives it,
/// through Application Auto Scaling's own `TagResource` and `UntagResource`.
///
/// `RegisterScalableTarget$Tags` applies to the target that call CREATES and to no target that
/// already exists ("to tag an existing scalable target, use the TagResource operation"), and no
/// other call of that service carries a tag — so this is where the set a target is to end up
/// carrying is reconciled: a deployment that re-states the resource's own `Tags` differently, or
/// one whose STACK-level tags moved, is a change to the tags of the target.
///
/// Only the keys CLOUDFORMATION itself gave the target before this deployment
/// (`applied_before`) may be taken away; a key put on the target through that service's own
/// `TagResource` is nobody's to remove here. What the target holds NOW is read from that service
/// rather than from the stack's record, so the target ends up with the declared set whatever
/// else touched it, and a target whose tags already agree has nothing called about it. A target
/// that service no longer holds has no tag set to reconcile.
///
/// A scaling POLICY has none either: that service's tagging calls address a scalable target, so
/// there is no tag set on a policy to bring into step.
pub(super) async fn retag(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
    applied_before: &BTreeSet<String>,
) -> Result<(), Refusal> {
    if kind != Kind::ScalableTarget {
        return Ok(());
    }
    let identity = target_identity(declared, resource)?;
    let Some(arn) = registered_target_arn(ctx, region, &identity).await? else {
        return Ok(());
    };
    let Some(held) = listed_target_tags(ctx, region, &arn).await? else {
        return Ok(());
    };
    let (added, removed) = tag_delta(&held, &target_tags(declared, propagated));
    let removed: Vec<String> = removed
        .into_iter()
        .filter(|key| applied_before.contains(key))
        .collect();
    if !added.is_empty() {
        // `TagResource` MERGES the map it is given, so what it carries is the keys this
        // deployment adds or re-values and nothing else.
        let mut request = Map::new();
        request.insert(RESOURCE_ARN.to_string(), Value::String(arn.clone()));
        request.insert(TAGS.to_string(), Value::Object(tags_as_map(&added)));
        call_application_auto_scaling(ctx, region, "TagResource", &Value::Object(request)).await?;
    }
    if !removed.is_empty() {
        let mut request = Map::new();
        request.insert(RESOURCE_ARN.to_string(), Value::String(arn));
        request.insert(
            TAG_KEYS.to_string(),
            Value::Array(removed.into_iter().map(Value::String).collect()),
        );
        call_application_auto_scaling(ctx, region, "UntagResource", &Value::Object(request))
            .await?;
    }
    Ok(())
}

/// The member the tagging family names the target it acts on by: "the Amazon Resource Name
/// (ARN) of the Application Auto Scaling scalable target" (`TagResource$ResourceARN`), which is
/// the `ScalableTargetARN` the target's own registration answered.
const RESOURCE_ARN: &str = "ResourceARN";

/// The member `UntagResource` takes the keys to drop in (`UntagResource$TagKeys`).
const TAG_KEYS: &str = "TagKeys";

/// The ARN Application Auto Scaling holds the target `identity` names under, read with that
/// service's own `DescribeScalableTargets` — the `ScalableTargetARN` it reports for a registered
/// target, which is the handle its tagging family addresses one by.
///
/// `None` for an identity that service holds no target for, which has no tag set to reconcile.
/// The ARN is asked for rather than kept, because it is the owning service's: a target
/// deregistered and registered again is a different resource carrying a different ARN, and what
/// the tagging calls must address is the target that exists now.
async fn registered_target_arn(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identity: &Map<String, Value>,
) -> Result<Option<String>, Refusal> {
    let mut request = Map::new();
    request.insert(
        "ServiceNamespace".to_string(),
        identity
            .get("ServiceNamespace")
            .cloned()
            .unwrap_or(Value::Null),
    );
    request.insert(
        "ResourceIds".to_string(),
        Value::Array(vec![identity.get("ResourceId").cloned().unwrap_or(Value::Null)]),
    );
    request.insert(
        "ScalableDimension".to_string(),
        identity
            .get("ScalableDimension")
            .cloned()
            .unwrap_or(Value::Null),
    );
    let answered = call_application_auto_scaling(
        ctx,
        region,
        "DescribeScalableTargets",
        &Value::Object(request),
    )
    .await?;
    Ok(answered
        .get("ScalableTargets")
        .and_then(Value::as_array)
        .and_then(|targets| targets.first())
        .and_then(|target| target.get(SCALABLE_TARGET_ARN))
        .and_then(Value::as_str)
        .filter(|arn| !arn.is_empty())
        .map(ToString::to_string))
}

/// The member a registered target's own ARN is reported under
/// (`ScalableTarget$ScalableTargetARN`).
const SCALABLE_TARGET_ARN: &str = "ScalableTargetARN";

/// The tags Application Auto Scaling holds for the target `arn` names, with its own
/// `ListTagsForResource` — "a list of tags. Each tag consists of a tag key and a tag value" —
/// or `None` for a target that service no longer holds, which has no tag set to reconcile.
async fn listed_target_tags(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    arn: &str,
) -> Result<Option<Vec<(String, String)>>, Refusal> {
    let mut request = Map::new();
    request.insert(RESOURCE_ARN.to_string(), Value::String(arn.to_string()));
    match call_application_auto_scaling(
        ctx,
        region,
        "ListTagsForResource",
        &Value::Object(request),
    )
    .await
    {
        Ok(answered) => Ok(Some(reported_tag_map(&answered, TAGS))),
        Err(refusal) if refusal.code == RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The code Application Auto Scaling answers for a scalable target the ARN of a tagging call
/// names and it does not hold (`ResourceNotFoundException`, the modelled 404 of that family),
/// which is what says there is no tag set left to reconcile.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// Whether a changed declaration moves the resource onto ANOTHER scalable target, which is a
/// different resource rather than a change to this one.
fn moved_to_another_target(kind: Kind, resource: &StoredResource, declared: &Value) -> bool {
    let members: &[&str] = match kind {
        Kind::ScalableTarget => &IDENTITY_MEMBERS,
        Kind::ScalingPolicy => &["ResourceId", "ScalableDimension", "ServiceNamespace", SCALING_TARGET_ID],
    };
    members.iter().any(|member| {
        let (Some(now), Some(before)) = (
            declared.get(*member).and_then(Value::as_str),
            resource.properties.get(*member).and_then(Value::as_str),
        ) else {
            return false;
        };
        now != before
    })
}

/// Delete the resource a stack created.
///
/// A target is deleted by `DeregisterScalableTarget`, which "deletes the specified scalable
/// target" and with it "any scaling policies and any scheduled actions" of that target, so
/// its scheduled actions need no delete of their own. A policy is deleted by
/// `DeleteScalingPolicy`, addressed by the name and the target its declaration states. Either
/// way a resource the owning service no longer holds is already in the state the delete asks
/// for, judged on the CODE and never on a message.
pub(super) async fn delete(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kind: Kind,
    resource: &StoredResource,
) -> Result<(), Refusal> {
    let (operation, identity) = match kind {
        Kind::ScalableTarget => (
            "DeregisterScalableTarget",
            target_identity(&resource.properties, resource)?,
        ),
        Kind::ScalingPolicy => {
            let mut request = policy_identity(&resource.properties, resource)?;
            let policy_name = resource
                .properties
                .get("PolicyName")
                .and_then(Value::as_str)
                .ok_or_else(|| missing(&resource.resource_type, "PolicyName"))?;
            request.insert(
                "PolicyName".to_string(),
                Value::String(policy_name.to_string()),
            );
            ("DeleteScalingPolicy", request)
        }
    };
    match call_application_auto_scaling(ctx, region, operation, &Value::Object(identity)).await {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == OBJECT_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Delete one scheduled action a changed declaration no longer names.
async fn delete_scheduled_action(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    name: &str,
) -> Result<(), Refusal> {
    let mut request = target_identity(&resource.properties, resource)?;
    request.insert(
        "ScheduledActionName".to_string(),
        Value::String(name.to_string()),
    );
    match call_application_auto_scaling(
        ctx,
        region,
        "DeleteScheduledAction",
        &Value::Object(request),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == OBJECT_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The scheduled actions a declaration carries, in the order it states them.
fn declared_scheduled_actions(properties: &Value) -> Vec<Value> {
    properties
        .get(SCHEDULED_ACTIONS)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The `ScheduledActionName` one entry states, which is what a later deployment compares the
/// declared actions by.
fn scheduled_action_name(action: &Value) -> Option<String> {
    action
        .get("ScheduledActionName")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .map(ToString::to_string)
}

/// The three identity members every call on a scalable target takes, as one declaration
/// states them.
///
/// Each is a REQUIRED property of the type, so a declaration carrying none of one describes
/// no target that could be registered: it is refused here, naming that property, rather than
/// sent as a request the owning service would reject.
fn target_identity(
    declared: &Value,
    resource: &StoredResource,
) -> Result<Map<String, Value>, Refusal> {
    let mut identity = Map::new();
    for member in IDENTITY_MEMBERS {
        let value = declared
            .get(member)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| missing(&resource.resource_type, member))?;
        identity.insert(member.to_string(), Value::String(value.to_string()));
    }
    Ok(identity)
}

/// The identity of the target a POLICY is attached to: the three members its declaration
/// states, or the ones the `ScalingTargetId` it names carries.
///
/// A policy declares one or the other — "ScalingTargetId: the CloudFormation-generated ID of
/// an Application Auto Scaling scalable target" stands in for the triple — and both reach the
/// same call, so the composite is read apart here rather than at the call site.
fn policy_identity(
    declared: &Value,
    resource: &StoredResource,
) -> Result<Map<String, Value>, Refusal> {
    if let Some(scaling_target_id) = declared.get(SCALING_TARGET_ID).and_then(Value::as_str) {
        let Some(fields) = split_scaling_target_id(scaling_target_id) else {
            return Err(Refusal {
                code: MISSING_PROPERTY.to_string(),
                message: format!(
                    "{} declares a {SCALING_TARGET_ID} that names no scalable target",
                    resource.resource_type
                ),
            });
        };
        return Ok(IDENTITY_MEMBERS
            .iter()
            .zip(fields)
            .map(|(member, value)| ((*member).to_string(), Value::String(value.to_string())))
            .collect());
    }
    target_identity(declared, resource)
}

/// The members of `members` a declaration states, as the request carries them: the type and
/// the API spell each one identically, so every value goes through as the template wrote it —
/// read as the TYPE the owning API models it as ([`modelled`]).
fn declared_members(properties: &Value, members: &[&str]) -> Map<String, Value> {
    let mut request = Map::new();
    for member in members {
        if let Some(value) = properties.get(*member).filter(|value| !value.is_null()) {
            request.insert((*member).to_string(), modelled(member, value));
        }
    }
    request
}

/// The members these types declare that the owning API models as NUMBERS.
///
/// Source: the member lists of `RegisterScalableTarget`, `PutScalingPolicy` and
/// `PutScheduledAction` and of the structures they carry
/// (`smithy_query(query="shape",shape="TargetTrackingScalingPolicyConfiguration")` and its
/// siblings): the two capacities, a target utilisation, the cooldowns, a step adjustment's
/// bounds and its adjustment, and the predictive buffers.
const NUMERIC_MEMBERS: &[&str] = &[
    "Cooldown",
    "MaxCapacity",
    "MaxCapacityBuffer",
    "MetricIntervalLowerBound",
    "MetricIntervalUpperBound",
    "MinAdjustmentMagnitude",
    "MinCapacity",
    "ScaleInCooldown",
    "ScaleOutCooldown",
    "ScalingAdjustment",
    "SchedulingBufferTime",
    "TargetValue",
];

/// The members these types declare that the owning API models as BOOLEANS: whether scale in
/// is disabled, and the three suspended-scaling flags.
const BOOLEAN_MEMBERS: &[&str] = &[
    "DisableScaleIn",
    "DynamicScalingInSuspended",
    "DynamicScalingOutSuspended",
    "ScheduledScalingSuspended",
];

/// One declared value as the TYPE the owning API models that member as, through the one walk
/// every provisioning arm in this position shares ([`super::modelled_declaration`]): the
/// members these types declare as NUMBERS are [`NUMERIC_MEMBERS`] and the ones they declare as
/// BOOLEANS are [`BOOLEAN_MEMBERS`], and every other member travels as the template wrote it.
fn modelled(member: &str, value: &Value) -> Value {
    super::modelled_declaration(member, value, &|member| {
        if NUMERIC_MEMBERS.contains(&member) {
            super::ModelledScalar::Number
        } else if BOOLEAN_MEMBERS.contains(&member) {
            super::ModelledScalar::Boolean
        } else {
            super::ModelledScalar::AsWritten
        }
    })
}

/// The refusal for a declaration that states none of a required property.
fn missing(resource_type: &str, property: &str) -> Refusal {
    Refusal {
        code: MISSING_PROPERTY.to_string(),
        message: format!("{resource_type} declares no {property}"),
    }
}

/// The refusal for a declared property this module does not apply, naming which property it
/// was: refusing is what keeps a resource from being reported as created — or as updated —
/// with less than its declaration asked for. `properties` is the document the deployment
/// DECLARES, which on an update is not the one the record carries.
fn refuse_unapplied_properties(
    properties: &Value,
    resource_type: &str,
    published: &[&str],
) -> Result<(), Refusal> {
    let Value::Object(properties) = properties else {
        return Ok(());
    };
    for property in properties.keys() {
        if published.contains(&property.as_str()) {
            continue;
        }
        return Err(Refusal {
            code: NOT_IMPLEMENTED.to_string(),
            message: format!(
                "this emulator does not apply the {property} property of {resource_type}"
            ),
        });
    }
    Ok(())
}

/// Call one Application Auto Scaling operation on the awsJson1_1 wire its model declares.
async fn call_application_auto_scaling(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: &Value,
) -> Result<Value, Refusal> {
    call_json_rpc(
        ctx,
        APPLICATION_AUTO_SCALING_SIGNING_NAME,
        region,
        AWS_JSON_1_1,
        &format!("{APPLICATION_AUTO_SCALING_TARGET_PREFIX}.{operation}"),
        request,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A resource record of one of these types, as the naming rules leave one.
    fn declared(resource_type: &str, properties: Value) -> StoredResource {
        StoredResource {
            logical_id: "Target".to_string(),
            resource_type: resource_type.to_string(),
            physical_resource_id: "Target".to_string(),
            attributes: BTreeMap::new(),
            metadata: None,
            properties,
            materialised: false,
            deletion_policy: None,
            update_replace_policy: None,
        }
    }

    /// RULE: every member these arms send is a published property of the type they send it
    /// for, so a declaration is carried out in the owning service's own vocabulary and
    /// nothing is invented for it.
    #[test]
    fn every_sent_member_is_a_published_property() {
        for member in TARGET_MEMBERS {
            assert!(
                TARGET_PROPERTIES.contains(member),
                "case {member:?}: expected the sent member to be a published property of \
                 {APPLICATION_AUTO_SCALING_SCALABLE_TARGET}, got none"
            );
        }
        for member in POLICY_MEMBERS {
            assert!(
                POLICY_PROPERTIES.contains(member),
                "case {member:?}: expected the sent member to be a published property of \
                 {APPLICATION_AUTO_SCALING_SCALING_POLICY}, got none"
            );
        }
        for property in TARGET_PROPERTIES {
            let placed = TARGET_MEMBERS.contains(property)
                || *property == SCHEDULED_ACTIONS
                // The tag set travels with the create's own register and, for a target that
                // already exists, with that service's tagging calls ([`retag`]).
                || *property == TAGS;
            assert!(
                placed,
                "case {property:?}: expected the property to be a register member, the \
                 target's scheduled actions or its tags, got none of them"
            );
        }
        for property in POLICY_PROPERTIES {
            let placed = POLICY_MEMBERS.contains(property) || *property == SCALING_TARGET_ID;
            assert!(
                placed,
                "case {property:?}: expected the property to be a put member or the target the \
                 policy is attached to, got neither"
            );
        }
    }

    /// RULE: a scalable target's identity is the composite of its resource id, its scalable
    /// dimension and its namespace, and a policy addressed by that composite reaches the same
    /// target as one addressed by the three members.
    #[test]
    fn a_policy_reaches_one_target_however_its_declaration_names_it() {
        let identity = serde_json::json!({
            "ResourceId": "table/orders",
            "ScalableDimension": "dynamodb:table:ReadCapacityUnits",
            "ServiceNamespace": "dynamodb",
        });
        let composite = "table/orders|dynamodb:table:ReadCapacityUnits|dynamodb";
        let target = declared(APPLICATION_AUTO_SCALING_SCALABLE_TARGET, identity.clone());
        let computed = scaling_target_id(
            &target_identity(&identity, &target).expect("the identity states all three members"),
        );
        assert_eq!(
            computed, composite,
            "case \"the composite a target is identified by\": expected {composite:?}, got \
             {computed:?}"
        );

        // (case, the policy's declaration, the identity the call carries)
        let rows: &[(&str, Value)] = &[
            (
                "a policy naming the three identity members",
                serde_json::json!({
                    "PolicyName": "track",
                    "ResourceId": "table/orders",
                    "ScalableDimension": "dynamodb:table:ReadCapacityUnits",
                    "ServiceNamespace": "dynamodb",
                }),
            ),
            (
                "a policy naming the target by its composite id",
                serde_json::json!({"PolicyName": "track", "ScalingTargetId": composite}),
            ),
        ];
        for (case, properties) in rows {
            let policy = declared(APPLICATION_AUTO_SCALING_SCALING_POLICY, properties.clone());
            let reached = policy_identity(properties, &policy)
                .unwrap_or_else(|refusal| panic!("case {case:?}: expected an identity, got {refusal:?}"));
            assert_eq!(
                Value::Object(reached.clone()),
                identity,
                "case {case:?}: expected the target's identity, got {reached:?}"
            );
        }

        // A composite that names no target is refused rather than sent as a call that
        // addresses nothing.
        for (case, broken) in [
            ("two fields", "table/orders|dynamodb"),
            ("an empty field", "table/orders||dynamodb"),
            ("four fields", "a|b|c|d"),
        ] {
            let properties = serde_json::json!({"PolicyName": "track", "ScalingTargetId": broken});
            let policy = declared(APPLICATION_AUTO_SCALING_SCALING_POLICY, properties.clone());
            assert!(
                policy_identity(&properties, &policy).is_err(),
                "case {case:?}: expected a composite that names no target to be refused, got an \
                 identity"
            );
        }
    }

    /// One row of [`a_targets_tags_are_its_own_declarations_plus_the_stacks`]: a declaration,
    /// the stack's own tags, and the set the target is to be given.
    struct TagRow {
        case: &'static str,
        properties: Value,
        propagated: &'static [(&'static str, &'static str)],
        wanted: &'static [(&'static str, &'static str)],
    }

    /// RULE: the tags a stack gives a scalable target are the ones its own declaration asks for
    /// plus the ones the stack propagates under every key that declaration does not use, less
    /// the keys that service refuses a caller — and a declaration carrying tags is a declaration
    /// this module applies rather than one it refuses as unapplied.
    ///
    /// The rows differ along what the rule generalises over: which spelling the declaration
    /// writes its tag set in, how many tags it states, whether the stack's own tags reach keys
    /// the declaration states and keys it does not, and whether a key is in the reserved
    /// namespace.
    #[test]
    fn a_targets_tags_are_its_own_declarations_plus_the_stacks() {
        let rows: Vec<TagRow> = vec![
            TagRow {
                case: "a declaration with no tags under a stack that propagates one",
                properties: serde_json::json!({"MinCapacity": 1}),
                propagated: &[("sim2real", "a-stack")],
                wanted: &[("sim2real", "a-stack")],
            },
            TagRow {
                case: "the list spelling most types publish",
                properties: serde_json::json!({"Tags": [{"Key": "Environment", "Value": "test"}]}),
                propagated: &[("sim2real", "a-stack")],
                wanted: &[("Environment", "test"), ("sim2real", "a-stack")],
            },
            TagRow {
                case: "the map spelling, two declared tags",
                properties: serde_json::json!({"Tags": {"Environment": "test", "owner": "search"}}),
                propagated: &[],
                wanted: &[("Environment", "test"), ("owner", "search")],
            },
            TagRow {
                case: "a stack tag under a key the declaration already states",
                properties: serde_json::json!({
                    "Tags": [{"Key": "Environment", "Value": "staging"}]
                }),
                propagated: &[("Environment", "test"), ("team", "orders")],
                wanted: &[("Environment", "staging"), ("team", "orders")],
            },
            TagRow {
                case: "the records CloudFormation keeps of its own, which that service refuses a \
                       caller",
                properties: serde_json::json!({"Tags": [{"Key": "Environment", "Value": "test"}]}),
                propagated: &[
                    ("aws:cloudformation:stack-name", "a-stack"),
                    ("sim2real", "a-stack"),
                ],
                wanted: &[("Environment", "test"), ("sim2real", "a-stack")],
            },
        ];
        for TagRow {
            case,
            properties,
            propagated,
            wanted,
        } in &rows
        {
            let propagated: Vec<(String, String)> = propagated
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect();
            let computed = target_tags(properties, &propagated);
            let expected: Vec<(String, String)> = wanted
                .iter()
                .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
                .collect();
            assert_eq!(
                computed, expected,
                "case {case:?}: expected the target to be given {expected:?}, got {computed:?}"
            );
            // A declaration carrying tags is one this module APPLIES: `Tags` is a published
            // property of the type, so it is not refused as a property nothing acts on.
            let target = declared(APPLICATION_AUTO_SCALING_SCALABLE_TARGET, properties.clone());
            assert!(
                refuse_unapplied_properties(properties, &target.resource_type, TARGET_PROPERTIES)
                    .is_ok(),
                "case {case:?}: expected the declaration to be applied, got a refusal"
            );
        }
    }
}
